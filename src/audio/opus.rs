//! One codec state per sender and media kind. Only the encrypted audio record
//! carries the format marker. Legacy 640/960 byte payloads stay unambiguous.
use super::{PACKET, dsp::Converter};
use opusic_c::{Application, Bitrate, Channels, Decoder, Encoder, InbandFec, SampleRate, Signal};
use std::collections::VecDeque;
use std::time::{Duration, Instant};
#[cfg(test)]
mod tests;

const RATE: SampleRate = SampleRate::Hz48000;
pub(crate) const LEGACY: usize = 640;
pub(crate) const VOICE: u8 = 0x91;
pub(crate) const SOUND: u8 = 0x92;
pub(crate) const TIMED_SOUND: u8 = 0x93;
pub(crate) fn with_timestamp(data: &[u8], captured: u64) -> Option<Vec<u8>> {
    if data.first() != Some(&SOUND) || !(2..=MAX - 8).contains(&data.len()) {
        return None;
    }
    let mut out = Vec::with_capacity(data.len() + 8);
    out.extend_from_slice(data);
    out[0] = TIMED_SOUND;
    out.extend_from_slice(&captured.to_be_bytes());
    Some(out)
}
pub(crate) const MAX: usize = 630;
const FRAME_MS: usize = 20;
const LIMIT: usize = 8;
const RESTART: Duration = Duration::from_millis(350);

#[derive(Default)]
pub(crate) struct Senders {
    mono: Option<Encoder>,
    stereo: Option<Encoder>,
    legacy: Option<Converter>,
}

