//! Sender-side CQP control. Only completed pictures influence the next GOP.
use super::{Duration, Instant, Quality};
use crate::metrics::{Profile, profile};

#[derive(Default)]
struct Sample {
    first: Option<Instant>,
    key_bytes: u64,
    inter_bytes: u64,
    inter_frames: u32,
}

#[derive(Default, Clone, Copy)]
enum Activity {
    #[default]
    Measuring,
    Still,
    Low,
    High,
}

#[derive(Default)]
pub(super) struct Quantizer {
    pub(super) qp: u32,
    target: u32,
    seed: u32,
    profile: Option<Profile>,
    sample: Sample,
    activity: Activity,
}

impl Quantizer {
    pub(super) fn new(q: Quality, w: u32, h: u32) -> Self {
        Self::for_profile(q, w, h, profile())
    }

    fn for_profile(q: Quality, w: u32, h: u32, profile: Profile) -> Self {
        let load = w as f64 * h as f64 * q.fps as f64 / (q.kbps as f64 * 1000.);
        let bias = match profile {
            Profile::Auto => 0.,
            Profile::Desktop => -2.,
            Profile::Gaming => 1.,
            Profile::Cinema => -1.,
            Profile::Economy => 3.,
        };
        let qp = (25. + bias + 5. * (load / 15.552).log2())
            .round()
            .clamp(10., 48.) as u32;
        Self {
            qp,
            target: q.kbps,
            seed: qp,
            profile: Some(profile),
            ..Default::default()
        }
    }

    pub(super) fn record(&mut self, submitted: Instant, key: bool, bytes: usize) {
        self.sample.first.get_or_insert(submitted);
        if key {
            self.sample.key_bytes += bytes as u64;
        } else {
            self.sample.inter_bytes += bytes as u64;
            self.sample.inter_frames += 1;
        }
    }

    pub(super) fn discard_sample(&mut self) {
        self.sample = Sample::default();
        self.activity = Activity::Measuring;
    }

