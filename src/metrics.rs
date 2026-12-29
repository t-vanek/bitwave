mod profiles;
mod timing;
pub use profiles::{Priority, Profile, priority, profile};
pub use timing::{QueueMode, Report, Stage, queue_bounds};

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Default, Clone, Copy)]
pub struct LinkSample {
    pub rtt_ms: Option<u64>,
    pub loss: Option<f32>,
    pub busy: bool,
    pub volunteer: bool,
    pub relay_fanout: u32,
    pub downstream: bool,
}
#[derive(Default, Clone, Copy)]
pub struct Counters {
    pub frames: u64,
    pub in_flight: usize,
    pub limit: usize,
    pub latency_us: u64,
    pub receive_wait_us: u64,
    pub jitter_us: u64,
    pub receive_limit: usize,
    pub received_to_ui_us: u64,
    pub audio_target_ms: u32,
    pub bytes: u64,
    pub skipped: u64,
    pub video_error: bool,
    pub size: (u32, u32),
    pub target: u32,
    pub scale: &'static str,
    pub link: LinkSample,
    pub network_tick: u64,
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
    #[cfg(test)]
    pub simulate_slow_direct: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    pub trace: crate::live_tests::FrameTrace,
    pub hdr_requested: std::sync::atomic::AtomicBool,
    pub video_epoch: std::sync::atomic::AtomicU64,
    pub mapping: Mutex<String>,
    pub topology: Mutex<Vec<Edge>>,
    timing: Mutex<timing::Timeline>,
    state: Mutex<Counters>,
    pub video: crate::video::negotiation::Shared,
}

impl Metrics {
    pub fn snapshot(&self) -> Counters {
        *self.state.lock().unwrap()
    }
    pub fn receive_wait(&self, wait: Duration, jitter: Duration, limit: usize) {
        let mut s = self.state.lock().unwrap();
        s.receive_wait_us = wait.as_micros() as u64;
        s.jitter_us = jitter.as_micros() as u64;
        s.receive_limit = limit;
    }
    pub fn handed_to_ui(&self, age: Duration, audio_target_ms: u32) {
        self.stage(Stage::Presented);
        let mut s = self.state.lock().unwrap();
        s.received_to_ui_us = age.as_micros() as u64;
        s.audio_target_ms = audio_target_ms;
    }
    pub fn new_stream(&self) {
        self.hdr_requested
            .store(false, std::sync::atomic::Ordering::Release);
        *self.timing.lock().unwrap() = Default::default();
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
    pub fn skip(&self) {
        self.state.lock().unwrap().skipped += 1;
    }
    pub fn link(&self, sample: LinkSample) {
        let mut s = self.state.lock().unwrap();
        s.network_tick += 1;
        s.link = sample;
    }
}

// One shared encoder for all viewers. Allow enough time for a new GOP to
// settle before another rate change. The manual setting is always the ceiling.
pub struct Rate {
    limit: u32,
    current: u32,
    last: u64,
    healthy: u32,
    bad: u32,
    last_change: Instant,
    baseline: Option<u64>,
}
impl Rate {
    pub fn new(limit: u32) -> Self {
        Self {
            limit,
            current: limit,
            last: 0,
            healthy: 0,
            bad: 0,
            last_change: Instant::now(),
            baseline: None,
        }
    }
    pub fn update(&mut self, limit: u32, s: Counters, now: Instant) -> u32 {
        if self.limit != limit {
            *self = Self::new(limit);
        }
        let cap = if s.link.volunteer {
            limit.min((24_000 / s.link.relay_fanout.max(1)).max(500))
        } else {
            limit
        };
        self.current = self.current.min(cap);
        if self.last != s.network_tick {
            self.last = s.network_tick;
            let rtt = s.link.rtt_ms.unwrap_or_default();
            if rtt > 0 {
                self.baseline = Some(self.baseline.map_or(rtt, |v| v.min(rtt)));
            }
            let congested = s.link.busy
                || s.link.downstream
                || s.link.loss.is_some_and(|v| v >= 2.)
                || self.baseline.is_some_and(|v| rtt > v * 2 + 45);
            if congested {
                self.bad += 1;
                self.healthy = 0;
            } else {
                self.bad = 0;
                if s.link.loss.is_some_and(|v| v < 0.5) {
                    self.healthy += 1;
                } else {
                    self.healthy = 0;
                }
            }
            if now.saturating_duration_since(self.last_change) >= Duration::from_secs(3) {
                let old = self.current;
                if self.bad >= 2 || s.link.busy {
                    self.current = (old * 7 / 10).max(500);
                } else if self.healthy >= 6 {
                    self.current = (old + (old / 6).max(500)).min(cap);
                }
                if self.current != old {
                    self.last_change = now;
                    self.healthy = 0;
                    self.bad = 0;
                }
            }
        }
        self.current
    }
}
#[test]
fn rate_responds_to_congestion_then_recovers() {
    let mut r = Rate::new(50000);
    let start = Instant::now();
    let mut s = Counters::default();
    s.link.loss = Some(4.);
    for n in 1..=4 {
        s.network_tick = n;
        r.update(50000, s, start + Duration::from_secs(n));
    }
    assert_eq!(r.current, 35000);
    s.link.loss = Some(0.);
    for n in 5..=26 {
        s.network_tick = n;
        r.update(50000, s, start + Duration::from_secs(n));
    }
    assert_eq!(r.current, 50000);
    s.link.volunteer = true;
    assert_eq!(r.update(50000, s, start), 24000);
    assert_eq!(r.update(500, s, start), 500);
}

#[test]
fn relay_budget_and_remote_congestion() {
    let mut r = Rate::new(50000);
    let mut s = Counters::default();
    s.link.volunteer = true;
    s.link.relay_fanout = 3;
    let start = Instant::now();
    assert_eq!(r.update(50000, s, start), 8000);
    s.link.downstream = true;
    for n in 1..=4 {
        s.network_tick = n;
        r.update(50000, s, start + Duration::from_secs(n));
    }
    assert_eq!(r.current, 5600);
    s.link.downstream = false;
    s.link.loss = Some(0.);
    for n in 5..=28 {
        s.network_tick = n;
        r.update(50000, s, start + Duration::from_secs(n));
    }
    assert_eq!(r.current, 8000);
}
