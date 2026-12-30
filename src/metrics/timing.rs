use super::Metrics;
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicU8, Ordering},
    time::Instant,
};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum QueueMode {
    #[default]
    Auto,
    Latency,
    Balanced,
    Performance,
}

static MODE: AtomicU8 = AtomicU8::new(0);

impl QueueMode {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Latency, Self::Balanced, Self::Performance];
    pub fn configure(self) {
        MODE.store(self as u8, Ordering::Relaxed);
    }
    pub fn bounds(self) -> (usize, usize) {
        match self {
            Self::Auto => (1, 4),
            Self::Latency => (1, 2),
            Self::Balanced => (2, 3),
            Self::Performance => (3, 4),
        }
    }
}

pub fn queue_bounds() -> (usize, usize) {
    QueueMode::ALL[MODE.load(Ordering::Relaxed) as usize].bounds()
}

#[derive(Clone, Copy, Debug)]
#[repr(usize)]
pub enum Stage {
    Source,
    Capture,
    Converted,
    Fresh,
    Complete,
    Published,
    Presented,
    Repeat,
    Replaced,
    CaptureBusy,
    InputDrop,
    NetworkDrop,
    DecodeDrop,
    Oversize,
}
const TIMED: usize = Stage::Presented as usize + 1;
const TOTAL: usize = Stage::Oversize as usize + 1;
const WINDOW: usize = 300;

#[derive(Clone, Default)]
pub(super) struct Timeline {
    tracks: [VecDeque<(Instant, Option<u64>)>; TIMED],
    totals: [u64; TOTAL],
    timestamp: Option<i64>,
    content: Option<(u32, &'static str)>,
}

impl Timeline {
    fn record(&mut self, stage: Stage, at: Instant, source_delta: Option<u64>) {
        let i = stage as usize;
        self.totals[i] += 1;
        if let Some(track) = self.tracks.get_mut(i) {
            let gap = if matches!(stage, Stage::Source) {
                source_delta
            } else {
                track
                    .back()
                    .map(|(prev, _)| at.saturating_duration_since(*prev).as_micros() as u64)
            };
            if track.len() == WINDOW {
                track.pop_front();
            }
            track.push_back((at, gap));
        }
    }
}

#[derive(Default)]
pub struct Row {
    pub fps: usize,
    pub intervals: Option<[u64; 3]>,
    pub late: usize,
}

#[derive(Default)]
pub struct Report {
    rows: [Row; TIMED],
    totals: [u64; TOTAL],
    pub content: Option<(u32, &'static str)>,
}

impl Report {
    pub fn count(&self, stage: Stage) -> u64 {
        self.totals[stage as usize]
    }
    pub fn row(&self, stage: Stage) -> Option<&Row> {
        self.rows.get(stage as usize)
    }
}

impl Metrics {
    pub fn report(&self) -> Report {
        // Copy at UI cadence. Never sort or format on the producer's lock.
        let timeline = self.timing.lock().unwrap().clone();
        let now = Instant::now();
        let rows = timeline.tracks.map(|track| {
            let fps = track
                .iter()
                .filter(|(at, _)| now.saturating_duration_since(*at).as_millis() < 1000)
                .count();
            let mut deltas: Vec<u64> = track.into_iter().filter_map(|(_, delta)| delta).collect();
            deltas.sort_unstable();
            let late = deltas.iter().filter(|&&d| d > 25000).count();
            let intervals = (!deltas.is_empty())
                .then(|| [95, 99, 100].map(|p| deltas[(deltas.len() * p).div_ceil(100) - 1]));
            Row {
                fps,
                intervals,
                late,
            }
        });
        Report {
            rows,
            totals: timeline.totals,
            content: timeline.content,
        }
    }

    pub fn capture(&self, now: Instant, timestamp: i64) {
        #[cfg(test)]
        self.trace.capture(now, timestamp);
        let mut t = self.timing.lock().unwrap();
        // WGC gives 100 ns units. Omit a discontinuity after a source reset.
        let delta = t
            .timestamp
            .replace(timestamp)
            .and_then(|prev| timestamp.checked_sub(prev))
            .filter(|&gap| gap > 0)
            .map(|gap| gap as u64 / 10);
        t.record(Stage::Source, now, delta);
        t.record(Stage::Capture, now, None);
    }

    pub fn stage(&self, stage: Stage) {
        #[cfg(test)]
        match stage {
            Stage::Converted => self.trace.mark("converted"),
            Stage::Fresh => self.trace.mark("fresh"),
            Stage::Repeat => self.trace.mark("repeat"),
            Stage::Complete => self.trace.mark("complete"),
            Stage::Published => self.trace.mark("published"),
            _ => {}
        }
        let mut t = self.timing.lock().unwrap();
        t.record(stage, Instant::now(), None);
    }

    pub fn content(&self, qindex: u32, kind: &'static str) {
        self.timing.lock().unwrap().content = Some((qindex, kind));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_clock_is_separate_and_retention_bounded() {
        let m = Metrics::default();
        let at = Instant::now();
        for i in 0..=400 {
            m.capture(at, i * 160_000);
        }
        m.capture(at, 400 * 160_000 + 350_000);
        m.capture(at, 0);
        m.stage(Stage::NetworkDrop);
        m.content(14, "test");
        let s = m.report();
        assert_eq!(s.count(Stage::Source), 403);
        let row = s.row(Stage::Source).unwrap();
        assert_eq!(row.intervals, Some([16000, 16000, 35000]));
        assert_eq!(row.late, 1);
        assert_eq!(s.row(Stage::Capture).unwrap().intervals, Some([0; 3]));
        assert_eq!(m.timing.lock().unwrap().tracks[0].len(), WINDOW);
        assert_eq!(s.count(Stage::NetworkDrop), 1);
        m.new_stream();
        m.capture(at, 5_000_000);
        let s = m.report();
        assert!(s.row(Stage::Source).unwrap().intervals.is_none());
        assert_eq!(s.count(Stage::NetworkDrop), 0);
        assert_eq!(s.content, None);
    }
    #[test]
    fn video_modes_cover_supported_queue_limits() {
        assert_eq!(
            QueueMode::ALL.map(QueueMode::bounds),
            [(1, 4), (1, 2), (2, 3), (3, 4)]
        );
    }
}