impl Senders {
    pub fn reset_voice(&mut self) {
        self.mono = None;
        self.legacy = None;
    }
    pub fn reset_sound(&mut self) {
        self.stereo = None;
    }
    pub fn encode(&mut self, pcm: &[u8], kind: u8) -> Option<Vec<u8>> {
        let (slot, channels, app, rate) = match kind {
            VOICE if pcm.len() == PACKET * 2 => {
                (&mut self.mono, Channels::Mono, Application::Voip, 64_000)
            }
            SOUND if pcm.len() == PACKET * 4 => (
                &mut self.stereo,
                Channels::Stereo,
                Application::Audio,
                192_000,
            ),
            _ => return None,
        };
        if slot.is_none() {
            let mut enc = Encoder::new(channels, RATE, app).ok()?;
            enc.set_bitrate(Bitrate::Value(rate)).ok()?;
            enc.set_complexity(7).ok()?;
            enc.set_vbr(true).ok()?;
            enc.set_vbr_constraint(true).ok()?;
            if kind == VOICE {
                enc.set_signal(Signal::Voice).ok()?;
                enc.set_inband_fec(InbandFec::Mode1).ok()?;
                enc.set_packet_loss(10).ok()?;
            }
            *slot = Some(enc);
        }
        let mut samples = [0u16; PACKET * 2];
        for (x, b) in samples.iter_mut().zip(pcm.as_chunks::<2>().0) {
            *x = u16::from_le_bytes(*b);
        }
        let mut buf = [0u8; MAX];
        buf[0] = kind;
        // The first VBR stereo packet can fill the entire output slice.
        // Reserve the timestamp before encoding, never truncate Opus data.
        let end = if kind == SOUND { MAX - 8 } else { MAX };
        let size = slot
            .as_mut()?
            .encode_to_slice(&samples[..pcm.len() / 2], &mut buf[1..end])
            .ok()?;
        Some(buf[..1 + size].to_vec())
    }
    pub fn legacy(&mut self, pcm: &[u8]) -> Option<[u8; LEGACY]> {
        if pcm.len() != PACKET * 2 {
            return None;
        }
        if self.legacy.is_none() {
            self.legacy = Some(Converter::new(48_000, 16_000).ok()?);
        }
        let mut input = [0.; PACKET];
        for (x, b) in input.iter_mut().zip(pcm.as_chunks::<2>().0) {
            *x = f32::from(i16::from_le_bytes(*b));
        }
        let mut out = [0.; LEGACY / 2];
        if self.legacy.as_mut()?.process(&input, &mut out) != (PACKET, LEGACY / 2) {
            return None;
        }
        let mut data = [0; LEGACY];
        for (b, x) in data.as_chunks_mut::<2>().0.iter_mut().zip(out) {
            *b = (x as i16).to_le_bytes();
        }
        Some(data)
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct Stats {
    pub jitter_ms: f32,
    pub target_ms: usize,
    pub buffered_ms: usize,
    pub kbps: f32,
    pub played: u64,
    pub fec: u64,
    pub plc: u64,
    pub late: u64,
    pub dropped: u64,
    pub restarts: u64,
}
struct Packet {
    captured: Option<u64>,
    seq: u16,
    data: Vec<u8>,
}

pub(crate) struct Stream {
    decoder: Decoder,
    kind: u8,
    queue: VecDeque<Packet>,
    next: Option<u16>,
    pub(crate) rendered_at: Option<u64>,
    arrival: Option<(u16, Instant)>,
    playing: bool,
    target: usize,
    stable: usize,
    missing: usize,
    // Fractional cursor within an already decoded mono frame. Clock
    // correction is separate from network packet order and Opus state.
    voice: Option<Box<[f32; PACKET]>>,
    cursor: f64,
    speed: f64,
    stats: Stats,
}

impl Stream {
    pub fn new(kind: u8) -> Option<Self> {
        let channels = match kind {
            VOICE => Channels::Mono,
            SOUND => Channels::Stereo,
            _ => return None,
        };
        Some(Self {
            decoder: Decoder::new(channels, RATE).ok()?,
            kind,
            queue: VecDeque::with_capacity(LIMIT + 1),
            next: None,
            rendered_at: None,
            arrival: None,
            playing: false,
            target: 2,
            stable: 0,
            missing: 0,
            voice: (kind == VOICE).then(|| Box::new([0.; PACKET])),
            cursor: PACKET as f64,
            speed: 1.,
            stats: Stats::default(),
        })
    }

    pub fn stats(&self) -> Stats {
        Stats {
            target_ms: self.target * FRAME_MS,
            buffered_ms: self.queue.len() * FRAME_MS
                + (PACKET as f64 - self.cursor).max(0.) as usize / 48,
            ..self.stats
        }
    }
    #[cfg(test)]
    pub fn test_peak(&self) -> Option<f32> {
        let mut preview = Decoder::new(Channels::Mono, RATE).ok()?;
        let mut pcm = [0.; PACKET];
        preview
            .decode_float_to_slice(&self.queue.front()?.data[1..], &mut pcm, false)
            .ok()?;
        Some(pcm.into_iter().map(f32::abs).fold(0., f32::max))
    }

    pub fn push(&mut self, seq: u16, data: Vec<u8>, now: Instant) -> bool {
        self.push_timed(seq, data, now, None)
    }

    pub(crate) fn push_timed(&mut self, seq: u16, data: Vec<u8>, now: Instant, captured: Option<u64>) -> bool {
        if !(2..=MAX).contains(&data.len())
            || data[0] != self.kind
            || self.decoder.get_nb_samples(&data[1..]).ok() != Some(PACKET)
        {
            return false;
        }
        let mut base = self.next.unwrap_or(seq);
        let distance = seq.wrapping_sub(base) as i16;
        if self
            .arrival
            .is_some_and(|(_, t)| now.saturating_duration_since(t) > RESTART)
            || distance > 32
        {
            self.queue.clear();
            self.cursor = PACKET as f64;
            self.speed = 1.;
            self.playing = false;
            self.arrival = None;
            self.stable = 0;
            self.missing = 0;
            self.stats.jitter_ms = 0.;
            self.target = 2;
            let _ = self.decoder.reset();
            base = seq;
        } else if distance < 0 {
            if self.playing || distance < -4 || self.missing != 0 || self.stats.played > 0 {
                self.stats.late += 1;
                return false;
            }
            base = seq;
        }
        let offset = seq.wrapping_sub(base);
        let pos = self
            .queue
            .partition_point(|p| p.seq.wrapping_sub(base) < offset);
        if self.queue.get(pos).is_some_and(|p| p.seq == seq) {
            return false;
        }
        self.next = Some(base);
        // Use the packet arrival clock, never the audio callback's batch time.
        if let Some((prev, t)) = self.arrival {
            let step = seq.wrapping_sub(prev) as i16;
            if step > 0 {
                let ms = now.saturating_duration_since(t).as_secs_f32() * 1000.;
                let delta = (ms - step as f32 * FRAME_MS as f32).abs().min(120.);
                self.stats.jitter_ms += (delta - self.stats.jitter_ms) / 16.;
                self.arrival = Some((seq, now));
                let wanted =
                    (2 + (self.stats.jitter_ms * 3. / FRAME_MS as f32).floor() as usize).min(5);
                if wanted >= self.target {
                    self.stable = 0;
                    self.target = wanted;
                } else {
                    self.stable += 1;
                    if self.stable >= 150 {
                        self.target -= 1;
                        self.stable = 0;
                    }
                }
            }
        } else {
            self.arrival = Some((seq, now));
        }
        let kbps = (data.len() - 1) as f32 * 8. / FRAME_MS as f32;
        self.stats.kbps = if self.stats.kbps == 0. {
            kbps
        } else {
            self.stats.kbps + (kbps - self.stats.kbps) / 50.
        };
        self.queue.insert(pos, Packet { seq, data, captured });
        if self.queue.len() > LIMIT {
            self.stats.dropped += (self.queue.len() - self.target) as u64;
            self.queue.drain(..self.queue.len() - self.target);
            self.next = self.queue.front().map(|p| p.seq);
            let _ = self.decoder.reset();
        }
        true
    }

    // Use up to 1% clock correction to grow or shrink a live buffer without
    // inserting a silent frame. The stereo player has its own video clock.
    pub fn render_voice(&mut self, out: &mut [f32; PACKET]) -> bool {
        let Some(mut pcm) = self.voice.take() else {
            return false;
        };
        let gap = self.stats().buffered_ms as f64 - (self.target * FRAME_MS) as f64;
        let target = if gap.abs() < 8. {
            1.
        } else {
            1. + (gap / 2000.).clamp(-0.01, 0.01)
        };
        self.speed += (target - self.speed) * 0.1;
        let mut got = false;
        out.fill(0.);
        for sample in out {
            if self.cursor >= PACKET as f64 {
                if !self.render(&mut *pcm, 0) {
                    self.cursor = PACKET as f64;
                    self.speed = 1.;
                    break;
                }
                self.cursor -= PACKET as f64;
            }
            let idx = self.cursor as usize;
            let next = pcm[(idx + 1).min(PACKET - 1)];
            *sample = pcm[idx] + (next - pcm[idx]) * self.cursor.fract() as f32;
            self.cursor += self.speed;
            got = true;
        }
        self.voice = Some(pcm);
        got
    }

    // Consume exactly one 20 ms frame. A following FEC carrier remains queued
    // for normal playback. Count recovery only if libopus reports real LBRR.
    pub fn render(&mut self, out: &mut [f32], minimum: usize) -> bool {
        out.fill(0.);
        let required = if self.kind == VOICE {
            PACKET
        } else {
            PACKET * 2
        };
        if out.len() != required {
            return false;
        }
        let depth = self.target.max(minimum.min(5));
        if !self.playing {
            if self.queue.len() < depth {
                return false;
            }
            self.playing = true;
        }
        let Some(mut seq) = self.next else {
            return false;
        };
        let mut join = None;
        // Shed accumulated excess latency one block at a time, keeping decoder state.
        if self.queue.len() > depth + 2 && self.queue.front().is_some_and(|p| p.seq == seq) {
            let p = self.queue.pop_front().unwrap();
            if self
                .decoder
                .decode_float_to_slice(&p.data[1..], out, false)
                .is_ok()
            {
                join = Some([out[required - 2], out[required - 1]]);
            }
            seq = seq.wrapping_add(1);
            self.stats.dropped += 1;
        }
        let ready = self.queue.front().is_some_and(|p| p.seq == seq);
        let mut decoded = false;
        // Preserve the timestamp of the block actually rendered, after reordering.
        self.rendered_at = None;
        if ready {
            let p = self.queue.pop_front().unwrap();
            self.rendered_at = p.captured;
            decoded = self
                .decoder
                .decode_float_to_slice(&p.data[1..], out, false)
                .ok()
                == Some(PACKET);
        }
        if !decoded {
            if self.missing >= 2 {
                self.playing = false;
                self.stats.restarts += 1;
                self.target = (self.target + 1).min(5);
                self.stable = 0;
                self.next = self.queue.front().map(|p| p.seq);
                self.missing = 0;
                let _ = self.decoder.reset();
                out.fill(0.);
                return false;
            }
            if self.kind == VOICE
                && let Some(carrier) = self.queue.front().filter(|p| p.seq == seq.wrapping_add(1))
            {
                let bytes = &carrier.data[1..];
                // SAFETY: received packets were limited to MAX bytes at insertion.
                if unsafe { opusic_sys::opus_packet_has_lbrr(bytes.as_ptr(), bytes.len() as i32) }
                    == 1
                {
                    decoded =
                        self.decoder.decode_float_to_slice(bytes, out, true).ok() == Some(PACKET);
                    if decoded {
                        self.stats.fec += 1;
                    }
                }
            }
            if !decoded {
                self.stats.plc += 1;
                if self.decoder.decode_float_to_slice(&[], out, false).ok() != Some(PACKET) {
                    out.fill(0.);
                }
            }
        }
        self.missing = if decoded { 0 } else { self.missing + 1 };
        if let Some(prev) = join {
            let channels = required / PACKET;
            for (i, x) in out[..96 * channels].iter_mut().enumerate() {
                let weight = (i / channels) as f32 / 96.;
                *x = prev[2 - channels + i % channels] * (1. - weight) + *x * weight;
            }
        }
        self.next = Some(seq.wrapping_add(1));
        self.stats.played += 1;
        true
    }
}
