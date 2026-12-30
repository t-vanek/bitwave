//! Explicit opt-in local trace. Only numerical aggregates enter the CSV.
//! The samples follow one media session even when the settings panel closes.
use super::{Counters, Duration, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
const SECONDS: usize = 1800;
#[derive(Default)]
pub(crate) struct Trial {
    running: AtomicBool,
    data: Mutex<Option<Recording>>,
}
#[derive(Default, Clone)]
struct Bucket {
    frames: u32,
    bytes: u64,
    gap_us: u64,
    stalls: u32,
    size: (u32, u32),
    target: u32,
    gpu_us: u64,
    rtt: Option<u64>,
    pace: u32,
    economy: u32,
    upload: u32,
}
struct Recording {
    start: Instant,
    last: Option<Instant>,
    stopped: Option<Duration>,
    buckets: Vec<Bucket>,
}
impl Recording {
    fn new(now: Instant) -> Self {
        Self {
            start: now,
            last: None,
            stopped: None,
            buckets: Vec::new(),
        }
    }
    fn elapsed(&self, now: Instant) -> Duration {
        self.stopped.unwrap_or_else(|| {
            now.saturating_duration_since(self.start)
                .min(Duration::from_secs(SECONDS as u64))
        })
    }
    fn record(&mut self, now: Instant, c: Counters, len: usize) {
        let t = self.elapsed(now).as_secs() as usize;
        if t >= SECONDS || self.stopped.is_some() {
            return;
        }
        let gap = self
            .last
            .replace(now)
            .map_or(0, |t| now.saturating_duration_since(t).as_micros() as u64);
        self.buckets.resize_with(t + 1, Bucket::default);
        let b = &mut self.buckets[t];
        b.frames += 1;
        b.bytes += len as u64;
        b.gap_us = b.gap_us.max(gap);
        b.stalls += u32::from(gap >= 250_000);
        b.size = c.size;
        b.target = c.target;
        b.gpu_us = b.gpu_us.max(c.latency_us);
        b.rtt = c.link.rtt_ms;
        b.pace = b.pace.max(c.link.paced_ticks);
        b.economy = c.link.economy_viewers;
        b.upload = b.upload.max(c.link.total_video_kbps);
    }
    fn csv(&self, now: Instant) -> String {
        use std::fmt::Write;
        let mut out = String::from(
            "second,duration_ms,frames,bytes,max_gap_us,gaps_ge_250ms,width,height,target_kbps,max_pipeline_us,rtt_ms,peak_paced_ticks,economy_viewers,peak_video_upload_kbps,terminal_silence_ms\n",
        );
        let length = self.elapsed(now);
        let n = (length.as_nanos().div_ceil(1_000_000_000) as usize).max(self.buckets.len());
        let silence = length.saturating_sub(
            self.last
                .map_or(Duration::ZERO, |t| t.saturating_duration_since(self.start)),
        );
        for i in 0..n {
            let empty = Bucket::default();
            let b = self.buckets.get(i).unwrap_or(&empty);
            let ms = length
                .as_millis()
                .saturating_sub(i as u128 * 1000)
                .min(1000);
            let tail = if i + 1 == n { silence.as_millis() } else { 0 };
            writeln!(
                out,
                "{i},{ms},{},{},{},{},{},{},{},{},{},{},{},{},{tail}",
                b.frames,
                b.bytes,
                b.gap_us,
                b.stalls,
                b.size.0,
                b.size.1,
                b.target,
                b.gpu_us,
                b.rtt.map_or_else(String::new, |v| v.to_string()),
                b.pace,
                b.economy,
                b.upload
            )
            .unwrap();
        }
        out
    }
}
impl Trial {
    pub fn start(&self) {
        let mut state = self.data.lock().unwrap();
        *state = Some(Recording::new(Instant::now()));
        self.running.store(true, Ordering::Release);
    }
    pub fn stop(&self) {
        let mut guard = self.data.lock().unwrap();
        if let Some(r) = guard.as_mut() {
            r.stopped = Some(r.elapsed(Instant::now()));
        }
        self.running.store(false, Ordering::Release);
    }
    pub fn clear(&self) {
        let mut guard = self.data.lock().unwrap();
        self.running.store(false, Ordering::Release);
        *guard = None;
    }
    pub(super) fn frame(&self, c: Counters, len: usize) {
        if !self.running.load(Ordering::Acquire) {
            return;
        }
        let now = Instant::now();
        if let Some(r) = self.data.lock().unwrap().as_mut() {
            r.record(now, c, len);
            if r.elapsed(now).as_secs() >= SECONDS as u64 {
                self.running.store(false, Ordering::Release);
            }
        }
    }
    pub fn status(&self) -> Option<(u64, bool)> {
        let guard = self.data.lock().unwrap();
        let data = guard.as_ref()?;
        let sec = data.elapsed(Instant::now()).as_secs();
        Some((sec, data.stopped.is_none() && sec < SECONDS as u64))
    }
    pub fn csv(&self) -> Option<String> {
        self.data
            .lock()
            .unwrap()
            .as_ref()
            .map(|r| r.csv(Instant::now()))
    }
}

#[test]
fn stops_at_thirty_minutes_and_reports_empty_intervals() {
    let t = Instant::now();
    let mut r = Recording::new(t);
    let s = Counters {
        scale: "soukromý název",
        ..Default::default()
    };
    for ms in [50, 100, 350, 2400, 1_800_000] {
        r.record(t + Duration::from_millis(ms), s, 100);
    }
    let csv = r.csv(t + Duration::from_secs(1900));
    assert_eq!(csv.lines().count(), 1801);
    assert!(!csv.contains("soukromý"));
    assert!(
        csv.lines()
            .nth(1)
            .unwrap()
            .starts_with("0,1000,3,300,250000,1,")
    );
    assert!(csv.lines().nth(2).unwrap().starts_with("1,1000,0,0,"));
    assert!(csv.lines().last().unwrap().ends_with(",1797600"));
    assert_eq!(r.buckets.len(), 3);
}
