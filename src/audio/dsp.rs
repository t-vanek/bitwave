//! Mono DSP for the voice path only. The ABI is pinned to vendored SpeexDSP 1.2.1.
use super::{Noise, PACKET, RATE, Settings};
use anyhow::{Result, ensure};
use nnnoiseless::DenoiseState;
use std::ffi::c_void;

type Handle = *mut c_void;
unsafe extern "C" {
    fn speex_echo_state_init(frame: i32, tail: i32) -> Handle;
    fn speex_echo_state_destroy(state: Handle);
    fn speex_echo_ctl(state: Handle, request: i32, ptr: Handle) -> i32;
    fn speex_echo_cancellation(state: Handle, rec: *const i16, play: *const i16, out: *mut i16);
    fn speex_preprocess_state_init(frame: i32, rate: i32) -> Handle;
    fn speex_preprocess_state_destroy(state: Handle);
    fn speex_preprocess_ctl(state: Handle, request: i32, ptr: Handle) -> i32;
    fn speex_preprocess_run(state: Handle, data: *mut i16) -> i32;
    fn speex_resampler_init(
        channels: u32,
        from: u32,
        to: u32,
        quality: i32,
        err: *mut i32,
    ) -> Handle;
    fn speex_resampler_destroy(state: Handle);
    fn speex_resampler_process_float(
        state: Handle,
        ch: u32,
        input: *const f32,
        n: *mut u32,
        output: *mut f32,
        m: *mut u32,
    ) -> i32;
}

pub(super) struct Converter(Handle);
// SAFETY: Each resampler belongs exclusively to one callback or DSP worker.
unsafe impl Send for Converter {}
impl Drop for Converter {
    fn drop(&mut self) {
        unsafe { speex_resampler_destroy(self.0) }
    }
}
impl Converter {
    pub fn new(from: u32, to: u32) -> Result<Self> {
        ensure!(
            (8000..=384000).contains(&from) && (8000..=384000).contains(&to),
            "Nepodporovaná frekvence zařízení"
        );
        let mut err = 0;
        let h = unsafe { speex_resampler_init(1, from, to, 5, &mut err) };
        ensure!(
            err == 0 && !h.is_null(),
            "Nelze spustit převod vzorkovací frekvence"
        );
        Ok(Self(h))
    }
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) -> (usize, usize) {
        let mut n = input.len() as u32;
        let mut m = output.len() as u32;
        // SAFETY: disjoint slices, both lengths count mono floats, never bytes.
        let rc = unsafe {
            speex_resampler_process_float(
                self.0,
                0,
                input.as_ptr(),
                &mut n,
                output.as_mut_ptr(),
                &mut m,
            )
        };
        if rc != 0 {
            return (0, 0);
        }
        (n as usize, m as usize)
    }
}

const ECHO_RATE: i32 = 24;
const NOISE_SUPPRESS: i32 = 18;
const ECHO_SUPPRESS: i32 = 20;
const ECHO_ACTIVE: i32 = 22;
const ECHO_STATE: i32 = 24;

// RNNoise operates on two 10 ms frames per 20 ms BitWave packet. Keep the
// model state across packets on the microphone worker. No rate conversion.
struct RnNoise {
    state: Option<Box<DenoiseState<'static>>>,
    floor_gain: f32,
    hiss_frames: u8,
    floor_power: f32,
}

impl RnNoise {
    fn new() -> Result<Self> {
        Ok(Self {
            state: None,
            floor_gain: 1.,
            hiss_frames: 0,
            floor_power: 0.,
        })
    }

    fn reset(&mut self) {
        self.state = None;
        self.floor_gain = 1.;
        self.floor_power = 0.;
        self.hiss_frames = 0;
    }

