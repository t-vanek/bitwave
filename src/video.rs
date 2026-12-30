#[cfg(test)]
pub use crate::av1::sample;
use crate::av1::{Pixels, Surface};
use crate::metrics::Stage;
pub(crate) mod adapt;
pub(crate) mod ladder;
pub mod negotiation;
mod rate_control;
mod receive;
use anyhow::{Result, ensure};
use eframe::egui;
use rate_control::FfmpegQuality;
use receive::ReceiveQueue;
use std::{
    sync::{Arc, Mutex, atomic::Ordering},
    thread,
};
use tokio::sync::watch;

use crate::{net::MAX_FRAME, room::Id};
// This is the minimum user-selectable ceiling, not the height of a window.
pub const MIN_HEIGHT: u32 = 1080;
pub const MIN_FRAME: u32 = 16;
pub const RATES: [u32; 5] = [15, 24, 30, 45, 60];

// park_timeout is interruptible by GPU completion, but its deadline on
// Windows can otherwise slip by another ~15 ms. Keep the request local to
// active capture or synthetic measurement, never to the lifetime of the UI.
#[link(name = "winmm")]
unsafe extern "system" {
    fn timeBeginPeriod(period: u32) -> u32;
    fn timeEndPeriod(period: u32) -> u32;
}

#[must_use]
pub(crate) struct VideoTimer(bool);
impl VideoTimer {
    pub(crate) fn start() -> Self {
        // SAFETY: 1 ms is requested by value. On failure keep normal timers.
        Self(unsafe { timeBeginPeriod(1) } == 0)
    }
}
impl Drop for VideoTimer {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: exactly one matching release per successful request.
            unsafe {
                timeEndPeriod(1);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[repr(u32)]
pub enum VideoCodec {
    #[default]
    Av1,
    H264,
    Hevc,
    Vp8,
    Vp9,
}
impl VideoCodec {
    pub const ALL: [Self; 5] = [Self::Av1, Self::H264, Self::Hevc, Self::Vp8, Self::Vp9];
    pub fn label(self) -> &'static str {
        match self {
            Self::Av1 => "AV1",
            Self::H264 => "H.264",
            Self::Hevc => "H.265",
            Self::Vp8 => "VP8",
            Self::Vp9 => "VP9",
        }
    }
    pub fn supports(self, color: Color) -> bool {
        matches!(self, Self::Av1 | Self::Hevc) || color == Color::Sdr8
    }
    // VPx uses two reserved combinations. Keep legacy headers unchanged.
    pub fn flags(self, color: Color) -> u8 {
        if matches!(self, Self::Vp8 | Self::Vp9) {
            return match color {
                Color::Sdr8 => 0x28,
                Color::Sdr10 => 0x18,
                Color::Hdr10 => 0x38,
            } | if self == Self::Vp8 { 4 } else { 0 };
        }
        (color.flags() & !0x42)
            | match self {
                Self::Av1 => 2,
                Self::H264 => 0x42,
                Self::Hevc => 0x40,
                Self::Vp8 | Self::Vp9 => unreachable!(),
            }
    }
    pub fn parse(flags: u8) -> Result<(Self, Color)> {
        match flags & !(CAPTURE_TIME | 1) {
            0x2c => return Ok((Self::Vp8, Color::Sdr8)),
            0x28 => return Ok((Self::Vp9, Color::Sdr8)),
            _ => {}
        }
        let codec = match flags & 0x42 {
            2 => Self::Av1,
            0x42 => Self::H264,
            0x40 => Self::Hevc,
            _ => anyhow::bail!("Neznámý kodek videa."),
        };
        let color = Color::parse((flags & !(CAPTURE_TIME | 0x40)) | 2)?;
        ensure!(codec.supports(color));
        Ok((codec, color))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[repr(u32)]
pub enum Color {
    #[default]
    Sdr8,
    Sdr10,
    Hdr10,
}
impl Color {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sdr8 => "SDR 8 bitů",
            Self::Sdr10 => "SDR 10 bitů",
            Self::Hdr10 => "HDR 10 bitů",
        }
    }
    pub fn flags(self) -> u8 {
        // AV1, visible dimensions, optional BT.709, high_bitdepth and PQ.
        match self {
            Self::Sdr8 => 2 | 8 | BT709,
            Self::Sdr10 => 2 | 8 | BT709 | 16,
            Self::Hdr10 => 2 | 8 | 16 | 32,
        }
    }
    fn parse(flags: u8) -> Result<Self> {
        [Self::Sdr8, Self::Sdr10, Self::Hdr10]
            .into_iter()
            .find(|mode| mode.flags() == flags & !1)
            .ok_or_else(|| anyhow::anyhow!("Nepodporovaný barevný formát videa."))
    }
}
// Local preference only. The wire offer describes the resulting codec and format.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u32)]
pub enum EncoderChoice {
    D3d12 = 0,
    Cpu = 1,
    Nvenc = 2,
    Amf = 3,
    Qsv = 4,
    #[default]
    Auto = 5,
}

impl EncoderChoice {
    pub fn label(self) -> &'static str {
        if self == Self::Auto {
            "Automaticky"
        } else {
            crate::av1::backend_label(self as u32)
        }
    }
    pub fn supports(self, codec: VideoCodec) -> bool {
        match self {
            Self::Auto => true,
            Self::Cpu => matches!(codec, VideoCodec::Av1 | VideoCodec::Vp8 | VideoCodec::Vp9),
            _ => matches!(codec, VideoCodec::Av1 | VideoCodec::H264 | VideoCodec::Hevc),
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u32)]
pub enum PictureEffect {
    #[default]
    Original,
    Gray,
    Vivid,
    Warm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ShareEffects {
    pub picture: PictureEffect,
    pub volume: u8,
    pub mono: bool,
}
impl Default for ShareEffects {
    fn default() -> Self {
        Self {
            picture: PictureEffect::Original,
            volume: 100,
            mono: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Quality {
    pub effects: ShareEffects,
    pub encoder: EncoderChoice,
    pub codec: VideoCodec,
    pub color: Color,
    pub height: u32,
    pub fps: u32,
    pub kbps: u32,
    // Retain the old boolean so a rollback can still read both settings files.
    pub adaptive: bool,
    pub rate_mode: crate::metrics::RateMode,
}

impl Default for Quality {
    fn default() -> Self {
        Self {
            effects: Default::default(),
            encoder: EncoderChoice::Auto,
            codec: VideoCodec::Av1,
            color: Color::Sdr8,
            height: 1080,
            fps: 60,
            kbps: 8_000,
            adaptive: true,
            rate_mode: Default::default(),
        }
    }
}

impl Quality {
    pub fn mode(self) -> crate::metrics::RateMode {
        if self.adaptive {
            self.rate_mode
        } else {
            crate::metrics::RateMode::Manual
        }
    }
    pub fn set_mode(&mut self, mode: crate::metrics::RateMode) {
        self.adaptive = mode != crate::metrics::RateMode::Manual;
        self.rate_mode = if self.adaptive {
            mode
        } else {
            Default::default()
        };
    }
    pub fn validate(self) -> Result<()> {
        ensure!(self.height >= MIN_HEIGHT, "Neplatné nastavení přenosu.");
        self.validate_encoder()
    }

    fn validate_encoder(self) -> Result<()> {
        ensure!(
            (MIN_FRAME..=BOUNDS.1).contains(&self.height)
                && self.height.is_multiple_of(2)
                && RATES.contains(&self.fps)
                && (500..=100_000).contains(&self.kbps),
            "Neplatné nastavení přenosu."
        );
        Ok(())
    }

    pub fn label(self) -> String {
        let rate = if self.kbps.is_multiple_of(1000) {
            (self.kbps / 1000).to_string()
        } else {
            format!("{:.1}", self.kbps as f32 / 1000.).replace('.', ",")
        };
        format!("{}p  ·  {} FPS  ·  {rate} Mb/s", self.height, self.fps)
    }

    pub fn period(self) -> std::time::Duration {
        std::time::Duration::from_secs_f64(1. / self.fps as f64)
    }
}
pub const BOUNDS: (u32, u32) = (8192, 8192);
pub const BT709: u8 = 4;
const CAPTURE_TIME: u8 = 0x80;

// Keep the sequence/colour/dimensions prefix unchanged for distribution.
// The timestamp is part of the authenticated frame, never FFmpeg input.
pub(crate) fn stamp(frame: &mut Vec<u8>, captured: u64) {
    if (10..=MAX_FRAME - 8).contains(&frame.len()) && frame[4] & CAPTURE_TIME == 0 {
        frame[4] |= CAPTURE_TIME;
        frame.extend_from_slice(&captured.to_be_bytes());
    }
}
pub(crate) fn legacy_frame(frame: &mut Arc<Vec<u8>>) {
    if frame.len() > 17 && frame[4] & CAPTURE_TIME != 0 {
        let bytes = Arc::make_mut(frame);
        bytes[4] &= !CAPTURE_TIME;
        bytes.truncate(bytes.len() - 8);
    }
}
pub(crate) fn video_payload(packet: &[u8]) -> Result<(VideoCodec, Color, Option<u64>, &[u8])> {
    ensure!(packet.len() > 9);
    let (codec, color) = VideoCodec::parse(packet[4])?;
    if packet[4] & CAPTURE_TIME == 0 {
        return Ok((codec, color, None, &packet[9..]));
    }
    ensure!(packet.len() > 17);
    let (data, stamp) = packet[9..].split_at(packet.len() - 17);
    Ok((
        codec,
        color,
        Some(u64::from_be_bytes(stamp.try_into()?)),
        data,
    ))
}

#[test]
fn timing_roundtrip_preserves_av1_and_legacy_prefix() {
    for mode in [Color::Sdr8, Color::Sdr10, Color::Hdr10] {
        let mut frame = vec![0; 32];
        frame[4] = mode.flags() | 1;
        let original = frame.clone();
        stamp(&mut frame, 99);
        assert_eq!(
            video_payload(&frame).unwrap(),
            (VideoCodec::Av1, mode, Some(99), &original[9..])
        );
        assert!(video_payload(&frame[..17]).is_err());
        let mut shared = Arc::new(frame);
        legacy_frame(&mut shared);
        assert_eq!(*shared, original);
    }
}

pub type Packet = (Id, Arc<Vec<u8>>);
pub type Preview = (Id, Arc<Surface>);

pub fn valid_frame(w: u32, h: u32) -> bool {
    (MIN_FRAME..=BOUNDS.0).contains(&w)
        && (MIN_FRAME..=BOUNDS.1).contains(&h)
        && w * h <= 8192 * 4320
        && w.is_multiple_of(2)
        && h.is_multiple_of(2)
}

pub fn fit(w: u32, h: u32, limit: u32) -> (u32, u32) {
    if h == 0 {
        return (0, 0);
    }
    let height = h.min(limit) & !1;
    let width = ((w as f64 * height as f64 / (2. * h as f64)).round() as u32 * 2).min(w & !1);
    (width, height)
}

use crate::av1::Codec;
use std::{
    collections::VecDeque,
    rc::Rc,
    time::{Duration, Instant},
};

struct Window {
    limit: usize,
    fast: u8,
    slow: u8,
    hold: u8,
    simulated_pressure: bool,
}
impl Default for Window {
    fn default() -> Self {
        let (min, max) = crate::metrics::queue_bounds();
        Self {
            limit: 3_usize.clamp(min, max),
            fast: 0,
            slow: 0,
            hold: 0,
            simulated_pressure: false,
        }
    }
}
impl Window {
    fn encoder_bounds(
        bounds: (usize, usize),
        size: (u32, u32),
        fps: u32,
        codec: VideoCodec,
    ) -> (usize, usize) {
        // A 4K frame may span two display intervals even when the previous
        // frame can retire before the next submission. Serializing that
        // workload after one stall can trap the encoder at half rate.
        if bounds == crate::metrics::QueueMode::Auto.bounds()
            && fps == 60
            && u64::from(size.0) * u64::from(size.1) >= 3840 * 2160
        {
            // Give slower AVC/HEVC jobs one more interval of overlap.
            // The hard cap stays below the native four-slot ring.
            match codec {
                VideoCodec::H264 | VideoCodec::Hevc => (3, 3),
                VideoCodec::Av1 => (2, 3),
                _ => bounds,
            }
        } else {
            bounds
        }
    }

    fn observe(&mut self, elapsed: Duration, budget: Duration) {
        self.adapt(
            elapsed,
            budget,
            crate::metrics::queue_bounds(),
            self.simulated_pressure || crate::av1::memory_pressure(),
        );
    }

    fn adapt(
        &mut self,
        elapsed: Duration,
        budget: Duration,
        (min, max): (usize, usize),
        pressure: bool,
    ) {
        // Only restrict future admissions. Jobs already submitted are still
        // drained in order, even after a sudden drop in the memory budget.
        if pressure {
            self.hold = 12;
        }
        if self.hold != 0 {
            self.hold -= 1;
            self.limit = 1;
            self.fast = 0;
            self.slow = 0;
            return;
        }
        self.limit = self.limit.clamp(min, max);
        if elapsed > budget * 2 {
            self.fast = 0;
            self.slow = self.slow.saturating_add(1);
            let ceiling = if self.slow >= 3 || elapsed > budget * 4 {
                1
            } else {
                2
            };
            self.limit = self.limit.min(ceiling).max(min);
        } else if elapsed <= budget {
            self.slow = 0;
            self.fast += 1;
            if self.fast >= 60 {
                self.limit = (self.limit + 1).min(max);
                self.fast = 0;
            }
        } else {
            self.slow = 0;
            self.fast = 0;
        }
    }
}

struct Pending {
    raw: Rc<Pixels>,
    start: Instant,
    submitted: Instant,
    scale: &'static str,
}
// One drained encoder may stay warm across a brief downscale. Never
// share reference state between streams, colors, or non-key pictures.
struct Standby {
    hw: Codec,
    size: (u32, u32),
    fps: u32,
    color: Color,
    qp: u32,
    since: Instant,
}
impl Standby {
    fn valid(&self) -> bool {
        self.since.elapsed() < Duration::from_secs(14)
            && !crate::av1::memory_pressure()
            && !crate::av1::device_lost()
    }
    fn matches(&self, q: Quality, size: (u32, u32)) -> bool {
        self.hw.kind == q.codec
            && self.size == size
            && self.fps == q.fps
            && self.color == q.color
            && self.valid()
    }
}
pub struct Compressor {
    prepared: Option<crate::av1::PreparedEncoder>,
    pub(crate) last_capture: Option<u64>,
    standby: Option<Standby>,
    pub quality: Quality,
    hw: Option<Codec>,
    rate: FfmpegQuality,
    size: (u32, u32),
    seq: u32,
    gop_frames: u32,
    jobs: VecDeque<Pending>,
    window: Window,
}
impl Compressor {
    pub fn new(quality: Quality) -> Result<Self> {
        quality.validate_encoder()?;
        Ok(Self {
            quality,
            prepared: None,
            last_capture: None,
            standby: None,
            hw: None,
            rate: Default::default(),
            size: (0, 0),
            seq: 0,
            gop_frames: 0,
            jobs: VecDeque::new(),
            window: Default::default(),
        })
    }
    pub fn dimensions(&self) -> (u32, u32) {
        self.size
    }
    pub(crate) fn limit_refresh(
        &mut self,
        status: crate::metrics::RateStatus,
        link: crate::metrics::LinkSample,
    ) {
        self.rate
            .refresh_limit(status, link.active_paths.max(link.measured_paths));
    }
    // Return true only if the capture format requires a new compressor.
    // A rate or policy edit preserves in-flight jobs, reference frames and
    // sequence numbers. QP changes wait for the next drained GOP boundary.
    fn update_target(&mut self, next: Quality) -> Result<bool> {
        if next == self.quality {
            return Ok(false);
        }
        next.validate_encoder()?;
        if self.format_changed(next) {
            return Ok(true);
        }
        self.quality = next;
        Ok(false)
    }
    pub(crate) fn format_changed(&self, next: Quality) -> bool {
        next.encoder != self.quality.encoder
            || next.codec != self.quality.codec
            || (next.height, next.color, next.fps)
                != (self.quality.height, self.quality.color, self.quality.fps)
    }
    // Keep sequence numbers monotonic across negotiated format changes. Old
    // frames must finish before the encoder for the new format is created.
    pub(crate) fn reconfigure(&mut self, next: Quality) -> Result<bool> {
        if self.update_target(next)? {
            self.prepared = None;
            if self.active() {
                return Ok(false);
            }
            // Preserve a larger drained encoder through the intermediate
            // FPS steps. On return, submit() also checks exact dimensions.
            if next.encoder != self.quality.encoder
                || next.codec != self.quality.codec
                || next.color != self.quality.color
                || self.window.simulated_pressure
            {
                self.standby = None;
            } else if next.height < self.quality.height && self.hw.is_some() {
                let [used, budget, tight, ..] = crate::av1::memory();
                if tight == 0
                    && budget.saturating_sub(used) >= 1024 * 1024 * 1024
                    && u64::from(self.size.0) * u64::from(self.size.1) <= 3840 * 2160
                {
                    self.standby = self.hw.take().map(|hw| Standby {
                        hw,
                        size: self.size,
                        fps: self.quality.fps,
                        qp: self.rate.qp,
                        color: self.quality.color,
                        since: Instant::now(),
                    });
                }
            }
            self.hw = None;
            self.gop_frames = 0;
            self.rate.discard_sample();
            self.size = (0, 0);
            self.quality = next;
        }
        Ok(true)
    }
    pub(crate) fn simulate_pressure(&mut self, enabled: bool) {
        self.window.simulated_pressure = enabled;
    }
    pub fn active(&self) -> bool {
        !self.jobs.is_empty()
    }
    pub fn submitted_key(&self) -> bool {
        self.gop_frames == 1
    }
    pub fn full(&self) -> bool {
        self.jobs.len() >= self.window.limit
    }
    pub fn arm(&self) -> Result<()> {
        if let Some(job) = self.jobs.front() {
            ensure!(
                job.start.elapsed() < Duration::from_secs(5),
                "GPU nedokončilo kódování videa."
            );
            self.hw.as_ref().unwrap().arm()?;
        }
        Ok(())
    }
    pub fn reset(&mut self) {
        self.prepared = None;
        self.last_capture = None;
        self.jobs.clear();
        self.standby = None;
        self.hw = None;
        self.gop_frames = 0;
        self.rate.discard_sample();
    }
    pub fn submit(&mut self, raw: Rc<Pixels>, key: bool, scale: &'static str) -> Result<bool> {
        if self.full() {
            return Ok(false);
        }
        let (w, h) = (raw.width, raw.height);
        ensure!(raw.color == self.quality.color && valid_frame(w, h));
        let resize = self.size != (w, h);
        // FFmpeg uses no B-frames. Count inputs including outstanding jobs.
        // FfmpegQuality statistics count completed packets and can span short GOPs.
        let boundary = key || resize || self.hw.is_none() || self.gop_frames >= self.quality.fps;
        // A keyframe on the same encoder is ordered behind the pending jobs.
        // Drain only when changing resources or the quantizer. Do not commit
        // rate-control changes until the native queue accepts this input.
        if self.active() && boundary {
            if resize || self.hw.is_none() {
                return Ok(false);
            }
            let now = Instant::now();
            let mut next = self.rate.clone();
            if next.adjust(self.quality, self.size, now) {
                return Ok(false);
            }
            let accepted = self.issue(raw, true, scale, now)?;
            if accepted {
                self.rate = next;
                self.prepared = None;
            }
            return Ok(accepted);
        }
        if resize {
            self.prepared = None;
            self.size = (w, h);
            self.rate = FfmpegQuality::new(self.quality, w, h);
            self.hw = None;
        }
        // The pinned FFmpeg D3D12VA implementation reads global_quality
        // at open. Reopen only on a changed, drained keyframe boundary.
        if boundary {
            let next = self.prepared.take();
            if self.rate.adjust(self.quality, self.size, Instant::now())
                && !next.is_some_and(|p| p.swap(&mut self.hw, self.rate.qindex()))
            {
                self.hw = None;
            }
        }
        self.issue(raw, boundary, scale, Instant::now())
    }
    fn issue(
        &mut self,
        raw: Rc<Pixels>,
        key: bool,
        scale: &'static str,
        start: Instant,
    ) -> Result<bool> {
        let (w, h) = self.size;
        if key
            && self.hw.is_none()
            && self
                .standby
                .as_ref()
                .is_some_and(|s| s.matches(self.quality, self.size))
            && let Some(slot) = self.standby.take()
            && slot.qp == self.rate.qp
        {
            self.hw = Some(slot.hw);
        }
        if self.hw.is_none() {
            self.hw = Codec::encoder(self.quality, w, h, self.rate.qindex());
            if self.hw.is_none() && self.standby.take().is_some() {
                // Some drivers allow only a single active encoder session.
                self.hw = Codec::encoder(self.quality, w, h, self.rate.qindex());
            }
        }
        let hw = self.hw.as_mut().ok_or_else(|| anyhow::anyhow!(
            "Nelze spustit {} při {w} × {h} v režimu {}. Zkus AV1 v SDR 8 bitů do 1080p a 30 FPS.",
            self.quality.codec.label(), self.quality.color.label()))?;
        if !hw.push(&raw, key)? {
            return Ok(false);
        }
        self.gop_frames = if key { 1 } else { self.gop_frames + 1 };
        // Opening a codec can take longer than two frame intervals.
        // Keep that cost in pipeline metrics, separate from the GPU wait.
        self.jobs.push_back(Pending {
            raw,
            start,
            submitted: Instant::now(),
            scale,
        });
        Ok(true)
    }
    pub fn poll(
        &mut self,
        metrics: &crate::metrics::Metrics,
    ) -> Result<Option<(Vec<u8>, &'static str)>> {
        if self.prepared.as_ref().is_some_and(|p| {
            p.expired() || self.window.simulated_pressure || crate::av1::memory_pressure()
        }) {
            self.prepared = None;
        }
        if self
            .standby
            .as_ref()
            .is_some_and(|s| self.window.simulated_pressure || !s.valid())
        {
            self.standby = None;
        }
        if !self.active() {
            return Ok(None);
        }
        let Some(data) = self
            .hw
            .as_mut()
            .unwrap()
            .pop(self.quality.color, self.seq)?
        else {
            return Ok(None);
        };
        let job = self.jobs.pop_front().unwrap();
        metrics
            .encoder_backend
            .store(self.hw.as_ref().unwrap().backend(), Ordering::Relaxed);
        if data.is_empty() {
            metrics.stage(Stage::Oversize);
            // All later reconstructions depend on this oversized frame.
            for _ in &self.jobs {
                metrics.gpu_skip();
            }
            self.reset();
            if self.rate.qp < 51 {
                self.rate.qp = (self.rate.qp + 10).min(51);
                ensure!(self.issue(job.raw, true, job.scale, job.start)?);
                return Ok(None);
            }
        } else {
            self.seq = self.seq.wrapping_add(1);
            self.rate.record(job.start, data[4] & 1 != 0, data.len());
            self.last_capture = job.raw.captured;
            self.prepare_boundary();
            metrics.content(self.rate.qindex(), self.rate.kind());
        }
        let elapsed = job.start.elapsed();
        self.window.adapt(
            elapsed,
            self.quality.period(),
            Window::encoder_bounds(
                crate::metrics::queue_bounds(),
                self.size,
                self.quality.fps,
                self.quality.codec,
            ),
            self.window.simulated_pressure || crate::av1::memory_pressure(),
        );
        metrics.pipeline(self.jobs.len(), self.window.limit, elapsed);
        Ok(Some((data, job.scale)))
    }
    // Predict just before the periodic keyframe. The real decision still
    // uses every completed frame and can reject a mismatched prediction.
    fn prepare_boundary(&mut self) {
        let q = self.quality;
        let remaining = q.fps.saturating_sub(self.gop_frames);
        if remaining != q.fps.div_ceil(16)
            || self.size.1 < 1440
            || q.fps < 45
            || !crate::metrics::PREPARE_ENCODER.load(Ordering::Relaxed)
            || crate::metrics::profile() == crate::metrics::Profile::Economy
            || self.window.simulated_pressure
            || self.standby.is_some()
            || self.prepared.is_some()
        {
            return;
        }
        let mut predicted = self.rate.clone();
        if !predicted.adjust(q, self.size, Instant::now()) {
            return;
        }
        let [used, budget, tight, ..] = crate::av1::memory();
        if tight == 0
            && budget.saturating_sub(used) >= 2 * 1024 * 1024 * 1024
            && u64::from(self.size.0) * u64::from(self.size.1) <= 3840 * 2160
        {
            self.prepared = crate::av1::PreparedEncoder::spawn(q, self.size, predicted.qindex());
        }
    }
    #[cfg(test)]
    pub fn encode(&mut self, raw: &Pixels, key: bool) -> Result<Vec<u8>> {
        ensure!(self.submit(Rc::new(raw.retained()), key, "test")?);
        let metrics = Default::default();
        let start = Instant::now();
        loop {
            if let Some((bytes, _)) = self.poll(&metrics)? {
                return Ok(bytes);
            }
            ensure!(start.elapsed() < Duration::from_secs(5));
            self.arm()?;
            thread::park_timeout(Duration::from_millis(100));
        }
    }
}

struct Output {
    captured: Option<u64>,
    #[cfg(test)]
    packet_seq: u32,
    received: Instant,
    id: Id,
    size: [u32; 2],
    color: Color,
    bytes: usize,
    start: Instant,
}
#[derive(Default)]
pub(crate) struct Player {
    av1: Option<Codec>,
    next: Option<(Id, u32)>,
    jobs: VecDeque<Output>,
    window: Window,
}
#[derive(PartialEq)]
pub(crate) enum Admission {
    Busy,
    Lost,
    Submitted,
}
impl Player {
    pub(crate) fn arm(&self) -> Result<()> {
        if let Some(job) = self.jobs.front() {
            ensure!(
                job.start.elapsed() < Duration::from_secs(4),
                "GPU nedokončilo dekódování videa."
            );
            self.av1.as_ref().unwrap().arm()?;
        }
        Ok(())
    }
    pub(crate) fn submit(&mut self, id: Id, packet: &[u8]) -> Result<Admission> {
        self.submit_output(id, packet, true, Instant::now())
    }

    fn submit_output(
        &mut self,
        id: Id,
        packet: &[u8],
        hdr: bool,
        received: Instant,
    ) -> Result<Admission> {
        ensure!(
            packet.len() > 9 && packet.len() <= MAX_FRAME,
            "Neplatná velikost snímku videa."
        );
        let (kind, color, captured, payload) = video_payload(packet)?;
        let seq = u32::from_be_bytes(packet[..4].try_into()?);
        let key = packet[4] & 1 != 0;
        let w = u16::from_be_bytes(packet[5..7].try_into()?) as u32;
        let h = u16::from_be_bytes(packet[7..9].try_into()?) as u32;
        ensure!(valid_frame(w, h));
        if self.jobs.len() >= self.window.limit {
            return Ok(Admission::Busy);
        }
        if self.next != Some((id, seq)) || self.av1.as_ref().is_none_or(|d| d.kind != kind) {
            if !key {
                return Ok(Admission::Lost);
            }
            if !self.jobs.is_empty() {
                return Ok(Admission::Busy);
            }
            self.av1 = Codec::decoder_for(kind);
        }
        let decoder = self
            .av1
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("Dekodér {} není k dispozici", kind.label()))?;
        let start = Instant::now();
        decoder.request_hdr(hdr);
        if !decoder.input(payload, key, [w, h], color)? {
            return Ok(Admission::Busy);
        }
        self.jobs.push_back(Output {
            captured,
            #[cfg(test)]
            packet_seq: seq,
            received,
            id,
            size: [w, h],
            color,
            bytes: packet.len(),
            start,
        });
        self.next = Some((id, seq.wrapping_add(1)));
        Ok(Admission::Submitted)
    }
    pub(crate) fn poll(
        &mut self,
        metrics: &crate::metrics::Metrics,
    ) -> Result<Option<(Id, Surface)>> {
        let Some(job) = self.jobs.front() else {
            return Ok(None);
        };
        let Some(mut image) = self.av1.as_mut().unwrap().output(job.size, job.color)? else {
            return Ok(None);
        };
        let job = self.jobs.pop_front().unwrap();
        image.received = Some(job.received);
        image.captured = job.captured;
        #[cfg(test)]
        {
            image.packet_seq = Some(job.packet_seq);
            // Capture before the next submission can overwrite the ring slot.
            // A UI Surface reference retains the allocation, not its contents.
            if let Some((sec, viewer)) = metrics.probe_request.lock().unwrap().take() {
                metrics
                    .network_probes
                    .lock()
                    .unwrap()
                    .record(sec, viewer, &image)?;
            }
        }
        let decoder = self.av1.as_ref().unwrap();
        let codec = match (decoder.kind, image.color) {
            (VideoCodec::Av1, Color::Sdr8) if decoder.software => "AV1 · SDR 8 bitů · CPU",
            (VideoCodec::H264, _) if decoder.software => "H.264 · SDR 8 bitů · CPU",
            (VideoCodec::Hevc, Color::Sdr8) if decoder.software => "H.265 · SDR 8 bitů · CPU",
            (VideoCodec::Vp8, _) => "VP8 · SDR 8 bitů · CPU",
            (VideoCodec::Vp9, _) if decoder.software => "VP9 · SDR 8 bitů · CPU",
            (VideoCodec::Vp9, _) => "VP9 · SDR 8 bitů · DX12",
            (VideoCodec::H264, _) => "H.264 · SDR 8 bitů · DX12",
            (VideoCodec::Hevc, Color::Sdr8) => "H.265 · SDR 8 bitů · DX12",
            (VideoCodec::Hevc, Color::Sdr10) => "H.265 · SDR 10 bitů · DX12",
            (VideoCodec::Hevc, Color::Hdr10) => "H.265 · HDR PQ 10 bitů · DX12",
            (_, Color::Sdr8) => "AV1 · SDR 8 bitů · DX12",
            (_, Color::Sdr10) => "AV1 · SDR 10 bitů · DX12",
            (_, Color::Hdr10) => "AV1 · HDR PQ 10 bitů · DX12",
        };
        let elapsed = job.start.elapsed();
        self.window
            .observe(elapsed, Duration::from_secs_f64(1. / 60.));
        metrics.pipeline(self.jobs.len(), self.window.limit, elapsed);
        metrics.frame((job.size[0], job.size[1]), job.bytes, 0, codec);
        Ok(Some((job.id, image)))
    }
    #[cfg(test)]
    fn decode(&mut self, id: Id, packet: &[u8]) -> Result<Option<Surface>> {
        let result = (|| {
            if self.submit(id, packet)? != Admission::Submitted {
                return Ok(None);
            }
            let start = Instant::now();
            let metrics = Default::default();
            loop {
                if let Some((_, image)) = self.poll(&metrics)? {
                    return Ok(Some(image));
                }
                ensure!(start.elapsed() < Duration::from_secs(5));
                self.av1.as_ref().unwrap().arm()?;
                thread::park_timeout(Duration::from_millis(100));
            }
        })();
        if result.is_err() {
            *self = Self::default();
        }
        result
    }
}

// Control changes must take priority even when the frame queue is full.
#[derive(Default)]
struct Inbox {
    paused: bool,
    stream: Option<(Id, u64)>,
    epoch: u64,
    frames: ReceiveQueue,
    closed: bool,
}
impl Inbox {
    fn switch(&mut self, stream: Option<(Id, u64)>) -> bool {
        if self.stream == stream {
            return false;
        }
        self.stream = stream;
        self.epoch = self.epoch.wrapping_add(1);
        self.frames.clear();
        true
    }
}
struct Sender {
    inbox: Arc<Mutex<Inbox>>,
    worker: thread::Thread,
}
impl Drop for Sender {
    fn drop(&mut self) {
        self.inbox.lock().unwrap().closed = true;
        self.worker.unpark();
    }
}
#[derive(Clone)]
pub struct VideoTx(Arc<Sender>);
impl VideoTx {
    // Forwarding continues on the network worker, but hidden tabs do not
    // retain a decoder or request repairs for intentionally skipped frames.
    pub fn visible(&self, visible: bool) -> Option<Id> {
        let mut inbox = self.0.inbox.lock().unwrap();
        if inbox.paused != visible {
            return None;
        }
        inbox.paused = !visible;
        inbox.frames.clear();
        inbox.epoch = inbox.epoch.wrapping_add(1);
        self.0.worker.unpark();
        inbox.stream.filter(|_| visible).map(|s| s.0)
    }
    pub fn set_stream(&self, stream: Option<(Id, u64)>) {
        if self.0.inbox.lock().unwrap().switch(stream) {
            self.0.worker.unpark();
        }
    }
    pub fn try_send(&self, packet: Packet) -> Result<(), Packet> {
        self.enqueue(packet, false)
    }
    pub(crate) fn enqueue(&self, packet: Packet, burst: bool) -> Result<(), Packet> {
        let mut inbox = self.0.inbox.lock().unwrap();
        if inbox.paused {
            return Ok(());
        }
        if inbox.stream.map(|s| s.0) != Some(packet.0) {
            return Err(packet);
        }
        if burst {
            inbox.frames.enqueue(packet, Instant::now(), true)?;
        } else {
            inbox.frames.push(packet, Instant::now())?;
        }
        drop(inbox);
        self.0.worker.unpark();
        Ok(())
    }
}

// Packets and GPU callbacks wake the same event loop. Keep ordered AV1
// references, but publish only the newest completed surface to egui.
pub fn player(
    redraw: Arc<Mutex<Option<egui::Context>>>,
    metrics: Arc<crate::metrics::Metrics>,
) -> (VideoTx, watch::Receiver<Option<Preview>>) {
    let inbox = Arc::new(Mutex::new(Inbox::default()));
    let rx = inbox.clone();
    let (out, latest) = watch::channel(None);
    let worker = thread::spawn(move || {
        let mut epoch = 0;
        let mut device_epoch = metrics.video_epoch.load(Ordering::Acquire);
        let mut player = Player::default();
        let mut waiting = None;
        let failed = |id| {
            metrics.video.request_repair(id);
            metrics.stage(Stage::DecodeDrop);
            metrics.skip();
            metrics.video_error();
        };
        loop {
            let current_device = metrics.video_epoch.load(Ordering::Acquire);
            let current = {
                let mut q = rx.lock().unwrap();
                if q.closed {
                    break;
                }
                if current_device != device_epoch {
                    q.frames.clear();
                    if let Some((id, _)) = q.stream.filter(|_| !q.paused) {
                        metrics.video.request_repair(id);
                    }
                }
                q.epoch
            };
            if epoch != current || current_device != device_epoch {
                // Drop the decoder and all outstanding surfaces. The bridge
                // retires resources still in use via their completion events.
                epoch = current;
                device_epoch = current_device;
                waiting = None;
                player = Player::default();
                out.send_replace(None);
            }
            let mut last = None;
            while let Some(job) = player.jobs.front() {
                let id = job.id;
                match player.poll(&metrics) {
                    Ok(Some(value)) => last = Some(value),
                    Ok(None) => break,
                    Err(_) => {
                        failed(id);
                        last = None;
                        player = Player::default();
                        break;
                    }
                }
            }
            if rx.lock().unwrap().epoch != epoch
                || metrics.video_epoch.load(Ordering::Acquire) != device_epoch
            {
                continue;
            }
            if let Some((id, image)) = last {
                if out.send(Some((id, Arc::new(image)))).is_err() {
                    break;
                }
                metrics.stage(Stage::Published);
                if let Some(ctx) = redraw.lock().unwrap().as_ref() {
                    ctx.request_repaint();
                }
            }
            if waiting.is_none() && player.jobs.len() < player.window.limit {
                let mut q = rx.lock().unwrap();
                if q.closed || q.epoch != epoch {
                    continue;
                }
                let now = Instant::now();
                if player.jobs.len() < q.frames.admissions(now, player.window.limit) {
                    waiting = q.frames.pop(now);
                }
                if waiting.is_none() && player.jobs.is_empty() {
                    // A packet, stream change or final sender drop wakes us.
                    drop(q);
                    thread::park();
                    continue;
                }
            }
            if let Some(mut pending) = waiting.take() {
                let id = pending.packet.0;
                for _ in 0..std::mem::take(&mut pending.skipped) {
                    metrics.stage(Stage::DecodeDrop);
                    metrics.skip();
                }
                let hdr = metrics.hdr_requested.load(Ordering::Acquire);
                match player.submit_output(id, &pending.packet.1, hdr, pending.at) {
                    Ok(Admission::Submitted) => {
                        metrics.receive_wait(pending.at.elapsed(), pending.jitter, pending.limit);
                        continue;
                    }
                    Ok(Admission::Busy) => {
                        if player.jobs.is_empty() {
                            if pending.at.elapsed() > Duration::from_secs(4) {
                                failed(id);
                                player = Player::default();
                                continue;
                            }
                            // A driver reporting busy with no completion event
                            // must never turn this worker into a spin loop.
                            thread::park_timeout(Duration::from_millis(5));
                        }
                        waiting = Some(pending);
                    }
                    Ok(Admission::Lost) => {
                        metrics.video.request_repair(id);
                        metrics.stage(Stage::DecodeDrop);
                        metrics.skip();
                        continue;
                    }
                    Err(_) => {
                        failed(id);
                        player = Player::default();
                        continue;
                    }
                }
            }
            if let Some(job) = player.jobs.front() {
                if player.arm().is_err() {
                    failed(job.id);
                    player = Player::default();
                } else {
                    thread::park_timeout(Duration::from_millis(50));
                }
            }
        }
    });
    (
        VideoTx(Arc::new(Sender {
            inbox,
            worker: worker.thread().clone(),
        })),
        latest,
    )
}

#[test]
fn profiles_and_native_aspect() {
    for h in [1080, 1102, 1440, 2160, 4320] {
        let q = Quality {
            height: h,
            ..Default::default()
        };
        assert!(q.validate().is_ok());
        assert_eq!(fit(7680, 4320, h).1, h);
    }
    for h in [0, 720, 1078, 1081, 8194] {
        assert!(
            Quality {
                height: h,
                ..Default::default()
            }
            .validate()
            .is_err()
        );
    }
    assert_eq!(fit(3440, 1440, 1440), (3440, 1440));
    assert_eq!(fit(3440, 1440, 1080), (2580, 1080));
    assert_eq!(fit(1080, 1920, 1080), (608, 1080));
    assert_eq!(fit(1921, 1081, 2160), (1920, 1080));
    assert!(
        Player::default()
            .decode(Default::default(), &[0, 0, 0, 0, 1, 1])
            .is_err()
    );
}
#[test]
fn encoder_choice_is_local_and_preserves_saved_quality() {
    use negotiation::Offer;
    let original: Quality =
        serde_json::from_str(r#"{"height":2160,"fps":60,"color":"Hdr10"}"#).unwrap();
    assert_eq!(original.encoder, EncoderChoice::Auto);
    let mut q = original;
    q.encoder = EncoderChoice::Cpu;
    let cpu = Offer::new((3840, 2160), q);
    assert_eq!((cpu.height, cpu.fps, cpu.color), (1080, 30, Color::Sdr8));
    q.encoder = EncoderChoice::Amf;
    assert_eq!(
        Offer::new((3840, 2160), q),
        Offer::new((3840, 2160), original)
    );
    assert!(Compressor::new(original).unwrap().format_changed(q));
    assert!(!EncoderChoice::Cpu.supports(VideoCodec::Hevc));
    assert!(!EncoderChoice::Qsv.supports(VideoCodec::Vp9));
}

#[test]
#[ignore = "AV1 D3D12 and software encoder switching"]
fn manual_encoder_switch() -> Result<()> {
    use EncoderChoice::*;
    let mut q = Quality {
        fps: 30,
        ..Default::default()
    };
    let mut encoder = Compressor::new(q)?;
    let mut player = Player::default();
    let raw = crate::av1::sample_color(1920, 1080, Color::Sdr8);
    for choice in [D3d12, Cpu, Auto, D3d12] {
        q.encoder = choice;
        assert!(encoder.reconfigure(q)?);
        let packet = encoder.encode(&raw, false)?;
        assert_ne!(packet[4] & 1, 0);
        assert!(player.decode(77, &packet)?.is_some());
        if choice != Auto {
            assert_eq!(encoder.hw.as_ref().unwrap().backend(), choice as u32);
        }
    }
    Ok(())
}

#[test]
fn codec_flags_are_unique_and_reject_invalid_formats() {
    let mut flags = std::collections::BTreeSet::new();
    for kind in VideoCodec::ALL {
        for color in [Color::Sdr8, Color::Sdr10, Color::Hdr10] {
            let f = kind.flags(color);
            assert!(flags.insert(f));
            if !kind.supports(color) {
                assert!(VideoCodec::parse(f).is_err());
                continue;
            }
            assert_eq!(
                VideoCodec::parse(f | CAPTURE_TIME | 1).unwrap(),
                (kind, color)
            );
        }
    }
    assert!(VideoCodec::parse(8 | BT709).is_err());
    assert_eq!(VideoCodec::Av1.flags(Color::Sdr8), 14);
}

#[test]
#[ignore = "Synthetic frames on a D3D12 device with AV1, H.264 and HEVC"]
fn hardware_codec_switch_and_recovery() -> Result<()> {
    let mut player = Player::default();
    let mut enc = Compressor::new(Quality::default())?;
    for (kind, color) in [
        (VideoCodec::Av1, Color::Sdr8),
        (VideoCodec::H264, Color::Sdr8),
        (VideoCodec::Hevc, Color::Sdr8),
        (VideoCodec::Hevc, Color::Hdr10),
        (VideoCodec::H264, Color::Sdr8),
        (VideoCodec::Av1, Color::Sdr8),
    ] {
        let q = Quality {
            codec: kind,
            color,
            ..Default::default()
        };
        assert!(enc.reconfigure(q)?);
        let raw = crate::av1::sample_color(1918, 1078, color);
        for i in 0..10 {
            let mut frame = enc.encode(&raw, i == 6)?;
            let key = frame[4] & 1 != 0;
            assert_eq!(VideoCodec::parse(frame[4])?, (kind, color));
            if i == 0 || i == 6 {
                assert!(key);
            }
            stamp(&mut frame, 123);
            if i == 4 {
                continue;
            }
            let image = player.decode(77, &frame)?;
            if i == 5 && !key {
                assert!(image.is_none());
                continue;
            }
            let image =
                image.ok_or_else(|| anyhow::anyhow!("missing picture {kind:?} {color:?} {i}"))?;
            assert_eq!(image.size, [1918, 1078]);
            assert_eq!((image.codec, image.color), (kind, color));
        }
    }
    Ok(())
}

#[test]
#[ignore = "VP8 and VP9 with D3D12 capture and display"]
fn vpx_switch_and_recovery() -> Result<()> {
    let mut player = Player::default();
    let mut enc = Compressor::new(Quality::default())?;
    for codec in [VideoCodec::Vp8, VideoCodec::Vp9, VideoCodec::Vp8] {
        let q = Quality {
            codec,
            color: Color::Sdr8,
            fps: 30,
            ..Default::default()
        };
        assert_eq!(crate::av1::codec_rates(codec, 1920, 1080, q.color, true), 7);
        assert_eq!(crate::av1::codec_rates(codec, 3840, 2160, q.color, true), 0);
        assert!(enc.reconfigure(q)?);
        let raw = crate::av1::sample_color(1918, 1078, q.color);
        for i in 0..8 {
            let frame = enc.encode(&raw, i == 6)?;
            if i == 4 {
                continue;
            }
            let image = player.decode(77, &frame)?;
            if i == 5 && frame[4] & 1 == 0 {
                assert!(image.is_none());
            } else {
                let image =
                    image.ok_or_else(|| anyhow::anyhow!("missing {codec:?} picture {i}"))?;
                assert_eq!(image.size, [1918, 1078]);
                assert_eq!(image.codec, codec);
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "AV1 D3D12 encode and decode hardware"]
fn hardware_av1_with_padding() -> Result<()> {
    assert!(crate::av1::available());
    println!(
        "FFmpeg libavcodec {}",
        crate::av1::ffmpeg_version().unwrap()
    );
    let mut player = Player::default();
    for (w, h) in [
        (1920, 1080),
        (2198, 1236),
        (2560, 1440),
        (3440, 1440),
        (3840, 2160),
    ] {
        let mut enc = Compressor::new(Quality {
            height: h,
            ..Default::default()
        })?;
        let raw = sample(w, h);
        let mut count = 0;
        for i in 0..12 {
            let frame = enc.encode(&raw, i % 6 == 0)?;
            if frame.is_empty() {
                continue;
            }
            assert_ne!(frame[4] & 2, 0);
            if let Some(image) = player.decode(Default::default(), &frame)? {
                assert_eq!(image.size, [w as usize, h as usize]);
                let px = image.pixel(16, 16);
                assert!(
                    px.r().abs_diff(120) < 20 && px.b() < 20 && px.g() < 20,
                    "{px:?}"
                );
                count += 1;
            }
        }
        println!("{w} × {h}: {count} frames");
        assert!(count >= 10);
    }
    Ok(())
}

#[test]
#[ignore = "AV1 D3D12 keyframe cadence with queued 4K HDR inputs"]
fn hardware_av1_keyframe_cadence() -> Result<()> {
    let before = crate::av1::memory();
    let q = Quality {
        height: 2160,
        color: Color::Hdr10,
        kbps: 45_000,
        ..Default::default()
    };
    let mut enc = Compressor::new(q)?;
    let raw = Rc::new(crate::av1::sample_color(3840, 2160, q.color));
    let metrics = crate::metrics::Metrics::default();
    let mut keys = Vec::new();
    let mut player = Player::default();
    let mut old_qp = 0;
    let mut constrained_qp = 0;
    let mut submitted = 0;
    let mut received = 0;
    let start = Instant::now();
    while received < 130 {
        ensure!(start.elapsed() < Duration::from_secs(12));
        while submitted < 130 && enc.submit(raw.clone(), submitted == 5, "cadence")? {
            assert_eq!(enc.submitted_key(), matches!(submitted, 0 | 5 | 65 | 125));
            match submitted {
                20 | 95 => {
                    let before = (enc.seq, enc.gop_frames, enc.jobs.len(), enc.rate.qp);
                    assert!(enc.active());
                    let requested = if submitted == 20 {
                        Quality {
                            kbps: 12_000,
                            adaptive: false,
                            ..q
                        }
                    } else {
                        q
                    };
                    assert!(!enc.update_target(requested)?);
                    assert_eq!(
                        before,
                        (enc.seq, enc.gop_frames, enc.jobs.len(), enc.rate.qp)
                    );
                    if submitted == 20 {
                        old_qp = enc.rate.qp;
                    }
                }
                64 => assert_eq!(enc.rate.qp, old_qp),
                65 => {
                    constrained_qp = enc.rate.qp;
                    assert!(constrained_qp > old_qp);
                }
                124 => assert_eq!(enc.rate.qp, constrained_qp),
                125 => assert!(enc.rate.qp < constrained_qp),
                _ => {}
            }
            submitted += 1;
        }
        if let Some((packet, _)) = enc.poll(&metrics)? {
            assert_eq!(u32::from_be_bytes(packet[..4].try_into()?), received);
            assert!(player.decode(77, &packet)?.is_some());
            if packet[4] & 1 != 0 {
                keys.push(received);
            }
            received += 1;
        } else {
            enc.arm()?;
            thread::park_timeout(Duration::from_millis(20));
        }
    }
    assert_eq!(keys, [0, 5, 65, 125]);
    let after = crate::av1::memory();
    let created = after[5] - before[5];
    let changed = after[6] - before[6];
    println!("Hardware encoder creations {created}, in-place changes {changed}");
    assert!(created >= 3);
    assert_eq!(changed, 0);
    println!(
        "4K HDR, 45 → 12 → 45 Mb/s, QP {old_qp} → {constrained_qp} → {}, {received} decoded frames",
        enc.rate.qp
    );
    Ok(())
}

#[test]
fn bitrate_changes_quantizer() {
    let mut q = Quality::default();
    let mut rate = FfmpegQuality::new(q, 1920, 1080);
    let start = rate.qp;
    q.kbps = 4000;
    assert!(FfmpegQuality::new(q, 1920, 1080).qp > start);
    let now = Instant::now();
    rate.record(now, true, 1_000_000);
    assert!(rate.adjust(q, (1920, 1080), now) && rate.qp > start);
    rate.record(now, true, 500_000);
    assert!(!rate.adjust(q, (1920, 1080), now + Duration::from_secs(1)));
}

#[test]
fn rate_and_policy_edits_preserve_codec_state() -> Result<()> {
    let mut enc = Compressor::new(Quality::default())?;
    enc.seq = 456;
    enc.gop_frames = 23;
    let changed = Quality {
        kbps: 3_000,
        adaptive: false,
        ..enc.quality
    };
    assert!(!enc.update_target(changed)?);
    assert_eq!((enc.quality, enc.seq, enc.gop_frames), (changed, 456, 23));
    assert!(enc.update_target(Quality { fps: 24, ..changed })?);
    assert!(enc.update_target(Quality {
        color: Color::Hdr10,
        ..changed
    })?);
    assert!(enc.update_target(Quality {
        height: 1440,
        ..changed
    })?);
    assert!(enc.update_target(Quality { kbps: 0, ..changed }).is_err());
    assert_eq!(enc.quality, changed);
    assert!(enc.reconfigure(Quality {
        height: 1800,
        ..changed
    })?);
    assert_eq!(
        (enc.quality.height, enc.seq, enc.gop_frames),
        (1800, 456, 0)
    );
    Ok(())
}

#[test]
#[ignore = "AV1 D3D12 encode and decode hardware"]
fn hardware_av1_rejects_bad_headers_and_recovers() -> Result<()> {
    let mut enc = Compressor::new(Quality::default())?;
    let raw = sample(1920, 1080);
    let id = Id::default();
    let mut player = Player::default();
    let key = enc.encode(&raw, true)?;
    let delta = enc.encode(&raw, false)?;
    assert!(player.decode(id, &delta)?.is_none());
    let mut damaged = key.clone();
    damaged[12] = 0xff; // sequence header length
    assert!(player.decode(id, &damaged).is_err());
    let mut wrong_size = key.clone();
    wrong_size[5..7].copy_from_slice(&1280u16.to_be_bytes());
    assert!(player.decode(id, &wrong_size).is_err());
    assert!(player.decode(id, &key[..key.len() - 1]).is_err());
    let mut extra = key.clone();
    extra.push(0);
    assert!(player.decode(id, &extra).is_err());
    let mut fake_key = delta.clone();
    fake_key[4] |= 1;
    assert!(player.decode(id, &fake_key).is_err());
    assert!(player.decode(id, &key)?.is_some());
    let mut broken = delta.clone();
    broken[11] |= 0x80; // forbidden OBU header bit
    assert!(player.decode(id, &broken).is_err());
    assert!(player.decode(id, &delta)?.is_none());
    assert!(player.decode(id, &enc.encode(&raw, true)?)?.is_some());
    let _lost = enc.encode(&raw, false)?;
    assert!(player.decode(id, &enc.encode(&raw, false)?)?.is_none());
    assert!(player.decode(id, &enc.encode(&raw, true)?)?.is_some());
    Ok(())
}

#[test]
#[ignore = "AV1 10-bit D3D12 encode and decode hardware"]
fn hardware_av1_color_switch() -> Result<()> {
    let mut player = Player::default();
    let mut seq = 0_u32;
    for color in [
        Color::Sdr8,
        Color::Hdr10,
        Color::Sdr10,
        Color::Hdr10,
        Color::Sdr8,
    ] {
        let mut enc = Compressor::new(Quality {
            color,
            height: 2160,
            kbps: 45000,
            ..Default::default()
        })?;
        let raw = crate::av1::sample_color(3840, 2160, color);
        for i in 0..5 {
            let mut packet = enc.encode(&raw, i == 0)?;
            packet[..4].copy_from_slice(&seq.to_be_bytes());
            seq += 1;
            let surface = player.decode(Id::default(), &packet)?.unwrap();
            assert_eq!(surface.color, color);
            assert_eq!(surface.size, [3840, 2160]);
            let px = surface.pixel(16, 16);
            if color == Color::Hdr10 {
                assert!(px.r() > 245 && px.g() > 245 && px.b() > 245);
            } else {
                assert!(px.r().abs_diff(120) < 20 && px.g() < 20 && px.b() < 20);
            }
        }
    }
    let raw = crate::av1::sample_color(1920, 1080, Color::Hdr10);
    let mut enc = Compressor::new(Quality {
        color: Color::Hdr10,
        ..Default::default()
    })?;
    let mut packet = enc.encode(&raw, true)?;
    packet[4] = Color::Sdr10.flags() | 1;
    assert!(player.decode(Id::default(), &packet).is_err());
    Ok(())
}

#[test]
#[ignore = "AV1 4K high entropy GPU fixture"]
fn hardware_av1_large_keyframe_retry() -> Result<()> {
    for color in [Color::Sdr8, Color::Sdr10, Color::Hdr10] {
        let q = Quality {
            height: 2160,
            kbps: 100000,
            color,
            ..Quality::default()
        };
        let raw = crate::av1::noise(color);
        let mut enc = Compressor::new(q)?;
        let mut player = Player::default();
        for index in 0..3 {
            let frame = enc.encode(&raw, index == 0)?;
            println!(
                "{color:?} #{index} bytes={} QP={}",
                frame.len(),
                enc.rate.qp
            );
            assert!((10..=MAX_FRAME).contains(&frame.len()));
            assert_eq!(frame[4] & 1, u8::from(index == 0));
            assert_eq!(player.decode(1, &frame)?.unwrap().size, [3840, 2160]);
        }
    }
    Ok(())
}

#[test]
fn pipeline_depth_stays_bounded() {
    let mut window = Window {
        limit: 3,
        ..Default::default()
    };
    let period = Duration::from_secs_f64(1. / 60.);
    for _ in 0..180 {
        window.adapt(period / 2, period, (1, 4), false);
    }
    assert_eq!(window.limit, 4);
    window.adapt(period * 3, period, (1, 4), false);
    assert_eq!(window.limit, 2);
    window.adapt(period * 10, period, (1, 4), false);
    assert_eq!(window.limit, 1);
    for _ in 0..60 {
        window.adapt(period / 2, period, (1, 4), false);
    }
    assert_eq!(window.limit, 2);
    for _ in 0..3 {
        window.adapt(period * 3, period, (1, 4), false);
    }
    assert_eq!(window.limit, 1);
}

#[test]
fn pipeline_keeps_4k60_overlap_unless_memory_is_tight() {
    use crate::metrics::QueueMode;
    let bounds =
        Window::encoder_bounds(QueueMode::Auto.bounds(), (3840, 2160), 60, VideoCodec::Av1);
    assert_eq!(bounds, (2, 3));
    for kind in [VideoCodec::H264, VideoCodec::Hevc] {
        assert_eq!(
            Window::encoder_bounds((1, 4), (3840, 2160), 60, kind),
            (3, 3)
        );
    }
    for mode in [
        QueueMode::Latency,
        QueueMode::Balanced,
        QueueMode::Performance,
    ] {
        assert_eq!(
            Window::encoder_bounds(mode.bounds(), (3840, 2160), 60, VideoCodec::Hevc),
            mode.bounds()
        );
    }
    assert_eq!(
        Window::encoder_bounds((1, 4), (3840, 2160), 30, VideoCodec::Av1),
        (1, 4)
    );
    assert_eq!(
        Window::encoder_bounds((1, 4), (1920, 1080), 60, VideoCodec::H264),
        (1, 4)
    );
    let mut window = Window::default();
    let period = Duration::from_millis(16);
    window.adapt(period * 5, period, bounds, false);
    assert_eq!(window.limit, 2);
    window.adapt(period, period, bounds, true);
    for _ in 0..11 {
        window.adapt(period, period, bounds, false);
        assert_eq!(window.limit, 1);
    }
    window.adapt(period, period, bounds, false);
    assert_eq!(window.limit, 2);
}

#[test]
fn queue_preferences_resume_only_after_pressure_clears() {
    let mut window = Window::default();
    let period = Duration::from_millis(16);
    window.adapt(period, period, (3, 4), true);
    assert_eq!(window.limit, 1);
    for _ in 0..11 {
        window.adapt(period, period, (3, 4), false);
        assert_eq!(window.limit, 1);
    }
    window.adapt(period, period, (3, 4), false);
    assert_eq!(window.limit, 3);
    for _ in 0..90 {
        window.adapt(period, period, (1, 2), false);
    }
    assert_eq!(window.limit, 2);
}

#[test]
#[ignore = "AV1 HDR hardware, fill both DX12 rings and cancel outstanding work"]
fn hardware_av1_async_ring() -> Result<()> {
    let color = Color::Hdr10;
    let q = Quality {
        color,
        height: 2160,
        fps: 60,
        kbps: 45000,
        ..Default::default()
    };
    let raw = Rc::new(crate::av1::sample_color(3840, 2160, color));
    let metrics = crate::metrics::Metrics::default();
    let mut enc = Compressor::new(q)?;
    let mut player = Player::default();
    let baseline = crate::av1::timings();
    let start = Instant::now();
    for batch in 0..6 {
        enc.window.limit = 4;
        player.window.limit = 4;
        for i in 0..4 {
            ensure!(enc.submit(raw.clone(), batch == 0 && i == 0, "ring")?);
        }
        ensure!(!enc.submit(raw.clone(), false, "ring")?);
        let mut received = 0;
        while enc.active() {
            ensure!(start.elapsed() < Duration::from_secs(12));
            if let Some((packet, _)) = enc.poll(&metrics)? {
                ensure!(!packet.is_empty());
                ensure!(u32::from_be_bytes(packet[..4].try_into()?) == 4 * batch + received);
                ensure!(player.submit(77, &packet)? == Admission::Submitted);
                received += 1;
            } else {
                enc.arm()?;
                thread::park_timeout(Duration::from_millis(50));
            }
        }
        assert_eq!(received, 4);
        assert_eq!(player.jobs.len(), 4);
        if batch == 5 {
            // Callbacks must not borrow a Rust codec or its native job slots.
            player.av1.as_ref().unwrap().arm()?;
            drop(player);
            ensure!(enc.submit(raw.clone(), false, "cancel")?);
            enc.arm()?;
            drop(enc);
            break;
        }
        while !player.jobs.is_empty() {
            ensure!(start.elapsed() < Duration::from_secs(12));
            if let Some((id, surface)) = player.poll(&metrics)? {
                assert_eq!((id, surface.size, surface.color), (77, [3840, 2160], color));
            } else {
                player.av1.as_ref().unwrap().arm()?;
                thread::park_timeout(Duration::from_millis(50));
            }
        }
    }
    let final_gpu = crate::av1::timings();
    assert_eq!(baseline[7], final_gpu[7]);
    assert_eq!(metrics.snapshot().frames, 20);
    println!(
        "4K HDR ring events {}, fence waits {}, timings {:?}",
        final_gpu[6] - baseline[6],
        final_gpu[7] - baseline[7],
        &final_gpu[..6]
    );
    Ok(())
}

#[test]
fn stream_change_flushes_full_inbox() {
    let mut inbox = Inbox::default();
    assert!(inbox.switch(Some((7, 11))));
    for _ in 0..5 {
        inbox
            .frames
            .push((7, Arc::new(vec![1])), Instant::now())
            .unwrap();
    }
    assert!(!inbox.switch(Some((7, 11))));
    assert_eq!(inbox.frames.len(), 5);
    assert!(inbox.switch(Some((7, 12))));
    assert_eq!(inbox.frames.len(), 0);
    inbox
        .frames
        .push((7, Arc::new(vec![2])), Instant::now())
        .unwrap();
    assert!(inbox.switch(None));
    assert_eq!(inbox.frames.len(), 0);
    assert!(!inbox.switch(None));
}

#[test]
fn hiding_video_discards_frames_and_resumes_at_keyframe() {
    let (tx, _) = player(Default::default(), Default::default());
    tx.set_stream(Some((6, 12)));
    assert_eq!(tx.visible(false), None);
    for _ in 0..15 {
        assert!(tx.try_send((6, Arc::new(vec![1]))).is_ok());
    }
    assert_eq!(tx.0.inbox.lock().unwrap().frames.len(), 0);
    tx.set_stream(Some((7, 13)));
    assert_eq!(tx.visible(true), Some(7));
    assert_eq!(tx.visible(true), None);
}

#[test]
fn renderer_replacement_clears_the_surface_and_requests_a_fresh_key() {
    let metrics = Arc::new(crate::metrics::Metrics::default());
    let (tx, mut latest) = player(Default::default(), metrics.clone());
    let mut wait_for_clear = || {
        let start = Instant::now();
        while !latest.has_changed().unwrap() {
            assert!(start.elapsed() < Duration::from_secs(2));
            thread::sleep(Duration::from_millis(1));
        }
        assert!(latest.borrow_and_update().is_none());
    };
    tx.set_stream(Some((6, 12)));
    wait_for_clear();
    assert_eq!(metrics.video.take_repair(), None);
    metrics.video_epoch.fetch_add(1, Ordering::Release);
    tx.0.worker.unpark();
    wait_for_clear();
    assert_eq!(metrics.video.take_repair(), Some(6));
}
