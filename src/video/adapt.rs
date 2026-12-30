//! Temporary capture ceilings. Every size, including 1800p, is negotiated
//! as a normal offer so no participant needs to assume hardware support.
use super::{Duration, Instant, RATES, negotiation::Offer};
use crate::metrics::{Counters, Priority, Profile, RateMode, guide};

#[derive(Default)]
struct Ceiling {
    height: Option<u32>,
    fps: Option<u32>,
    healthy: Duration,
    reduced_for: Duration,
    prefer_size: bool,
}
impl Ceiling {
    fn apply(&self, base: Offer) -> Offer {
        Offer {
            height: self.height.map_or(base.height, |h| h.min(base.height)),
            fps: self.fps.map_or(base.fps, |f| f.min(base.fps)),
            ..base
        }
    }

    fn limited(&self) -> bool {
        self.height.is_some() || self.fps.is_some()
    }

    fn cut(&mut self, actual: Offer, size_first: bool) {
        let smaller = [2160, 1800, 1440, 1080]
            .into_iter()
            .find(|&h| h < actual.height);
        let slower = RATES.iter().rev().copied().find(|&r| r < actual.fps);
        if let Some(h) = smaller.filter(|_| size_first || slower.is_none()) {
            self.height = Some(h);
            self.prefer_size = false;
        } else if let Some(fps) = slower {
            self.fps = Some(fps);
            self.prefer_size = true;
        }
        self.reduced_for = Duration::ZERO;
        self.healthy = Duration::ZERO;
    }

