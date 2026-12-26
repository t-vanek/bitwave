#[cfg(test)]
pub use crate::av1::sample;
use crate::av1::{Pixels, Surface};
pub mod negotiation;
use anyhow::{Result, ensure};
use eframe::egui;
use std::{
    sync::{Arc, Mutex},
    thread,
};
use tokio::sync::watch;

use crate::{net::MAX_FRAME, room::Id};
pub const MIN_HEIGHT: u32 = 1080;
pub const RATES: [u32; 5] = [15, 24, 30, 45, 60];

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
            .ok_or_else(|| anyhow::anyhow!("Nepodporovaný barevný formát AV1."))
    }
}
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Quality {
    pub color: Color,
    pub height: u32,
    pub fps: u32,
    pub kbps: u32,
    pub adaptive: bool,
}

impl Default for Quality {
    fn default() -> Self {
        Self {
            color: Color::Sdr8,
            height: 1080,
            fps: 60,
            kbps: 8_000,
            adaptive: true,
        }
    }
}

impl Quality {
    pub fn validate(self) -> Result<()> {
        ensure!(
            (MIN_HEIGHT..=8192).contains(&self.height)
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

pub type Packet = (Id, Arc<Vec<u8>>);
pub type Preview = (Id, Arc<Surface>);

pub fn fit(w: u32, h: u32, limit: u32) -> (u32, u32) {
    if h == 0 {
        return (0, 0);
    }
    let height = h.min(limit) & !1;
    let width = ((w as f64 * height as f64 / (2. * h as f64)).round() as u32 * 2).min(w & !1);
    (width, height)
}

use crate::av1::Codec;
// The rate is a target, not a byte cap. Change QP only at keyframes
// so reference pictures never span incompatible encoder settings.
#[derive(Default)]
struct Quantizer {
    qp: u32,
    bytes: u64,
    frames: u32,
    floor: u32,
}
impl Quantizer {
    fn new(q: Quality, w: u32, h: u32) -> Self {
        let load = w as f64 * h as f64 * q.fps as f64 / (q.kbps as f64 * 1000.);
        let qp = (25. + 5. * (load / 15.552).log2()).round().clamp(10., 48.) as u32;
        Self {
            qp,
            floor: qp.saturating_sub(6).max(8),
            ..Default::default()
        }
    }
    fn adjust(&mut self, q: Quality) -> bool {
        if self.frames < q.fps / 2 {
            return false;
        }
        let ratio =
            self.bytes as f64 * 8. * q.fps as f64 / (self.frames as f64 * q.kbps as f64 * 1000.);
        self.frames = 0;
        self.bytes = 0;
        let delta = if ratio > 1.10 {
            (ratio.log2() * 5.).ceil().min(10.)
        } else if ratio < 0.72 {
            -3.
        } else {
            0.
        };
        let next = (self.qp as f64 + delta).clamp(self.floor as f64, 51.) as u32;
        let changed = next != self.qp;
        self.qp = next;
        changed
    }
}
use std::{
    collections::VecDeque,
    rc::Rc,
    time::{Duration, Instant},
};

struct Window {
    limit: usize,
    fast: u32,
}
impl Default for Window {
    fn default() -> Self {
        Self { limit: 3, fast: 0 }
    }
}
impl Window {
    fn observe(&mut self, elapsed: Duration, budget: Duration) {
        if elapsed > budget * 2 {
            self.limit = 2;
            self.fast = 0;
        } else if elapsed <= budget {
            self.fast += 1;
            if self.fast >= 60 {
                self.limit = (self.limit + 1).min(4);
                self.fast = 0;
            }
        } else {
            self.fast = 0;
        }
    }
}

struct Pending {
    raw: Rc<Pixels>,
    start: Instant,
    scale: &'static str,
    growth: u32,
}
pub struct Compressor {
    pub quality: Quality,
    hw: Option<Codec>,
    rate: Quantizer,
    size: (u32, u32),
    seq: u32,
    gop_frames: u32,
    jobs: VecDeque<Pending>,
    window: Window,
}
impl Compressor {
    pub fn new(quality: Quality) -> Result<Self> {
        quality.validate()?;
        Ok(Self {
            quality,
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
                "GPU nedokončilo kódování AV1."
            );
            self.hw.as_ref().unwrap().arm()?;
        }
        Ok(())
    }
    pub fn reset(&mut self) {
        self.jobs.clear();
        self.hw = None;
        self.gop_frames = 0;
    }
    pub fn submit(&mut self, raw: Rc<Pixels>, key: bool, scale: &'static str) -> Result<bool> {
        if self.full() {
            return Ok(false);
        }
        let (w, h) = (raw.width, raw.height);
        ensure!(raw.color == self.quality.color && w <= BOUNDS.0 && h <= BOUNDS.1);
        let resize = self.size != (w, h);
        // The native AV1 encoder counts inputs, including outstanding jobs.
        // Quantizer statistics count completed packets and can span short GOPs.
        let boundary = key || resize || self.hw.is_none() || self.gop_frames >= self.quality.fps;
        // Never reset the reference chain underneath an outstanding packet.
        if self.active() && boundary {
            return Ok(false);
        }
        if resize {
            self.size = (w, h);
            self.rate = Quantizer::new(self.quality, w, h);
            self.hw = None;
        }
        if boundary
            && self.rate.adjust(self.quality)
            && !self
                .hw
                .as_mut()
                .is_some_and(|hw| hw.reconfigure(self.rate.qp))
        {
            self.hw = None;
        }
        self.issue(
            Pending {
                raw,
                start: Instant::now(),
                scale,
                growth: 0,
            },
            boundary,
        )
    }
    fn issue(&mut self, job: Pending, key: bool) -> Result<bool> {
        let (w, h) = self.size;
        if self.hw.is_none() {
            self.hw = Codec::encoder(self.quality, w, h, self.rate.qp);
        }
        let hw=self.hw.as_mut().ok_or_else(||anyhow::anyhow!("GPU nepodporuje AV1 přes DirectX 12 při {w} × {h} v režimu {}. Zkus SDR 8 bitů nebo nižší rozlišení.",self.quality.color.label()))?;
        if !hw.push(&job.raw, key, job.growth)? {
            return Ok(false);
        }
        self.gop_frames = if key { 1 } else { self.gop_frames + 1 };
        self.jobs.push_back(job);
        Ok(true)
    }
    pub fn poll(
        &mut self,
        metrics: &crate::metrics::Metrics,
    ) -> Result<Option<(Vec<u8>, &'static str)>> {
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
        let mut job = self.jobs.pop_front().unwrap();
        if data.is_empty() {
            // All later reconstructions depend on this oversized frame.
            for _ in &self.jobs {
                metrics.skip();
            }
            self.reset();
            if self.rate.qp < 51 {
                self.rate.qp = (self.rate.qp + 10).min(51);
                self.rate.frames = 0;
                self.rate.bytes = 0;
                job.growth += 1;
                ensure!(self.issue(job, true)?);
                return Ok(None);
            }
        } else {
            self.seq = self.seq.wrapping_add(1);
            self.rate.bytes += data.len() as u64;
            self.rate.frames += 1;
        }
        let elapsed = job.start.elapsed();
        self.window.observe(elapsed, self.quality.period());
        metrics.pipeline(self.jobs.len(), self.window.limit, elapsed);
        Ok(Some((data, job.scale)))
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
    id: Id,
    size: [u32; 2],
    color: Color,
    bytes: usize,
    start: Instant,
}
#[derive(Default)]
struct Player {
    av1: Option<Codec>,
    next: Option<(Id, u32)>,
    jobs: VecDeque<Output>,
    window: Window,
}
#[derive(PartialEq)]
enum Admission {
    Busy,
    Lost,
    Submitted,
}
impl Player {
    fn submit(&mut self, id: Id, packet: &[u8]) -> Result<Admission> {
        ensure!(
            packet.len() > 9 && packet.len() <= MAX_FRAME,
            "Neplatná velikost snímku AV1."
        );
        let color = Color::parse(packet[4])?;
        let seq = u32::from_be_bytes(packet[..4].try_into()?);
        let key = packet[4] & 1 != 0;
        let w = u16::from_be_bytes(packet[5..7].try_into()?) as u32;
        let h = u16::from_be_bytes(packet[7..9].try_into()?) as u32;
        ensure!(
            (16..=8192).contains(&w)
                && (16..=8192).contains(&h)
                && w * h <= 8192 * 4320
                && w.is_multiple_of(2)
                && h.is_multiple_of(2)
        );
        if self.jobs.len() >= self.window.limit {
            return Ok(Admission::Busy);
        }
        if self.next != Some((id, seq)) || self.av1.is_none() {
            if !key {
                return Ok(Admission::Lost);
            }
            self.jobs.clear();
            self.av1 = Codec::decoder();
        }
        let decoder = self
            .av1
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("AV1 není k dispozici"))?;
        let start = Instant::now();
        if !decoder.input(&packet[9..], key, [w, h], color)? {
            return Ok(Admission::Busy);
        }
        self.jobs.push_back(Output {
            id,
            size: [w, h],
            color,
            bytes: packet.len(),
            start,
        });
        self.next = Some((id, seq.wrapping_add(1)));
        Ok(Admission::Submitted)
    }
    fn poll(&mut self, metrics: &crate::metrics::Metrics) -> Result<Option<(Id, Surface)>> {
        let Some(job) = self.jobs.front() else {
            return Ok(None);
        };
        let Some(image) = self.av1.as_mut().unwrap().output(job.size, job.color)? else {
            return Ok(None);
        };
        let job = self.jobs.pop_front().unwrap();
        let codec = match image.color {
            Color::Sdr8 => "AV1 · SDR 8 bitů · DX12",
            Color::Sdr10 => "AV1 · SDR 10 bitů · DX12",
            Color::Hdr10 => "AV1 · HDR PQ 10 bitů · DX12",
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
    frames: VecDeque<Packet>,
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
        let mut inbox = self.0.inbox.lock().unwrap();
        if inbox.paused {
            return Ok(());
        }
        if inbox.frames.len() >= 5 || inbox.stream.map(|s| s.0) != Some(packet.0) {
            return Err(packet);
        }
        inbox.frames.push_back(packet);
        drop(inbox);
        self.0.worker.unpark();
        Ok(())
    }
}

// Packets and GPU callbacks wake the same event loop. Keep ordered AV1
// references, but publish only the newest completed surface to egui.
pub fn player(
    redraw: Arc<std::sync::OnceLock<egui::Context>>,
    metrics: Arc<crate::metrics::Metrics>,
) -> (VideoTx, watch::Receiver<Option<Preview>>) {
    let inbox = Arc::new(Mutex::new(Inbox::default()));
    let rx = inbox.clone();
    let (out, latest) = watch::channel(None);
    let worker = thread::spawn(move || {
        let mut epoch = 0;
        let mut player = Player::default();
        let mut waiting = None;
        let failed = |id| {
            metrics.video.request_repair(id);
            metrics.skip();
            metrics.video_error();
        };
        loop {
            let current = {
                let q = rx.lock().unwrap();
                if q.closed {
                    break;
                }
                q.epoch
            };
            if epoch != current {
                // Drop the decoder and all outstanding surfaces. The bridge
                // retires resources still in use via their completion events.
                epoch = current;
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
                        player = Player::default();
                        break;
                    }
                }
            }
            if rx.lock().unwrap().epoch != epoch {
                continue;
            }
            if let Some((id, image)) = last {
                if out.send(Some((id, Arc::new(image)))).is_err() {
                    break;
                }
                #[cfg(test)]
                metrics.trace.mark("published");
                if let Some(ctx) = redraw.get() {
                    ctx.request_repaint();
                }
            }
            if waiting.is_none() && player.jobs.len() < player.window.limit {
                let mut q = rx.lock().unwrap();
                if q.closed || q.epoch != epoch {
                    continue;
                }
                waiting = q.frames.pop_front();
                if waiting.is_none() && player.jobs.is_empty() {
                    // A packet, stream change or final sender drop wakes us.
                    drop(q);
                    thread::park();
                    continue;
                }
            }
            if let Some((id, packet)) = waiting.take() {
                match player.submit(id, &packet) {
                    Ok(Admission::Submitted) => continue,
                    Ok(Admission::Busy) => waiting = Some((id, packet)),
                    Ok(Admission::Lost) => {
                        metrics.video.request_repair(id);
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
                if player.av1.as_ref().unwrap().arm().is_err()
                    || job.start.elapsed() > Duration::from_secs(4)
                {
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
#[ignore = "AV1 D3D12 encode and decode hardware"]
fn hardware_av1_with_padding() -> Result<()> {
    assert!(crate::av1::available());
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
    let mut submitted = 0;
    let mut received = 0;
    let start = Instant::now();
    while received < 130 {
        ensure!(start.elapsed() < Duration::from_secs(12));
        while submitted < 130 && enc.submit(raw.clone(), submitted == 5, "cadence")? {
            assert_eq!(enc.submitted_key(), matches!(submitted, 0 | 5 | 65 | 125));
            submitted += 1;
        }
        if let Some((packet, _)) = enc.poll(&metrics)? {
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
    Ok(())
}

#[test]
fn bitrate_changes_quantizer() {
    let mut q = Quality::default();
    let mut rate = Quantizer::new(q, 1920, 1080);
    let start = rate.qp;
    q.kbps = 4000;
    assert!(Quantizer::new(q, 1920, 1080).qp > start);
    rate.frames = 60;
    rate.bytes = 1000000;
    assert!(rate.adjust(q) && rate.qp > start);
    rate.frames = 60;
    rate.bytes = 500000;
    assert!(!rate.adjust(q));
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
    let mut window = Window::default();
    let period = Duration::from_secs_f64(1. / 60.);
    assert_eq!(window.limit, 3);
    for _ in 0..180 {
        window.observe(period / 2, period);
    }
    assert_eq!(window.limit, 4);
    window.observe(period * 3, period);
    assert_eq!(window.limit, 2);
    window.observe(period * 10, period);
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
        inbox.frames.push_back((7, Arc::new(vec![1])));
    }
    assert!(!inbox.switch(Some((7, 11))));
    assert_eq!(inbox.frames.len(), 5);
    assert!(inbox.switch(Some((7, 12))));
    assert!(inbox.frames.is_empty());
    inbox.frames.push_back((7, Arc::new(vec![2])));
    assert!(inbox.switch(None));
    assert!(inbox.frames.is_empty());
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
    assert!(tx.0.inbox.lock().unwrap().frames.is_empty());
    tx.set_stream(Some((7, 13)));
    assert_eq!(tx.visible(true), Some(7));
    assert_eq!(tx.visible(true), None);
}
