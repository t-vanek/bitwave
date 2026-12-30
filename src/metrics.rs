mod bitrate;
pub(crate) mod clock;
pub use bitrate::{Rate, RateMode, RateStatus, guide};
mod profiles;
mod timing;
mod trial;
pub(crate) use profiles::PREPARE_ENCODER;
pub use profiles::{Priority, Profile, priority, profile};
pub use timing::{QueueMode, Report, Stage, queue_bounds};

use std::{sync::Mutex, time::Duration};

#[derive(Default, Clone, Copy)]
pub struct LinkSample {
    pub unsupported_video: u32,
    pub unconfirmed_video: u32,
    pub legacy_timing: u32,
    pub voice_yields: u64,
    pub rtt_ms: Option<u64>,
    pub loss: Option<f32>,
    pub busy: bool,
    pub volunteer: bool,
    pub relay_fanout: u32,
    pub relay_generation: u64,
    pub relay_written: u64,
    pub relay_offered: u64,
    pub receivers: u32,
    pub viewers: u32,
    pub received_kbps: Option<u32>,
    pub received_fps: Option<u32>,
    pub min_received_kbps: Option<u32>,
    pub min_received_fps: Option<u32>,
    pub paced_ticks: u32,
    pub slow_write_kbps: Option<u32>,
    pub economy_viewers: u32,
    pub total_video_kbps: u32,
    pub economy_drops: u64,
    pub downstream: bool,
    pub network_drops: u64,
    pub video_loss: Option<f32>,
    pub expected_frames: u64,
    pub skipped_frames: u64,
    pub coverage_viewers: u32,
    pub affected_viewers: u32,
    pub viewer_generation: u64,
    pub isolated_paths: u32,
    pub active_paths: u32,
    pub strained_paths: u32,
    pub measured_paths: u32,
    pub offered_bytes: u64,
    pub served_bytes: u64,
    pub delay_rising: bool,
    pub queue_delay: bool,
}
impl LinkSample {
    pub fn complete_video_feedback(self) -> bool {
        self.viewers > 0
            && self.receivers == self.viewers
            && self.coverage_viewers == self.viewers
            && self.video_loss.is_some_and(|loss| loss < 1.)
            && self.min_received_fps.is_some_and(|fps| fps >= 8)
            && self.min_received_kbps.is_some_and(|kbps| kbps >= 200)
    }
    pub fn backlogged(self) -> bool {
        self.busy || self.network_drops > 0 || self.paced_ticks >= 6
    }
}
#[derive(Default, Clone, Copy)]
pub struct Counters {
    pub emergency: Option<u32>,
    pub frames: u64,
    pub in_flight: usize,
    pub limit: usize,
    pub latency_us: u64,
    pub receive_wait_us: u64,
    pub jitter_us: u64,
    pub receive_limit: usize,
    pub received_to_ui_us: u64,
    pub capture_to_ui: Option<(u64, u64)>,
    pub audio_target_ms: u32,
    pub bytes: u64,
    pub skipped: u64,
    pub video_error: bool,
    pub size: (u32, u32),
    pub target: u32,
    pub scale: &'static str,
    pub link: LinkSample,
    pub network_tick: u64,
    pub rate: RateStatus,
    pub network_drops: u64,
    pub gpu_skips: u64,
    pub gpu_limited: bool,
    pub gpu_recovering: bool,
    pub format_note: &'static str,
}

#[derive(Clone)]
pub struct Edge {
    pub id: u32,
    pub ms: u64,
    pub loss: f32,
    pub upload: u32,
    pub remote: Option<u32>,
    pub tcp: Option<usize>,
}
#[derive(Default)]
pub struct Metrics {
    pub encoder_backend: std::sync::atomic::AtomicU32,
    pub(crate) clock: Mutex<clock::Clock>,
    pub(crate) trial: trial::Trial,
    #[cfg(test)]
    pub simulate_slow_direct: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    pub trace: crate::live_tests::FrameTrace,
    #[cfg(test)]
    pub probe_request: Mutex<Option<(u64, usize)>>,
    #[cfg(test)]
    pub network_probes: Mutex<crate::av1::benchmark::NetworkProbes>,
    pub hdr_requested: std::sync::atomic::AtomicBool,
    pub video_epoch: std::sync::atomic::AtomicU64,
    pub mapping: Mutex<String>,
    pub topology: Mutex<Vec<Edge>>,
    timing: Mutex<timing::Timeline>,
    state: Mutex<Counters>,
    history: Mutex<std::collections::VecDeque<(u64, RateStatus)>>,
    pub video: crate::video::negotiation::Shared,
}

