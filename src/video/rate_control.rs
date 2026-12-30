//! Translate the application bitrate target into FFmpeg AV1 global_quality.
//! FFmpeg uses CQP. Update its input only between GOPs using completed packets.
use super::{Duration, Instant, Quality};
use crate::metrics::{Profile, profile};

#[derive(Default, Clone)]
struct Sample {
    first: Option<Instant>,
    key_bytes: u64,
    largest_key: u64,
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

#[derive(Default, Clone)]
pub(super) struct FfmpegQuality {
    pub(super) qp: u32,
    target: u32,
    seed: u32,
    refresh_budget: Option<u64>,
    profile: Option<Profile>,
    sample: Sample,
    activity: Activity,
}

impl FfmpegQuality {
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

    /// D3D12VA's global_quality accepts the full AV1 qindex range.
    pub(super) fn qindex(&self) -> u32 {
        (self.qp * 4).clamp(1, 255)
    }

    pub(super) fn record(&mut self, submitted: Instant, key: bool, bytes: usize) {
        self.sample.first.get_or_insert(submitted);
        if key {
            self.sample.key_bytes += bytes as u64;
            self.sample.largest_key = self.sample.largest_key.max(bytes as u64);
        } else {
            self.sample.inter_bytes += bytes as u64;
            self.sample.inter_frames += 1;
        }
    }

    // An intra picture is sent on one link even when successive deltas
    // are striped. Reserve time for jitter and decode inside 250 ms.
    pub(super) fn refresh_limit(&mut self, status: crate::metrics::RateStatus, paths: u32) {
        self.refresh_budget = (status.mode != crate::metrics::RateMode::Manual
            && (500..=4000).contains(&status.target)
            && status.target.saturating_mul(2) < status.limit)
            .then(|| u64::from((status.target / paths.clamp(1, 2)).max(750)) * 160 / 8);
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
        // Keep a tighter dead band on moving content. A single oversized
        // keyframe must not cause a large quantizer jump at normal load.
        let moving =
            matches!(self.activity, Activity::Low | Activity::High) && profile != Profile::Economy;
        let delta = if ratio > (if moving { 1.0 } else { 1.10 }) {
            let raise = (ratio.log2() * 5.).ceil().min(max_raise);
            if moving && inter <= 1. && ratio < 2.5 {
                raise.min(2.)
            } else {
                raise
            }
        } else if moving && ratio < 0.88 {
            if ratio >= 0.72 { -1. } else { -gain }
        } else if ratio < 0.72 {
            -gain
        } else {
            0.
        };
        // Cheap deltas can leave ample average bandwidth but still let
        // a single increasingly detailed key stall both viewers. Bound
        // only the extra detail, never accumulate repeated QP penalties.
        let delta = if let Some(budget) = self
            .refresh_budget
            .filter(|_| q.mode() != crate::metrics::RateMode::Manual)
        {
            if sample.largest_key > budget {
                delta.max(if old < self.seed { 1. } else { 0. })
            } else if sample.largest_key * 4 > budget * 3 {
                delta.max(0.)
            } else {
                delta.max(-1.)
            }
        } else {
            delta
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
    fn ffmpeg_quality_uses_the_full_av1_scale() {
        let q = Quality::default();
        let mut rate = FfmpegQuality::for_profile(q, 1920, 1080, Profile::Auto);
        assert_eq!(rate.qindex(), 100);
        rate.qp = 51;
        assert_eq!(rate.qindex(), 204);
    }

    #[test]
    fn live_profile_changes_rebase_at_keyframes_and_economy_reserves_bandwidth() {
        let q = Quality::default();
        let now = Instant::now();
        let mut rate = FfmpegQuality::for_profile(q, 1920, 1080, Profile::Desktop);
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
    fn sparse_deltas_cannot_inflate_refreshes_during_severe_network_cut() {
        use crate::metrics::{RateMode, RateStatus};
        let q = Quality {
            kbps: 2200,
            ..Default::default()
        };
        let mut r = FfmpegQuality::for_profile(q, 1920, 1080, Profile::Auto);
        let mut status = RateStatus {
            mode: RateMode::Quality,
            target: q.kbps,
            limit: 25000,
            ..Default::default()
        };
        r.refresh_limit(status, 2);
        assert_eq!(r.refresh_budget, Some(22000));
        let now = Instant::now();
        for sec in 0..4 {
            let at = now + Duration::from_secs(sec);
            r.record(at, true, 31000);
            r.record(at, false, 1000);
            r.adjust_for(q, (1920, 1080), at + Duration::from_secs(1), Profile::Auto);
            assert_eq!(r.qp, r.seed);
        }
        status.mode = RateMode::Manual;
        r.refresh_limit(status, 2);
        assert_eq!(r.refresh_budget, None);
        status.mode = RateMode::Balanced;
        status.limit = 2500;
        r.refresh_limit(status, 2);
        assert_eq!(r.refresh_budget, None);
    }

    #[test]
    fn motion_uses_spare_budget_and_protects_detail_on_one_keyframe() {
        let q = Quality {
            kbps: 8000,
            ..Default::default()
        };
        let start = Instant::now();
        let mut rate = FfmpegQuality::for_profile(q, 1920, 1080, Profile::Auto);
        let old = rate.qp;
        for i in 0..50 {
            rate.record(start + Duration::from_millis(i * 20), false, 16000);
        }
        assert!(rate.adjust_for(
            q,
            (1920, 1080),
            start + Duration::from_secs(1),
            Profile::Auto
        ));
        assert_eq!(rate.qp, old - 1);
        let next = start + Duration::from_secs(1);
        rate.record(next, true, 1_000_000);
        for i in 0..50 {
            rate.record(next + Duration::from_millis(i * 20), false, 16000);
        }
        assert!(rate.adjust_for(
            q,
            (1920, 1080),
            next + Duration::from_secs(1),
            Profile::Auto
        ));
        assert_eq!(rate.qp, old + 1);
    }

    #[test]
    fn static_refresh_uses_elapsed_time_not_nominal_fps() {
        let q = Quality::default();
        let start = Instant::now();
        let mut rate = FfmpegQuality::new(q, 1920, 1080);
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
        let mut rate = FfmpegQuality::new(q, 1920, 1080);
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