    pub(super) fn kind(&self) -> &'static str {
        match self.activity {
            Activity::Measuring => "Měření",
            Activity::Still => "Statická plocha",
            Activity::Low => "Nízký pohyb",
            Activity::High => "Vysoký pohyb",
        }
    }

    // Called at a keyframe boundary after the old GPU jobs have drained.
    pub(super) fn adjust(&mut self, q: Quality, (w, h): (u32, u32), now: Instant) -> bool {
        self.adjust_for(q, (w, h), now, profile())
    }

    fn adjust_for(
        &mut self,
        q: Quality,
        (w, h): (u32, u32),
        now: Instant,
        profile: Profile,
    ) -> bool {
        let old = self.qp;
        if self.target != q.kbps || self.profile != Some(profile) {
            // Preserve the learned quality offset, but never mix statistics
            // from two targets. Limit the step even on a large slider jump.
            let seed = Self::for_profile(q, w, h, profile).qp;
            let delta = (seed as i32 - self.seed as i32).clamp(-5, 10);
            self.qp = (old as i32 + delta).clamp(8, 51) as u32;
            self.target = q.kbps;
            self.seed = seed;
            self.profile = Some(profile);
            self.discard_sample();
            return self.qp != old;
        }
        let Some(first) = self.sample.first else {
            return false;
        };
        let interval = now.saturating_duration_since(first);
        if interval < Duration::from_millis(450) {
            // Rapid recovery keyframes may span several short GOPs.
            return false;
        }
        let sample = std::mem::take(&mut self.sample);
        if interval > Duration::from_millis(2500) {
            // A paused or suspended stream is not evidence of spare bandwidth.
            self.activity = Activity::Measuring;
            return false;
        }
        let seconds = interval.as_secs_f64();
        let fraction = if profile == Profile::Economy {
            0.72
        } else {
            1.0
        };
        let budget = f64::from(q.kbps) * 125. * seconds * fraction;
        let ratio = (sample.key_bytes + sample.inter_bytes) as f64 / budget;
        // A sparse desktop or very cheap deltas are a proxy for still content.
        // Count refresh and repair keyframes against the real byte budget too.
        let inter = sample.inter_bytes as f64 / budget;
        self.activity = if sample.inter_frames == 0
            || (inter <= 0.04 && sample.inter_bytes < sample.key_bytes)
        {
            Activity::Still
        } else if inter >= 0.45 && sample.inter_frames as f64 >= seconds * f64::from(q.fps) / 3. {
            Activity::High
        } else {
            Activity::Low
        };
        // Preserve fine edges on static content. Increase quantization more
        // gradually on an oversized intra refresh than during sustained motion.
        let (max_raise, gain, detail) = match profile {
            Profile::Auto => match self.activity {
                Activity::Still | Activity::Measuring => (4., 3., 8),
                Activity::Low => (7., 2., 7),
                Activity::High => (10., 1., 6),
            },
            Profile::Desktop => (5., 3., 9),
            Profile::Gaming => (10., 2., 6),
            Profile::Cinema => (4., 1., 7),
            Profile::Economy => (9., 1., 4),
        };
        let delta = if ratio > 1.10 {
            (ratio.log2() * 5.).ceil().min(max_raise)
        } else if ratio < 0.72 {
            -gain
        } else {
            0.
        };
        let floor = self.seed.saturating_sub(detail).max(8);
        self.qp = (old as f64 + delta).clamp(floor.min(old) as f64, 51.) as u32;
        self.qp != old
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_profile_changes_rebase_at_keyframes_and_economy_reserves_bandwidth() {
        let q = Quality::default();
        let now = Instant::now();
        let mut rate = Quantizer::for_profile(q, 1920, 1080, Profile::Desktop);
        let base = rate.qp;
        rate.record(now, true, 123_000);
        assert!(rate.adjust_for(q, (1920, 1080), now, Profile::Economy));
        assert_eq!(rate.qp, base + 5);
        assert!(rate.sample.first.is_none());
        rate.record(now, true, 900_000);
        assert!(rate.adjust_for(
            q,
            (1920, 1080),
            now + Duration::from_secs(1),
            Profile::Economy
        ));
        assert!(rate.qp > base + 5);
    }

    #[test]
    fn static_refresh_uses_elapsed_time_not_nominal_fps() {
        let q = Quality::default();
        let start = Instant::now();
        let mut rate = Quantizer::new(q, 1920, 1080);
        let old = rate.qp;
        rate.record(start, true, 250_000);
        assert!(rate.adjust(q, (1920, 1080), start + Duration::from_secs(1)));
        assert_eq!(rate.kind(), "Statická plocha");
        assert_eq!(rate.qp, old - 3);
        rate.record(start, true, 2_000_000);
        assert!(rate.adjust(q, (1920, 1080), start + Duration::from_secs(1)));
        assert!(rate.qp > old - 3);
        rate.record(start, true, 250_000);
        rate.record(start + Duration::from_millis(300), false, 70_000);
        rate.adjust(q, (1920, 1080), start + Duration::from_secs(1));
        assert_eq!(rate.kind(), "Nízký pohyb");
    }

    #[test]
    fn motion_and_keyframes_share_one_budget_across_short_gops() {
        let q = Quality::default();
        let start = Instant::now();
        let mut rate = Quantizer::new(q, 1920, 1080);
        let old = rate.qp;
        rate.record(start, true, 350_000);
        assert!(!rate.adjust(q, (1920, 1080), start + Duration::from_millis(250)));
        rate.record(start + Duration::from_millis(250), true, 350_000);
        for i in 0..30 {
            rate.record(start + Duration::from_millis(260 + i * 17), false, 20_000);
        }
        assert!(rate.adjust(q, (1920, 1080), start + Duration::from_secs(1)));
        assert_eq!(rate.kind(), "Vysoký pohyb");
        assert!(rate.qp > old);
        rate.record(start, true, 9_000_000);
        assert!(!rate.adjust(q, (1920, 1080), start + Duration::from_secs(10)));
        assert!(rate.sample.first.is_none());
    }
}