    fn filter(&mut self, pcm: [f32; PACKET]) -> [f32; PACKET] {
        const FRAME: usize = DenoiseState::FRAME_SIZE;
        const SAMPLES: usize = FRAME * 2;
        const _: () = assert!(PACKET * 48_000 == SAMPLES * RATE as usize);
        let mut clean = [0.; SAMPLES];
        let first = self.state.is_none();
        let state = self.state.get_or_insert_with(DenoiseState::new);
        for (src, dst) in pcm
            .as_chunks::<FRAME>()
            .0
            .iter()
            .zip(clean.as_chunks_mut::<FRAME>().0)
        {
            // The model takes signed 16-bit PCM levels in floating point.
            state.process_frame(dst, src);
            // Broadband hiss may be classified as speech at 48 kHz. Require
            // 200 ms of low-level, steady, decorrelated input before applying
            // a gentle extra reduction. Release at the first voiced transient.
            let power = src.iter().map(|x| x * x).sum::<f32>() / FRAME as f32;
            let corr = src.windows(2).map(|p| p[0] * p[1]).sum::<f32>().abs() / FRAME as f32;
            let steady = (power - self.floor_power).abs() < 0.3 * power;
            if power < (0.04_f32 * 32768.).powi(2) && corr < 0.25 * power && steady {
                self.hiss_frames = self.hiss_frames.saturating_add(1);
                self.floor_power += (power - self.floor_power) * 0.1;
            } else {
                self.floor_power = power;
                self.hiss_frames = 0;
            }
            let target = if self.hiss_frames >= 20 { 0.63 } else { 1. };
            let speed = if target > self.floor_gain {
                1. / 96.
            } else {
                1. / 5760.
            };
            for sample in dst {
                self.floor_gain += (target - self.floor_gain) * speed;
                *sample *= self.floor_gain;
            }
        }
        if first {
            // Overlap-add needs one frame of history. Keep packet boundaries.
            clean[..FRAME].fill(0.);
        }
        clean
    }
}

