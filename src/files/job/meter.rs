//! Throughput of newly verified bytes. Samples belong to the worker, so
//! drawing the transfer twice or hiding the window cannot skew the estimate.
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(4);
const STEP: Duration = Duration::from_millis(200);
const STALL: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct Meter {
    anchors: VecDeque<(Instant, u64)>,
    last: Option<(Instant, u64)>,
}

impl Meter {
    pub(super) fn reset(&mut self, done: u64) {
        self.reset_at(Instant::now(), done);
    }

    pub(super) fn record(&mut self, done: u64) {
        self.record_at(Instant::now(), done);
    }

    pub(super) fn label(&self, done: u64, total: u64) -> String {
        self.label_at(Instant::now(), done, total)
    }

    fn reset_at(&mut self, now: Instant, done: u64) {
        self.anchors.clear();
        self.anchors.push_back((now, done));
        self.last = Some((now, done));
    }

    fn record_at(&mut self, now: Instant, done: u64) {
        let Some((at, previous)) = self.last else {
            return self.reset_at(now, done);
        };
        if done < previous || now < at {
            return self.reset_at(now, done);
        }
        if done == previous {
            return;
        }
        self.last = Some((now, done));
        if self.anchors.back().is_some_and(|&(t, _)| now - t >= STEP) {
            self.anchors.push_back((now, done));
        }
        // Keep one anchor across the left edge so that even a slow transfer
        // with more than four seconds between blocks has a measured interval.
        while self.anchors.get(1).is_some_and(|&(t, _)| now - t >= WINDOW) {
            self.anchors.pop_front();
        }
    }

    fn label_at(&self, now: Instant, done: u64, total: u64) -> String {
        if done >= total {
            return "Dokončuji…".into();
        }
        let (Some(&(start, baseline)), Some((at, latest))) = (self.anchors.front(), self.last)
        else {
            return "Měřím rychlost…".into();
        };
        if now.saturating_duration_since(at) >= STALL {
            return "Čekám na data…".into();
        }
        let elapsed = at.saturating_duration_since(start);
        if elapsed < STEP || latest <= baseline || done < latest {
            return "Měřím rychlost…".into();
        }
        let rate = (latest - baseline) as f64 / elapsed.as_secs_f64();
        let seconds = ((total - done) as f64 / rate).ceil() as u64;
        let speed = crate::files::size(rate.round() as u64);
        let eta = match seconds {
            0..60 => format!("{seconds} s"),
            60..3600 => format!("{} min {} s", seconds / 60, seconds % 60),
            3600..86400 => format!("{} h {} min", seconds / 3600, seconds / 60 % 60),
            _ => format!("{} d {} h", seconds / 86400, seconds / 3600 % 24),
        };
        format!("{speed}/s · zbývá {eta}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    #[test]
    fn file_speed_excludes_existing_bytes_and_time_on_pause() {
        let t = Instant::now();
        let mut m = Meter::default();
        let existing = 90 * 1024 * MIB;
        let total = existing + 244 * MIB;
        m.reset_at(t, existing);
        let done = existing + 4 * MIB;
        let at = t + Duration::from_millis(1250);
        m.record_at(at, done);
        assert_eq!(m.label_at(at, done, total), "3,2 MiB/s · zbývá 1 min 15 s");
        let resumed = at + Duration::from_secs(600);
        m.reset_at(resumed, done);
        assert!(!m.label_at(resumed, done, total).contains("zbývá"));
        let next = resumed + Duration::from_secs(1);
        m.record_at(next, done + MIB);
        assert_eq!(
            m.label_at(next, done + MIB, total),
            "1,0 MiB/s · zbývá 3 min 59 s"
        );
    }

    #[test]
    fn file_speed_has_no_eta_on_stall_or_unusable_samples() {
        let t = Instant::now();
        let mut m = Meter::default();
        assert_eq!(m.label_at(t, 0, 0), "Dokončuji…");
        assert!(!m.label_at(t, 0, MIB).contains("zbývá"));
        m.reset_at(t, 0);
        m.record_at(t, MIB);
        assert!(!m.label_at(t, MIB, 3 * MIB).contains("zbývá"));
        m.record_at(t + STEP, 2 * MIB);
        m.record_at(t + STALL, 2 * MIB);
        assert_eq!(
            m.label_at(t + STEP + STALL, 2 * MIB, 3 * MIB),
            "Čekám na data…"
        );
        m.record_at(t + STALL + STEP, MIB);
        assert!(!m.label_at(t + STALL + STEP, MIB, 3 * MIB).contains("zbývá"));
    }

    #[test]
    fn file_speed_history_is_bounded_and_follows_recent_rate() {
        let start = Instant::now();
        let mut m = Meter::default();
        m.reset_at(start, 0);
        for n in 1..=100_000 {
            m.record_at(start + Duration::from_millis(n), n * MIB);
        }
        assert!(m.anchors.len() <= 22);
        let mut done = 100_000 * MIB;
        for n in 101..=105 {
            done += MIB;
            m.record_at(start + Duration::from_secs(n), done);
        }
        assert_eq!(
            m.label_at(start + Duration::from_secs(105), done, done + 2 * MIB),
            "1,0 MiB/s · zbývá 2 s"
        );
    }
}
