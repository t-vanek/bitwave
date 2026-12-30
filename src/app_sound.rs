use crate::audio::opus;
use crate::net::Input;
use anyhow::{Result, bail, ensure};
use cpal::{
    Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, StreamTrait},
};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};
use tokio::sync::mpsc::Sender;
use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat};
use windows_capture::window::Window;

// Capture 20 ms of stereo at 48 kHz. Only legacy links split it into four datagrams.
pub const LEGACY: usize = 960;
pub const BYTES: usize = 4 * LEGACY;
pub fn record(
    window: Window,
    pid: u32,
    cancel: Arc<AtomicBool>,
    tx: Sender<Input>,
    controls: &crate::screen::VideoControls,
) -> Result<()> {
    wasapi::initialize_mta().ok()?;
    let result = record_process(window, pid, &cancel, tx, controls);
    // SAFETY: this dedicated capture thread successfully initialized COM above
    // and record_process has released all COM objects before this call.
    unsafe {
        wasapi::deinitialize();
    }
    result
}
fn record_process(
    window: Window,
    pid: u32,
    cancel: &AtomicBool,
    tx: Sender<Input>,
    controls: &crate::screen::VideoControls,
) -> Result<()> {
    let stopped =
        || cancel.load(Ordering::Acquire) || crate::net::media_blocked() || tx.is_closed();
    if stopped() {
        return Ok(());
    }
    ensure!(window.process_id()? == pid && pid != std::process::id());
    let mut client = AudioClient::new_application_loopback_client(pid, true)?;
    let format = WaveFormat::new(16, 16, SampleType::Int, 48000, 2, None);
    client.initialize_client(
        &format,
        Direction::Capture,
        StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: 200_000,
        },
        None,
    )?;
    let event = client.set_get_eventhandle()?;
    let input = client.get_audiocaptureclient()?;
    let mut bytes = VecDeque::with_capacity(16384);
    if stopped() {
        return Ok(());
    }
    client.start_stream()?;
    while !stopped() {
        if event.wait_for_event(100).is_err() {
            continue;
        }
        ensure!(window.process_id()? == pid, "Okno už není dostupné.");
        while !stopped() && input.get_next_packet_size()?.unwrap_or(0) > 0 {
            input.read_from_device_to_deque(&mut bytes)?;
            while bytes.len() >= BYTES && !stopped() {
                let mut packet: Vec<u8> = bytes.drain(..BYTES).collect();
                mix(&mut packet, controls.effective().effects);
                // End of this packet on the same monotonic clock as WGC.
                let backlog = bytes.len() as u64 * 20_000 / BYTES as u64;
                let at = crate::metrics::clock::micros().saturating_sub(backlog);
                controls.record_audio(&packet, at.saturating_sub(20_000));
                let _ = tx.try_send(Input::Sound(packet, at));
            }
        }
    }
    client.stop_stream()?;
    Ok(())
}

fn mix(packet: &mut [u8], effects: crate::video::ShareEffects) {
    if effects.volume == 100 && !effects.mono {
        return;
    }
    let level = i32::from(effects.volume.min(200));
    for frame in packet.as_chunks_mut::<4>().0 {
        let l = i16::from_le_bytes([frame[0], frame[1]]) as i32;
        let r = i16::from_le_bytes([frame[2], frame[3]]) as i32;
        for (out, sample) in frame.as_chunks_mut::<2>().0.iter_mut().zip([l, r]) {
            let v = if effects.mono { (l + r) / 2 } else { sample };
            out.copy_from_slice(&((v * level / 100).clamp(-32768, 32767) as i16).to_le_bytes());
        }
    }
}
#[test]
fn share_effect_audio() {
    let mut pcm = [0, 80, 0, 176];
    let mut opts = crate::video::ShareEffects {
        volume: 200,
        ..Default::default()
    };
    mix(&mut pcm, opts);
    assert_eq!(pcm, [255, 127, 0, 128]);
    opts.mono = true;
    mix(&mut pcm, opts);
    assert_eq!(pcm, [0; 4]);
    opts.volume = 0;
    pcm.fill(42);
    mix(&mut pcm, opts);
    assert_eq!(pcm, [0; 4]);
}

#[derive(Default)]
struct Playout {
    anchor: Option<(u64, std::time::Instant)>,
    pcm: VecDeque<[f32; 2]>,
    opus: Option<opus::Stream>,
}