    // Only lift our own ceiling. Never clear a restriction imposed by the other controller.
    fn recover(&mut self, base: Offer, size_first: bool, fits: impl Fn(Offer) -> bool) {
        let current = self.apply(base);
        for size in [size_first, !size_first] {
            let next = if size && self.height.is_some() {
                let height = [1440, 1800, 2160]
                    .into_iter()
                    .find(|&h| h > current.height && h < base.height)
                    .unwrap_or(base.height);
                Offer { height, ..current }
            } else if !size && self.fps.is_some() {
                let fps = RATES
                    .iter()
                    .copied()
                    .find(|&r| r > current.fps && r <= base.fps)
                    .unwrap_or(base.fps);
                Offer { fps, ..current }
            } else {
                continue;
            };
            if fits(next) {
                self.height = (next.height < base.height).then_some(next.height);
                self.fps = (next.fps < base.fps).then_some(next.fps);
                self.prefer_size = size && self.limited();
                self.healthy = Duration::ZERO;
                break;
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Adaptation {
    base: Option<Offer>,
    recent_skips: u64,
    recent_frames: u64,
    window: Duration,
    gpu_busy: bool,
    gpu: Ceiling,
    network: Ceiling,
    sample: Option<(Instant, Counters)>,
    last_pacing: Option<Instant>,
    drain_grace: Option<Instant>,
    pending_resize: Option<u64>,
}

impl Adaptation {
    #[cfg(test)]
    pub(crate) fn update(
        &mut self,
        now: Instant,
        base: Offer,
        agreed: Option<Offer>,
        priority: Priority,
        counters: Counters,
        pressure: bool,
    ) -> Offer {
        self.update_projected(now, base, (agreed, |_| None), priority, counters, pressure)
    }
    pub(crate) fn update_projected(
        &mut self,
        now: Instant,
        base: Offer,
        (agreed, predict): (Option<Offer>, impl Fn(Offer) -> Option<Offer>),
        priority: Priority,
        counters: Counters,
        pressure: bool,
    ) -> Offer {
        if self.base != Some(base) {
            *self = Self {
                base: Some(base),
                sample: Some((now, counters)),
                ..Self::default()
            };
            return base;
        }
        let rate = counters.rate;
        if rate.mode == RateMode::Manual {
            self.network = Ceiling::default();
        }
        if priority == Priority::Fixed {
            self.gpu = Ceiling::default();
        }
        let current = self.network.apply(self.gpu.apply(base));
        // An entire 4K intra frame can block a megabit link for a second.
        // Use only an already-probed common format. Do not wait for the
        // slower aggregate feedback loop or change the user's preference.
        if rate.mode != RateMode::Manual
            && let Some(actual) = agreed
            && actual.native == current.native
            && actual.height > 1080
            && counters
                .emergency
                .is_some_and(|k| k.saturating_mul(2) < guide(actual).1)
            && counters.frames > 0
        {
            let safe = Offer {
                height: 1080,
                ..current
            };
            if predict(safe).is_some_and(|next| {
                next.height == 1080
                    && next.codec == actual.codec
                    && next.native == actual.native
                    && next.fps == actual.fps
                    && next.color == actual.color
            }) {
                self.network.height = Some(1080);
                self.network.reduced_for = Duration::ZERO;
                self.network.healthy = Duration::ZERO;
                self.pending_resize = None;
                return safe;
            }
        }
        let Some((previous, before)) = self.sample else {
            self.sample = Some((now, counters));
            return current;
        };
        let elapsed = now.saturating_duration_since(previous);
        if elapsed < Duration::from_millis(500) {
            return current;
        }
        self.sample = Some((now, counters));
        let frames = counters.frames.saturating_sub(before.frames);
        let dropped = counters.gpu_skips.saturating_sub(before.gpu_skips);
        let interrupted = elapsed > Duration::from_secs(2) || agreed.is_none();
        if interrupted || counters.link.paced_ticks < 6 || !rate.constrained() {
            self.last_pacing = None;
        } else if counters.network_tick != before.network_tick {
            self.last_pacing = Some(now);
        }
        if (frames == 0 && dropped == 0) || interrupted {
            // A full queue can deliberately pause the encoder for an entire
            // sampling window. Count that time only while fresh local pacing
            // reports arrive. Wait for actual work before changing format.
            self.network.reduced_for = if self
                .last_pacing
                .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(2))
            {
                self.network.reduced_for + elapsed
            } else {
                Duration::ZERO
            };
            self.pending_resize = None;
            self.network.healthy = Duration::ZERO;
            self.gpu.reduced_for = Duration::ZERO;
            self.gpu.healthy = Duration::ZERO;
            self.gpu_busy = false;
            self.recent_skips = 0;
            self.recent_frames = 0;
            self.window = Duration::ZERO;
            return current;
        }
        let actual = agreed.unwrap_or(current);
        let budget = 1_000_000 / u64::from(actual.fps);
        self.gpu_busy =
            pressure || dropped >= 2 && dropped * 8 > frames || counters.latency_us > budget * 2;
        self.window += elapsed;
        self.recent_skips += dropped;
        self.recent_frames += frames;
        let sustained = self.recent_skips >= 3 && self.recent_skips * 20 > self.recent_frames;
        if self.window >= Duration::from_secs(5) {
            self.window = Duration::ZERO;
            self.recent_skips = 0;
            self.recent_frames = 0;
        }
        let healthy_gpu = !self.gpu_busy && !sustained && counters.latency_us <= budget * 3 / 2;
        let advance = |duration: Duration, ok| {
            if ok {
                duration + elapsed
            } else {
                Duration::ZERO
            }
        };
        let gpu = &mut self.gpu;
        let net = &mut self.network;
        gpu.reduced_for = advance(gpu.reduced_for, self.gpu_busy);
        // The bitrate floor can still be undershot for several ticks after
        // a queue drains. Restart the downshift timer on measured progress,
        // never on an uncorroborated remote report or an idle refresh.
        let link = counters.link;
        let confirmed = !link.backlogged()
            && link.active_paths > 0
            && link.isolated_paths == 0
            && link.offered_bytes >= 32_768
            && link.served_bytes >= link.offered_bytes * 9 / 10
            && link.viewers > 0
            && link.receivers == link.viewers
            && link.min_received_fps.is_some_and(|fps| fps >= 8)
            && link.min_received_kbps.is_some_and(|v| v > 0);
        // The last full interval may still contain the end of a queue
        // stall. Do not start a disruptive resize while writes catch up.
        // This grace is bounded even when the network keeps oscillating.
        let local_drain = rate.constrained()
            && frames > 0
            && !link.busy
            && link.network_drops == 0
            && !link.downstream
            && link.active_paths > 0
            && link.offered_bytes >= 32768
            && link.served_bytes >= link.offered_bytes * 9 / 10
            && (before.link.backlogged() && !link.backlogged()
                || before.link.paced_ticks >= 18
                    && link.paced_ticks < 12
                    && link.paced_ticks < before.link.paced_ticks / 3);
        if local_drain
            && self
                .drain_grace
                .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(8))
        {
            self.drain_grace = Some(now);
        }
        let clearing = confirmed
            && (before.link.backlogged()
                || (rate.target > before.rate.target && rate.limit == before.rate.limit));
        let draining = self
            .drain_grace
            .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(2))
            && !link.busy
            && !link.downstream
            && link.network_drops == 0
            && link.paced_ticks < 12;
        net.reduced_for = advance(
            net.reduced_for,
            rate.constrained()
                && !clearing
                && !draining
                && !(net.height == Some(1080)
                    && !link.backlogged()
                    && link
                        .min_received_fps
                        .is_some_and(|fps| fps >= actual.fps * 2 / 3))
                && !(confirmed && net.limited() && rate.target > before.rate.target),
        );
        gpu.healthy = advance(gpu.healthy, gpu.limited() && healthy_gpu);
        // Congestion can precede the next bitrate cut. Keep GPU history
        // independent but do not increase the shared format into a full queue.
        let room_to_grow = rate.mode == RateMode::Manual || !counters.link.backlogged();
        net.healthy = advance(
            net.healthy,
            net.limited() && !rate.constrained() && room_to_grow,
        );
        // A step changes at most one dimension per controller. A sustained
        // overload must be measured again at the new size before cutting further.
        if priority != Priority::Fixed
            && (priority != Priority::Resolution || actual.fps > RATES[0])
            && gpu.reduced_for
                >= Duration::from_secs(if priority == Priority::Smooth { 4 } else { 6 })
        {
            gpu.cut(actual, priority == Priority::Smooth);
        }
        if net.reduced_for >= Duration::from_secs(4) && gpu.apply(net.apply(base)) == current {
            let size_first = match rate.mode {
                RateMode::Smooth => true,
                RateMode::Balanced => net.prefer_size || actual.fps <= 30,
                RateMode::Quality => actual.fps <= 30,
                RateMode::Manual => false,
            };
            // A resize discards more work than a cadence change. If the
            // last report was dominated by pacing, require a fresh tick to
            // confirm it before allocating new surfaces.
            if size_first
                && actual.height > 1080
                && link.paced_ticks >= 6
                && link.viewers > 0
                && net.reduced_for < Duration::from_secs(6)
                && *self.pending_resize.get_or_insert(counters.network_tick)
                    == counters.network_tick
            {
                return gpu.apply(net.apply(base));
            }
            net.cut(actual, size_first);
        }
        self.pending_resize = None;
        if gpu.apply(net.apply(base)) != current {
            gpu.reduced_for = Duration::ZERO;
            net.reduced_for = Duration::ZERO;
        } else if healthy_gpu && !rate.constrained() && room_to_grow {
            // Use the negotiated colour budget, while preserving the original
            // offer for the next capability check (e.g. a departing SDR viewer).
            let fits = |candidate: Offer| {
                let effective = predict(candidate).unwrap_or(Offer {
                    color: actual.color,
                    ..candidate
                });
                rate.mode == RateMode::Manual
                    || rate.target == 0
                    || rate.target >= guide(effective).1.min(rate.limit)
            };
            let early = confirmed
                && link.paced_ticks == 0
                && !link.delay_rising
                && !link.downstream
                && link.complete_video_feedback()
                && !rate.capacity_limited;
            let hold = if early && rate.recovery_ceiling.is_some() {
                2
            } else if early {
                4
            } else {
                6
            };
            if net.healthy >= Duration::from_secs(hold) {
                let size_first = match rate.mode {
                    RateMode::Quality => true,
                    RateMode::Balanced => current.fps >= 30 && !net.prefer_size,
                    _ => false,
                };
                // A verified fast return can cross the 4K budget in one
                // more sample. Avoid two expensive temporary surfaces when
                // the negotiated base is about to fit. Never wait forever.
                if early
                    && net.height == Some(1080)
                    && net.fps.is_none()
                    && rate.recovery_ceiling.is_some()
                    && predict(base) == Some(base)
                    && !fits(gpu.apply(base))
                    && net.healthy < Duration::from_secs(5)
                {
                    return gpu.apply(net.apply(base));
                }
                if early
                    && (net.height == Some(1080)
                        || net.height.is_some() && rate.recovery_ceiling.is_some())
                    && net.fps.is_none()
                    && predict(base) == Some(base)
                    && fits(gpu.apply(base))
                {
                    net.height = None;
                    net.healthy = Duration::ZERO;
                } else {
                    net.recover(base, size_first, |next| fits(gpu.apply(next)));
                }
            }
            if gpu.healthy >= Duration::from_secs(25) && gpu.apply(net.apply(base)) == current {
                gpu.recover(base, priority == Priority::Resolution, |next| {
                    fits(net.apply(next))
                });
            }
        }
        gpu.apply(net.apply(base))
    }

    pub(crate) fn note(&self) -> &'static str {
        if self.gpu_busy {
            return "Přetížení GPU";
        }
        if !self.network.reduced_for.is_zero() {
            return "Nízký tok pro současný formát";
        }
        if self.network.limited() {
            if self.network.healthy >= Duration::from_secs(6) {
                return "Vyšší formát vyžaduje větší datový tok";
            }
            return "Čekám na stabilní přenos";
        }
        if self.gpu.limited() {
            return "Čekám na stabilní výkon GPU";
        }
        ""
    }