pub(super) struct Processor {
    echo: Handle,
    pre: Handle,
    last: Option<Settings>,
    dc: f32,
    gain: f32,
    rnnoise: RnNoise,
}
impl Drop for Processor {
    fn drop(&mut self) {
        // The preprocessor borrows the echo state, so free it first.
        unsafe {
            if !self.pre.is_null() {
                speex_preprocess_state_destroy(self.pre);
            }
            if !self.echo.is_null() {
                speex_echo_state_destroy(self.echo);
            }
        }
    }
}
// SAFETY: Ownership is transferred once to the microphone thread. No shared calls.
unsafe impl Send for Processor {}
impl Processor {
    pub fn new() -> Result<Self> {
        let mut rate = RATE as i32;
        let rnnoise = RnNoise::new()?;
        // SAFETY: all echo and preprocessor calls operate on PACKET mono samples.
        unsafe {
            let s = Self {
                echo: speex_echo_state_init(PACKET as i32, (PACKET * 8) as i32),
                pre: speex_preprocess_state_init(PACKET as i32, rate),
                last: None,
                dc: 0.,
                gain: 1.,
                rnnoise,
            };
            ensure!(
                !s.echo.is_null() && !s.pre.is_null(),
                "Zvukový filtr nelze vytvořit"
            );
            ensure!(speex_echo_ctl(s.echo, ECHO_RATE, (&mut rate as *mut i32).cast()) == 0);
            s.set(ECHO_SUPPRESS, -35);
            s.set(ECHO_ACTIVE, -12);
            Ok(s)
        }
    }
    fn set(&self, id: i32, mut val: i32) {
        // SAFETY: these controls take a pointer to a signed 32-bit integer.
        unsafe {
            speex_preprocess_ctl(self.pre, id, (&mut val as *mut i32).cast());
        }
    }
    #[cfg(test)]
    pub fn process(
        &mut self,
        input: [f32; PACKET],
        reference: &[i16; PACKET],
        opts: Settings,
    ) -> [i16; PACKET] {
        self.with_gain(input, reference, opts, 1.)
    }
    pub fn with_gain(
        &mut self,
        mut input: [f32; PACKET],
        reference: &[i16; PACKET],
        opts: Settings,
        gain: f32,
    ) -> [i16; PACKET] {
        if self.last != Some(opts) {
            self.set(NOISE_SUPPRESS, opts.noise.db());
            let state = if opts.echo {
                self.echo
            } else {
                std::ptr::null_mut()
            };
            unsafe {
                speex_preprocess_ctl(self.pre, ECHO_STATE, state);
            }
            self.last = Some(opts);
        }
        let mut raw = [0i16; PACKET];
        if opts.peaks {
            // Isolated electrical pops. Don't gate normal speech or silence.
            for i in 1..PACKET - 1 {
                let middle = (input[i - 1] + input[i + 1]) * 0.5;
                if (input[i] - middle).abs() > 0.68 && (input[i - 1] - input[i + 1]).abs() < 0.12 {
                    input[i] = middle;
                }
            }
        }
        for (x, y) in input.into_iter().zip(&mut raw) {
            let clean = if x.is_finite() { x.clamp(-1., 1.) } else { 0. };
            // Remove low-frequency rumble when noise reduction is requested.
            self.dc += 0.00908 * (clean - self.dc);
            let filtered = if opts.noise.db() < 0 {
                clean - self.dc
            } else {
                clean
            };
            *y = (filtered * 32767.) as i16;
        }
        let mut out = [0i16; PACKET];
        if opts.echo {
            // SAFETY: the three buffers are distinct and exactly one initialized frame.
            unsafe {
                speex_echo_cancellation(
                    self.echo,
                    raw.as_ptr(),
                    reference.as_ptr(),
                    out.as_mut_ptr(),
                );
            }
        } else {
            out = raw;
        }
        if opts.noise.db() < 0 || opts.echo {
            unsafe {
                speex_preprocess_run(self.pre, out.as_mut_ptr());
            }
        }
        let mut scaled = out.map(f32::from);
        if opts.noise == Noise::Neural && gain > 0. {
            scaled = self.rnnoise.filter(scaled);
        } else {
            self.rnnoise.reset();
        }
        // Apply the microphone fader after echo cancellation so changing gain
        // does not change the echo path. Zero must silence even the DSP tail.
        for sample in &mut scaled {
            *sample *= gain;
        }
        if opts.peaks {
            // Look ahead within this already buffered 20 ms packet. A 2 ms
            // attack precedes the peak and the release takes about 180 ms.
            let mut curve = [1f32; PACKET];
            let mut target = 1f32;
            for (g, x) in curve.iter_mut().zip(&scaled).rev() {
                target = (target + 1. / 96.).min(1.).min(27850. / x.abs().max(1.));
                *g = target;
            }
            for (x, ceiling) in scaled.iter_mut().zip(curve) {
                self.gain = (self.gain + (1. - self.gain) / 8640.).min(ceiling);
                *x *= self.gain;
            }
        } else {
            self.gain = 1.;
        }
        scaled.map(|x| x as i16)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AI: Settings = Settings {
        noise: Noise::Neural,
        echo: false,
        peaks: true,
    };

    #[test]
    fn rnnoise_reduces_stationary_noise_and_passes_voiced_signal() -> Result<()> {
        use std::f32::consts::TAU;
        let mut processor = Processor::new()?;
        let mut seed = 1u32;
        let mut before = 0f64;
        let mut after = 0f64;
        let mut voiced = 0f64;
        for frame in 0..180 {
            let input = std::array::from_fn(|i| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let t = (frame * PACKET + i) as f32 / RATE as f32;
                let noise = seed as i32 as f32 / 2147483648. * 0.025;
                if frame < 120 {
                    return noise;
                }
                let pitch = TAU * (170. * t + 4. * (7. * t).sin());
                noise
                    + (0.25 * pitch.sin() + 0.1 * (pitch * 2.).sin() + 0.04 * (pitch * 4.).sin())
                        * (t * 12.).cos().abs()
            });
            let out = processor.process(input, &[0; PACKET], AI);
            assert!(out.iter().all(|v| v.unsigned_abs() <= 27850));
            let energy = out
                .into_iter()
                .map(|x| (f64::from(x) / 32768.).powi(2))
                .sum::<f64>();
            if (60..120).contains(&frame) {
                before += input.into_iter().map(|x| f64::from(x).powi(2)).sum::<f64>();
                after += energy;
            } else if frame > 125 {
                voiced += energy;
            }
        }
        let db = 10. * (before / after.max(1e-12)).log10();
        println!("RNNoise attenuation {db:.1} dB, voiced energy {voiced:.2}");
        assert!(db > 3. && voiced > 1.);
        Ok(())
    }

    #[test]
    fn rnnoise_mute_and_filter_switch_discard_buffered_audio() -> Result<()> {
        let mut p = Processor::new()?;
        let playback = [0; PACKET];
        p.process([0.3; PACKET], &playback, AI);
        assert!(p.rnnoise.state.is_some());
        assert_eq!(p.with_gain([0.6; PACKET], &playback, AI, 0.), [0; PACKET]);
        assert!(p.rnnoise.state.is_none());
        assert_eq!(p.process([0.; PACKET], &playback, AI), [0; PACKET]);
        p.process([0.3; PACKET], &playback, AI);
        let dry = Settings {
            noise: Noise::Off,
            peaks: false,
            ..AI
        };
        assert_eq!(p.process([0.25; PACKET], &playback, dry), [8191; PACKET]);
        assert!(p.rnnoise.state.is_none());
        assert_eq!(p.process([0.; PACKET], &playback, AI), [0; PACKET]);
        let echo = Settings { echo: true, ..AI };
        assert_eq!(p.with_gain([0.8; PACKET], &playback, echo, 0.), [0; PACKET]);
        Ok(())
    }
}