impl Playout {
    fn fill(&mut self, target: usize) -> bool {
        if !self.pcm.is_empty() {
            return true;
        }
        let Some(stream) = &mut self.opus else {
            return false;
        };
        let mut frame = [0.; 1920];
        if !stream.render(&mut frame, target.div_ceil(960)) {
            return false;
        }
        self.pcm.extend(frame.as_chunks::<2>().0.iter().copied());
        true
    }
}

#[derive(Clone)]
pub struct Track(
    Arc<Mutex<Playout>>,
    Arc<std::sync::atomic::AtomicU32>,
    Arc<std::sync::atomic::AtomicU8>,
);

impl Default for Track {
    fn default() -> Self {
        Self(
            Default::default(),
            Default::default(),
            Arc::new(std::sync::atomic::AtomicU8::new(100)),
        )
    }
}

// The voice mixer is separate. Only adapt the window's stereo playout.
// Small drift corrections avoid large queue trims when local video slows.
fn playback_rate(buffered: usize, target: usize) -> u32 {
    let delta = (buffered as i64 - target as i64).clamp(-2400, 2400);
    if delta.abs() <= 480 {
        48000
    } else {
        (48000 + delta / 10) as u32
    }
}
impl Track {
    pub fn volume(&self) -> u8 {
        self.2.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn set_volume(&self, percent: u8) {
        self.2
            .store(percent.min(100), std::sync::atomic::Ordering::Relaxed);
    }
    pub fn align_video(&self, local: std::time::Duration, captured: Option<u64>) -> u32 {
        let relative = captured.and_then(|video| {
            let (sound, received) = self.0.try_lock().ok()?.anchor?;
            let elapsed = received.elapsed().as_micros();
            if elapsed > 300_000 || video.abs_diff(sound) > 500_000 {
                return None;
            }
            // Both subtractions are between timestamps from the same clock.
            let delta = elapsed as i128 + i128::from(sound) - i128::from(video);
            Some(std::time::Duration::from_micros(delta.max(0) as u64))
        });
        self.align(relative.unwrap_or(local))
    }
    pub fn align(&self, age: std::time::Duration) -> u32 {
        use std::sync::atomic::Ordering;
        let old = self.1.load(Ordering::Relaxed);
        let old = if old == 0 { 40 } else { old };
        // Keep at least 30 ms
        // for the capture packet cadence and clamp long video stalls.
        let observed = (age.as_millis().min(75) as u32 + 10).clamp(30, 85);
        let target = old.saturating_add_signed((observed as i32 - old as i32).clamp(-1, 1));
        self.1.store(target, Ordering::Relaxed);
        target
    }
    pub fn clear(&self) {
        self.1.store(0, std::sync::atomic::Ordering::Relaxed);
        *self.0.lock().unwrap() = Playout::default();
    }
    pub(crate) fn stats(&self) -> Option<opus::Stats> {
        let state = self.0.try_lock().ok()?;
        let mut stats = state.opus.as_ref()?.stats();
        stats.buffered_ms += state.pcm.len() / 48;
        stats.target_ms = stats
            .target_ms
            .max((self.1.load(Ordering::Relaxed) as usize).div_ceil(20) * 20);
        Some(stats)
    }
    pub(crate) fn push_opus(&self, seq: u16, mut data: Vec<u8>) {
        let stamp = if data.first() == Some(&opus::TIMED_SOUND) {
            if !(10..=opus::MAX).contains(&data.len()) {
                return;
            }
            let end = data.len() - 8;
            let time = u64::from_be_bytes(data[end..].try_into().unwrap());
            data.truncate(end);
            data[0] = opus::SOUND;
            Some(time)
        } else {
            None
        };
        let now = std::time::Instant::now();
        let mut state = self.0.lock().unwrap();
        if let Some(stream) = &mut state.opus {
            if !stream.push_timed(seq, data, now, stamp) {
                return;
            }
        } else if let Some(mut stream) = opus::Stream::new(opus::SOUND)
            && stream.push_timed(seq, data, now, stamp)
        {
            state.pcm = VecDeque::with_capacity(960);
            state.opus = Some(stream);
        } else {
            return;
        }
        if let Some(t) = stamp
            && state
                .anchor
                .is_none_or(|(last, at)| t > last || at.elapsed().as_millis() > 300)
        {
            state.anchor = Some((t, now));
        }
    }
    pub fn push(&self, p: &[u8]) {
        let mut state = self.0.lock().unwrap();
        if state.opus.is_some() || p.len() != LEGACY {
            return;
        }
        let q = &mut state.pcm;
        if q.len() > 7200 {
            let n = q.len() - 2400;
            q.drain(..n);
        }
        q.extend(p.as_chunks::<4>().0.iter().map(|[a, b, c, d]| {
            [
                i16::from_le_bytes([*a, *b]) as f32 / 32768.,
                i16::from_le_bytes([*c, *d]) as f32 / 32768.,
            ]
        }));
    }

    // A recorder owns a separate track so muting the speakers or changing
    // the playback volume never alters the recorded application audio.
    pub(crate) fn record_block(&self, seq: Option<u16>, data: &[u8]) -> Option<([u8; BYTES], Option<u64>)> {
        if data.len() == LEGACY {
            self.push(data);
        } else {
            self.push_opus(seq?, data.to_vec());
        }
        let mut state = self.0.lock().unwrap();
        if !state.fill(0) || state.pcm.len() < 960 {
            return None;
        }
        let mut pcm = [0; BYTES];
        let samples = pcm.as_chunks_mut::<2>().0;
        for (out, sample) in samples.iter_mut().zip(state.pcm.drain(..960).flatten()) {
            out.copy_from_slice(&((sample * 32768.) as i16).to_le_bytes());
        }
        let stamp = state.opus.as_ref().and_then(|stream| stream.rendered_at);
        Some((pcm, stamp))
    }
    #[cfg(test)]
    pub fn len(&self) -> usize {
        let state = self.0.lock().unwrap();
        state.pcm.len()
            + state
                .opus
                .as_ref()
                .map_or(0, |s| s.stats().buffered_ms * 48)
    }
    pub fn play(
        &self,
        tap: crate::audio::Tap,
        port: &crate::audio::Port,
        controls: Arc<crate::audio::Controls>,
    ) -> Result<Playback> {
        let device = port.output()?;
        let config = device.default_output_config()?;
        self.clear();
        let (error, errors) = mpsc::channel();
        let stream = match config.sample_format() {
            SampleFormat::F32 => speaker::<f32>,
            SampleFormat::I16 => speaker::<i16>,
            SampleFormat::U16 => speaker::<u16>,
            SampleFormat::I32 => speaker::<i32>,
            _ => bail!("Nepodporovaný formát zvuku."),
        }(&device, &config.into(), self.clone(), error, tap, controls)?;
        stream.play()?;
        Ok(Playback {
            output: crate::audio::Output::new(&device),
            _stream: stream,
            errors,
        })
    }
}
pub struct Playback {
    pub(crate) output: crate::audio::Output,
    _stream: Stream,
    pub errors: mpsc::Receiver<String>,
}
fn speaker<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: &StreamConfig,
    track: Track,
    error: mpsc::Sender<String>,
    tap: crate::audio::Tap,
    controls: Arc<crate::audio::Controls>,
) -> Result<Stream> {
    let channels = config.channels as usize;
    let rate = config.sample_rate.0;
    let mut echo = [0f32; 480];
    let mut filled = 0;
    let (mut phase, mut playing, mut value) = (rate, false, [0f32; 2]);
    Ok(device.build_output_stream(
        config,
        move |buf: &mut [T], _| {
            buf.fill(T::EQUILIBRIUM);
            if crate::net::media_blocked() {
                return;
            }
            let Ok(mut q) = track.0.try_lock() else {
                return;
            };
            let target = track.1.load(std::sync::atomic::Ordering::Relaxed) as usize;
            let target = if target == 0 { 1920 } else { target * 48 };
            if !playing && q.opus.is_none() && q.pcm.len() < target {
                return;
            }
            playing = true;
            let step = if let Some(stream) = &q.opus {
                let stats = stream.stats();
                playback_rate(
                    q.pcm.len() + stats.buffered_ms * 48,
                    target.max(stats.target_ms * 48),
                )
            } else {
                playback_rate(q.pcm.len(), target)
            };
            let gain = controls.output_gain() * f32::from(track.volume()) / 100.;
            for frame in buf.chunks_exact_mut(channels) {
                while phase >= rate {
                    if !q.fill(target) {
                        playing = false;
                        return;
                    }
                    let next = q.pcm.pop_front().unwrap();
                    value = next.map(|sample| sample * gain);
                    // Downmix only the reference used by the local microphone.
                    // Playback and the transmitted application stream stay stereo.
                    echo[filled] = (value[0] + value[1]) * 0.5;
                    filled += 1;
                    if filled == echo.len() {
                        tap.push(&echo);
                        filled = 0;
                    }
                    phase -= rate;
                }
                phase += step;
                if channels == 1 {
                    frame[0] = T::from_sample((value[0] + value[1]) * 0.5);
                } else {
                    frame[0] = T::from_sample(value[0]);
                    frame[1] = T::from_sample(value[1]);
                }
            }
        },
        move |e| {
            let _ = error.send(e.to_string());
        },
        None,
    )?)
}