    pub(crate) fn gpu_limited(&self) -> bool {
        self.gpu_busy
    }

    pub(crate) fn gpu_recovering(&self) -> bool {
        !self.gpu_busy && self.gpu.limited()
    }

    pub(crate) fn preview_period(&self, profile: Profile, pressure: bool) -> Duration {
        let ms = if pressure {
            500
        } else if self.gpu_busy || self.network.limited() || self.gpu.limited() {
            // A step down clears the overload timer, not the need to keep
            // preview work low until the original offer can be restored.
            250
        } else {
            match profile {
                Profile::Desktop => 150,
                Profile::Gaming => 125,
                Profile::Cinema => 83,
                Profile::Economy => 200,
                Profile::Auto => 100,
            }
        };
        Duration::from_millis(ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::Quality;

    fn offer() -> Offer {
        Offer::new(
            (3840, 2160),
            Quality {
                height: 2160,
                ..Default::default()
            },
        )
    }

    #[test]
    fn critical_downshift_requires_confirmed_format_and_auto() {
        let start = Instant::now();
        for (manual, allowed, h) in [
            (true, true, 2160),
            (false, false, 2160),
            (false, true, 1080),
        ] {
            let mut a = Adaptation::default();
            let base = offer();
            let mut s = Counters {
                frames: 40,
                emergency: Some(2300),
                ..Default::default()
            };
            if manual {
                s.rate.mode = RateMode::Manual;
            }
            a.update(start, base, Some(base), Priority::Fixed, s, false);
            let mode = a.update_projected(
                start + Duration::from_millis(120),
                base,
                (Some(base), |v| allowed.then_some(v)),
                Priority::Fixed,
                s,
                false,
            );
            assert_eq!(mode.height, h);
            assert_eq!(mode.fps, base.fps);
            assert!(!a.gpu_limited());
        }
    }

    #[test]
    fn critical_downshift_honours_the_actual_sdr_fallback_and_keeps_hdr_preference() {
        use crate::video::Color;
        let base = Offer {
            color: Color::Hdr10,
            ..offer()
        };
        let actual = Offer {
            color: Color::Sdr8,
            ..base
        };
        let now = Instant::now();
        let mut a = Adaptation::default();
        let s = Counters {
            frames: 40,
            emergency: Some(1100),
            ..Default::default()
        };
        a.update(now, base, Some(actual), Priority::Fixed, s, false);
        let next = a.update_projected(
            now + Duration::from_millis(120),
            base,
            (Some(actual), |v| {
                Some(Offer {
                    color: Color::Sdr8,
                    ..v
                })
            }),
            Priority::Fixed,
            s,
            false,
        );
        assert_eq!(
            next,
            Offer {
                height: 1080,
                ..base
            }
        );
    }

    #[test]
    fn paused_encoder_counts_only_recent_locally_paced_intervals() {
        let start = Instant::now();
        let base = offer();
        for (ticks, fresh, fps) in [(12, true, 45), (0, true, 60), (12, false, 60)] {
            let mut a = Adaptation::default();
            let mut c = Counters::default();
            c.rate.limit = 25_000;
            c.rate.target = 9_000;
            c.rate.floor = 16_000;
            c.link.paced_ticks = ticks;
            let mut actual = base;
            for step in 0_u64..=8 {
                c.network_tick = if fresh { step.div_ceil(2) } else { step.min(1) };
                if step.is_multiple_of(2) {
                    c.frames += 1;
                }
                actual = a.update(
                    start + Duration::from_millis(step * 500),
                    base,
                    Some(actual),
                    Priority::Fixed,
                    c,
                    false,
                );
                if step < 8 {
                    assert_eq!(actual, base);
                }
            }
            assert_eq!(actual.fps, fps);
            assert!(!a.gpu_limited());
        }
    }

    #[test]
    fn expensive_resize_waits_for_a_fresh_queue_report() {
        let start = Instant::now();
        let base = offer();
        for released in [false, true] {
            let mut a = Adaptation::default();
            let mut c = Counters::default();
            c.rate.mode = RateMode::Smooth;
            c.rate.limit = 25000;
            c.rate.floor = 16000;
            c.rate.target = 4400;
            c.link.viewers = 2;
            c.link.active_paths = 2;
            c.link.offered_bytes = 120000;
            c.link.served_bytes = 120000;
            for step in 0..=10 {
                c.network_tick = step / 2;
                c.frames += 10;
                c.link.paced_ticks = if step == 10 && released { 7 } else { 60 };
                let f = a.update(
                    start + Duration::from_millis(step * 500),
                    base,
                    Some(base),
                    Priority::Fixed,
                    c,
                    false,
                );
                assert_eq!(f.height, if step == 10 && !released { 1800 } else { 2160 });
            }
        }
    }

    #[test]
    fn falling_pacing_defers_a_late_resize_even_when_one_receipt_is_late() {
        let start = Instant::now();
        let base = offer();
        let mut a = Adaptation::default();
        let mut c = Counters::default();
        c.rate.limit = 25_000;
        c.rate.floor = 16_000;
        c.rate.target = 6000;
        c.link.active_paths = 2;
        c.link.offered_bytes = 180000;
        c.link.served_bytes = 180000;
        c.link.viewers = 2;
        c.link.receivers = 1;
        for t in 0..=9 {
            c.frames += 25;
            c.network_tick = t;
            c.link.paced_ticks = if t < 4 {
                62
            } else if t == 4 {
                7
            } else {
                0
            };
            let mode = a.update(
                start + Duration::from_secs(t),
                base,
                Some(base),
                Priority::Fixed,
                c,
                false,
            );
            assert_eq!(mode.fps, if t < 9 { 60 } else { 45 });
        }
    }

    #[test]
    fn confirmed_drain_defers_downshift_but_stalled_growth_does_not() {
        let base = offer();
        let start = Instant::now();
        let mut a = Adaptation::default();
        let mut c = Counters::default();
        c.rate.limit = 25_000;
        c.rate.floor = 16_000;
        c.link.active_paths = 1;
        c.link.offered_bytes = 500_000;
        c.link.viewers = 1;
        c.link.receivers = 1;
        c.link.min_received_kbps = Some(3000);
        c.link.min_received_fps = Some(45);
        for t in 0..=10 {
            c.rate.target = if t < 6 { 7000 } else { 8400 };
            c.frames += 60;
            c.link.busy = t < 4;
            if !c.link.busy {
                c.link.served_bytes = c.link.offered_bytes;
            }
            let out = a.update(
                start + Duration::from_secs(t),
                base,
                Some(base),
                Priority::Fixed,
                c,
                false,
            );
            assert_eq!(out.fps, if t < 10 { 60 } else { 45 });
        }
    }

    #[test]
    fn new_queue_pressure_defers_a_pending_format_upgrade() {
        let base = offer();
        for path in 0..3 {
            let start = Instant::now();
            let mut a = Adaptation::default();
            let mut c = Counters::default();
            c.rate.limit = 25_000;
            c.rate.floor = 16_000;
            let mut actual = base;
            for t in 0..=16 {
                c.rate.target = if t <= 4 { 8000 } else { 18_000 };
                c.frames += 60;
                c.link.busy = t == 10 && path == 0;
                c.link.network_drops = u64::from(t == 10 && path == 1);
                c.link.paced_ticks = if t == 10 && path == 2 { 6 } else { 0 };
                actual = a.update(
                    start + Duration::from_secs(t),
                    base,
                    Some(actual),
                    Priority::Fixed,
                    c,
                    false,
                );
                if (4..16).contains(&t) {
                    assert_eq!(actual.fps, 45);
                }
            }
            assert_eq!(actual, base);
        }
    }

    #[test]
    fn after_queue_overflow_sparse_capture_skips_do_not_freeze_recovery() {
        let mut control = Adaptation::default();
        let mut r = crate::metrics::Rate::default();
        let start = Instant::now();
        let base = offer();
        let q = Quality {
            height: 2160,
            kbps: 25_000,
            ..Default::default()
        };
        let mut mode = base;
        let mut counters = Counters::default();
        let mut reduced = false;
        for t in 0..=100u64 {
            let time = start + Duration::from_secs(t);
            counters.network_tick = t;
            counters.frames += mode.fps as u64;
            counters.bytes += 1_000_000;
            counters.link.network_drops = if t <= 7 { 6 } else { 0 };
            if t > 7 && t % 5 == 0 {
                counters.gpu_skips += 1;
            }
            counters.rate = r.update(q, mode, counters, time);
            mode = control.update(time, base, Some(mode), Priority::Fixed, counters, false);
            reduced |= mode.fps < 60;
            if t >= 40 {
                assert_eq!(mode, base);
            }
        }
        assert!(reduced);
    }

    #[test]
    fn quality_restores_pixels_before_fps_when_only_4k30_fits() {
        let mut control = Adaptation::default();
        let start = Instant::now();
        let mut mode = offer();
        for sec in 0..=36 {
            let rate = crate::metrics::RateStatus {
                mode: RateMode::Quality,
                limit: 25000,
                target: if sec <= 12 { 8000 } else { 12000 },
                floor: guide(mode).1,
                ..Default::default()
            };
            let c = Counters {
                rate,
                frames: sec * 60,
                ..Default::default()
            };
            mode = control.update(
                start + Duration::from_secs(sec),
                offer(),
                Some(mode),
                Priority::Fixed,
                c,
                false,
            );
            if sec == 12 {
                assert_eq!((mode.height, mode.fps), (1800, 30));
            }
        }
        assert_eq!((mode.height, mode.fps), (2160, 30));
    }

    #[test]
    fn sustained_bandwidth_shortfall_changes_the_format_by_mode() {
        let start = Instant::now();
        for (mode, first, second) in [
            (RateMode::Quality, (2160, 45), (2160, 30)),
            (RateMode::Balanced, (2160, 45), (1800, 45)),
            (RateMode::Smooth, (1800, 60), (1440, 60)),
            (RateMode::Manual, (2160, 60), (2160, 60)),
        ] {
            let mut control = Adaptation::default();
            let mut frame = offer();
            for sec in 0..=48 {
                let target = if sec <= 8 { 3000 } else { 36000 };
                let rate = crate::metrics::RateStatus {
                    mode,
                    limit: 36000,
                    target,
                    floor: guide(frame).1,
                    ..Default::default()
                };
                let counters = Counters {
                    rate,
                    frames: sec * 60,
                    ..Default::default()
                };
                frame = control.update(
                    start + Duration::from_secs(sec),
                    offer(),
                    Some(frame),
                    Priority::Fixed,
                    counters,
                    false,
                );
                if sec < 4 {
                    assert_eq!(frame, offer());
                }
                if sec == 4 {
                    assert_eq!((frame.height, frame.fps), first);
                }
                if sec == 8 {
                    assert_eq!((frame.height, frame.fps), second);
                }
            }
            assert_eq!(frame, offer());
        }
    }

    #[test]
    fn a_pause_is_not_a_healthy_interval_and_manual_changes_win() {
        let mut control = Adaptation::default();
        let start = Instant::now();
        let base = Offer {
            height: 1550,
            fps: 45,
            ..offer()
        };
        let mut mode = base;
        for sec in 0..=4 {
            let counters = Counters {
                frames: sec * 45,
                ..Default::default()
            };
            mode = control.update(
                start + Duration::from_secs(sec),
                base,
                Some(mode),
                Priority::Smooth,
                counters,
                true,
            );
        }
        assert_eq!(mode.height, 1440);
        let now = start + Duration::from_secs(60);
        assert_eq!(
            control.update(
                now,
                base,
                Some(mode),
                Priority::Smooth,
                Counters {
                    frames: 181,
                    ..Default::default()
                },
                false
            ),
            mode
        );
        let manual = Offer {
            height: 1200,
            ..base
        };
        assert_eq!(
            control.update(
                now,
                manual,
                Some(mode),
                Priority::Smooth,
                Counters::default(),
                true
            ),
            manual
        );
    }

    #[test]
    fn smooth_reduces_size_before_fps_and_recovers_one_step_at_a_time() {
        let mut control = Adaptation::default();
        let start = Instant::now();
        let mut mode = offer();
        let mut tick = |sec: u64, pressure| {
            let counters = Counters {
                frames: sec * 60,
                ..Default::default()
            };
            mode = control.update(
                start + Duration::from_secs(sec),
                offer(),
                Some(mode),
                Priority::Smooth,
                counters,
                pressure,
            );
            (mode.height, mode.fps)
        };
        for i in 0..4 {
            assert_eq!(tick(i, true), (2160, 60));
        }
        assert_eq!(tick(4, true), (1800, 60));
        for i in 5..=16 {
            let expected = match i {
                5..=7 => (1800, 60),
                8..=11 => (1440, 60),
                12..=15 => (1080, 60),
                _ => (1080, 45),
            };
            assert_eq!(tick(i, true), expected);
        }
        for i in 17..41 {
            assert_eq!(tick(i, false), (1080, 45));
        }
        assert_eq!(tick(41, false), (1080, 60));
        for i in 42..116 {
            tick(i, false);
        }
        assert_eq!(tick(116, false), (2160, 60));
        assert_eq!(
            control.preview_period(Profile::Auto, false),
            Duration::from_millis(100)
        );
    }

    #[test]
    fn fixed_and_resolution_priorities_keep_native_offer() {
        for priority in [Priority::Fixed, Priority::Resolution] {
            let mut control = Adaptation::default();
            let start = Instant::now();
            let mut mode = offer();
            for sec in 0..=6 {
                let mut counters = Counters {
                    frames: sec * 60,
                    ..Default::default()
                };
                counters.latency_us = 90_000; // Sustained GPU overload, independent of the link.
                mode = control.update(
                    start + Duration::from_secs(sec),
                    offer(),
                    Some(mode),
                    priority,
                    counters,
                    false,
                );
            }
            assert_eq!(mode.height, 2160);
            assert_eq!(mode.fps, if priority == Priority::Fixed { 60 } else { 45 });
            assert!(control.preview_period(Profile::Auto, false) > Duration::from_millis(100));
            assert_eq!(
                control.preview_period(Profile::Cinema, true),
                Duration::from_millis(500)
            );
        }
    }
    #[test]
    fn resolution_priority_holds_pixels_at_minimum_fps() {
        let start = Instant::now();
        let mut ctrl = Adaptation::default();
        let mut mode = offer();
        for t in 0..=50 {
            mode = ctrl.update(
                start + Duration::from_secs(t),
                offer(),
                Some(mode),
                Priority::Resolution,
                Counters {
                    frames: t * 15,
                    ..Default::default()
                },
                true,
            );
            assert_eq!(mode.height, 2160);
        }
        assert_eq!(mode.fps, 15);
    }

    #[test]
    fn fallback_to_sdr_uses_the_negotiated_budget_without_losing_hdr_preference() {
        use crate::video::{Color, negotiation::Caps};
        let base = Offer {
            color: Color::Hdr10,
            ..offer()
        };
        let encoder = Caps {
            rates: [31; 8],
            ..Default::default()
        };
        let viewer = Caps {
            rates: [0, 31, 0, 31, 0, 31, 0, 31],
            ..Default::default()
        };
        let start = Instant::now();
        let mut control = Adaptation::default();
        let mut actual = base.select(encoder, &[viewer]).unwrap();
        for sec in 0..=20 {
            let counters = Counters {
                frames: sec * 60,
                rate: crate::metrics::RateStatus {
                    target: if sec <= 4 { 12_000 } else { 17_000 },
                    limit: 20_000,
                    floor: guide(actual).1,
                    ..Default::default()
                },
                ..Default::default()
            };
            let next = control.update(
                start + Duration::from_secs(sec),
                base,
                Some(actual),
                Priority::Fixed,
                counters,
                false,
            );
            assert_eq!(next.color, Color::Hdr10);
            actual = next.select(encoder, &[viewer]).unwrap();
            if sec == 4 {
                assert_eq!(actual.fps, 45);
            }
        }
        assert_eq!((actual.color, actual.fps), (Color::Sdr8, 60));
    }

    #[test]
    fn policy_edits_and_mixed_recovery_keep_the_other_ceiling() {
        for gpu_first in [true, false] {
            let start = Instant::now();
            let mut mode = offer();
            let mut ctrl = Adaptation::default();
            for sec in 0..=12 {
                let mut c = Counters {
                    frames: sec * 60,
                    ..Default::default()
                };
                c.rate.limit = 25_000;
                c.rate.floor = guide(mode).1;
                c.rate.target = if gpu_first { 25_000 } else { 4000 };
                if sec >= 5 && gpu_first {
                    c.rate.mode = RateMode::Manual;
                }
                let priority = if sec >= 5 && !gpu_first {
                    Priority::Resolution
                } else {
                    Priority::Smooth
                };
                mode = ctrl.update(
                    start + Duration::from_secs(sec),
                    offer(),
                    Some(mode),
                    priority,
                    c,
                    gpu_first,
                );
                if sec >= 4 {
                    if gpu_first {
                        assert!(mode.height < 2160);
                    } else {
                        assert!(mode.fps < 60);
                    }
                }
            }
        }
        let mut ctrl = Adaptation::default();
        let mut mode = offer();
        let start = Instant::now();
        for sec in 0..=33 {
            let mut c = Counters {
                frames: sec * 60,
                ..Default::default()
            };
            c.rate.limit = 25_000;
            c.rate.target = if (5..=8).contains(&sec) { 4000 } else { 25_000 };
            c.rate.floor = guide(mode).1;
            mode = ctrl.update(
                start + Duration::from_secs(sec),
                offer(),
                Some(mode),
                Priority::Smooth,
                c,
                sec <= 4,
            );
            if sec == 8 {
                assert_eq!((mode.height, mode.fps), (1800, 45));
            }
            if sec == 16 {
                assert!(ctrl.gpu_recovering());
                assert_eq!((mode.height, mode.fps), (1800, 60));
            }
        }
        assert_eq!(mode, offer());
    }
}