impl Metrics {
    pub fn snapshot(&self) -> Counters {
        let mut sample = *self.state.lock().unwrap();
        sample.emergency = self.video.emergency();
        sample
    }
    pub fn receive_wait(&self, wait: Duration, jitter: Duration, limit: usize) {
        let mut s = self.state.lock().unwrap();
        s.receive_wait_us = wait.as_micros() as u64;
        s.jitter_us = jitter.as_micros() as u64;
        s.receive_limit = limit;
    }
    pub fn handed_to_ui(&self, age: Duration, audio_target_ms: u32, captured: Option<u64>) {
        let delay = captured.and_then(|t| self.clock.lock().unwrap().latency(t, clock::micros()));
        self.stage(Stage::Presented);
        let mut s = self.state.lock().unwrap();
        s.received_to_ui_us = age.as_micros() as u64;
        s.capture_to_ui = delay;
        s.audio_target_ms = audio_target_ms;
    }
    pub fn new_stream(&self) {
        *self.clock.lock().unwrap() = Default::default();
        self.trial.stop();
        self.hdr_requested
            .store(false, std::sync::atomic::Ordering::Release);
        *self.timing.lock().unwrap() = Default::default();
        self.history.lock().unwrap().clear();
        let mut s = self.state.lock().unwrap();
        *s = Counters {
            link: s.link,
            network_tick: s.network_tick,
            ..Default::default()
        };
    }
    pub fn frame(&self, size: (u32, u32), bytes: usize, target: u32, scale: &'static str) {
        self.stage(Stage::Complete);
        let mut s = self.state.lock().unwrap();
        s.video_error = false;
        s.frames += 1;
        s.bytes += bytes as u64;
        s.size = size;
        s.target = target;
        s.scale = scale;
        let current = *s;
        drop(s);
        self.trial.frame(current, bytes);
    }
    pub fn pipeline(&self, in_flight: usize, limit: usize, elapsed: Duration) {
        let mut s = self.state.lock().unwrap();
        s.in_flight = in_flight;
        s.limit = limit;
        s.latency_us = elapsed.as_micros() as u64;
    }
    pub fn video_error(&self) {
        self.state.lock().unwrap().video_error = true;
    }
    pub fn gpu_skip(&self) {
        let mut s = self.state.lock().unwrap();
        s.skipped += 1;
        s.gpu_skips += 1;
    }
    pub fn network_drop(&self) {
        self.stage(Stage::NetworkDrop);
        let mut s = self.state.lock().unwrap();
        s.skipped += 1;
        s.network_drops += 1;
    }
    pub fn rate_status(&self, status: RateStatus) {
        self.state.lock().unwrap().rate = status;
        let tick = status.tick;
        let mut history = self.history.lock().unwrap();
        if history.back().is_some_and(|(t, _)| *t == tick) {
            history.pop_back();
        }
        if history.len() >= 60 {
            history.pop_front();
        }
        history.push_back((tick, status));
    }
    pub fn rate_history(&self) -> Vec<RateStatus> {
        self.history
            .lock()
            .unwrap()
            .iter()
            .map(|(_, r)| *r)
            .collect()
    }
    pub fn format_status(&self, limited: bool, recovering: bool, note: &'static str) {
        let mut s = self.state.lock().unwrap();
        s.gpu_limited = limited;
        s.gpu_recovering = recovering;
        s.format_note = note;
    }
    pub fn skip(&self) {
        self.state.lock().unwrap().skipped += 1;
    }
    pub fn link(&self, sample: LinkSample) {
        let mut s = self.state.lock().unwrap();
        s.network_tick += 1;
        s.link = sample;
    }
}