#[test]
fn stereo_timing_survives_reordering_and_has_bounded_effect() {
    let track = Track::default();
    let mut tx = opus::Senders::default();
    let frame = tx.encode(&vec![1; BYTES], opus::SOUND).unwrap();
    track.push_opus(2, opus::with_timestamp(&frame, 120_000).unwrap());
    track.push_opus(1, opus::with_timestamp(&frame, 100_000).unwrap());
    assert_eq!(track.0.lock().unwrap().anchor.unwrap().0, 120_000);
    assert_eq!(
        track.align_video(std::time::Duration::ZERO, Some(40_000)),
        41
    );
    assert_eq!(
        track.align_video(std::time::Duration::ZERO, Some(u64::MAX)),
        40
    );
    assert!(opus::with_timestamp(&vec![opus::SOUND; opus::MAX], 1).is_none());
    assert!(opus::with_timestamp(&[opus::VOICE, 2], 1).is_none());
    track.clear();
    assert!(track.0.lock().unwrap().anchor.is_none());
}

#[test]
fn recording_block_uses_only_application_audio() {
    let track = Track::default();
    for _ in 0..3 {
        assert!(track.record_block(None, &[7; LEGACY]).is_none());
    }
    assert_eq!(track.record_block(None, &[7; LEGACY]).unwrap(), ([7; BYTES], None));
    let mut tx = opus::Senders::default();
    let mut decoded = false;
    for seq in 0..5 {
        let packet = tx.encode(&[6; BYTES], opus::SOUND).unwrap();
        let timed = opus::with_timestamp(&packet, 123 + u64::from(seq) * 20_000).unwrap();
        if let Some((block, captured)) = track.record_block(Some(seq), &timed) {
            assert_eq!(captured, Some(123 + u64::from(seq - 1) * 20_000));
            decoded |= block.iter().any(|b| *b != 0);
        }
    }
    assert!(decoded);
}

#[test]
fn stereo_opus_plays_in_order_and_clear_discards_old_audio() {
    let track = Track::default();
    let mut tx = opus::Senders::default();
    let frames: Vec<_> = (0..4)
        .map(|i| tx.encode(&vec![i + 1; BYTES], opus::SOUND).unwrap())
        .collect();
    for i in [1, 0, 2] {
        track.push_opus(i as u16, frames[i].clone());
    }
    assert_eq!(track.len(), 3 * 960);
    track.push(&[1; LEGACY]);
    {
        let mut state = track.0.lock().unwrap();
        for _ in 0..3 {
            assert!(state.fill(1920));
            assert_eq!(state.pcm.len(), 960);
            assert!(state.pcm.iter().flatten().any(|x| x.abs() > 0.001));
            state.pcm.clear();
        }
    }
    let stats = track.stats().unwrap();
    assert_eq!((stats.played, stats.plc), (3, 0));
    track.clear();
    assert!(track.stats().is_none());
    track.push(&[1; LEGACY]);
    assert_eq!(track.len(), 240);
}

#[test]
fn application_audio_tracks_only_bounded_local_video_delay() {
    use std::time::Duration;
    let track = Track::default();
    assert_eq!(track.align(Duration::from_secs(2)), 41);
    for _ in 0..100 {
        track.align(Duration::from_secs(2));
    }
    assert_eq!(track.align(Duration::from_secs(2)), 85);
    for _ in 0..100 {
        track.align(Duration::ZERO);
    }
    assert_eq!(track.align(Duration::ZERO), 30);
    assert_eq!(playback_rate(2400, 2300), 48000);
    assert_eq!(playback_rate(5000, 2000), 48240);
    assert_eq!(playback_rate(0, 3000), 47760);
    track.clear();
    assert_eq!(track.align(Duration::ZERO), 39);
}
