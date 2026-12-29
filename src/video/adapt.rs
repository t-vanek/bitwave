//! Temporary capture ceilings. Every size, including 1800p, is negotiated
//! as a normal offer so no participant needs to assume hardware support.
use super::{Duration, Instant, RATES, negotiation::Offer};
use crate::metrics::{Counters, Priority, Profile};

#[derive(Default)]
pub(crate) struct Adaptation {
    base: Option<(Offer, Priority)>,
    requested: Option<Offer>,
    sample: Option<(Instant, Counters)>,
    overload: Duration,
    healthy: Duration,
}

impl Adaptation {
    pub(crate) fn update(
        &mut self,
        now: Instant,
        base: Offer,
        agreed: Option<Offer>,
        priority: Priority,
        counters: Counters,
        pressure: bool,
    ) -> Offer {
        if self.base != Some((base, priority)) {
            *self = Self {
                base: Some((base, priority)),
                requested: Some(base),
                sample: Some((now, counters)),
                ..Self::default()
            };
            return base;
        }
        let current = self.requested.unwrap_or(base);
        let Some((previous, before)) = self.sample else {
            self.sample = Some((now, counters));
            return current;
        };
        let elapsed = now.saturating_duration_since(previous);
        if elapsed < Duration::from_millis(500) {
            return current;
        }
        self.sample = Some((now, counters));
        let active = counters.frames > before.frames || counters.skipped > before.skipped;
        if !active || elapsed > Duration::from_secs(2) || agreed.is_none() {
            // Neither idle time, negotiation nor sleep is evidence of spare capacity.
            self.overload = Duration::ZERO;
            self.healthy = Duration::ZERO;
            return current;
        }
        let actual = agreed.unwrap_or(current);
        let frames = counters.frames.saturating_sub(before.frames);
        let dropped = counters.skipped.saturating_sub(before.skipped);
        let budget = 1_000_000 / u64::from(actual.fps);
        let link = counters.link;
        let congested = pressure
            || link.busy
            || link.downstream
            || link.loss.is_some_and(|p| p >= 2.)
            || dropped >= 2 && dropped * 8 > frames
            || counters.latency_us > budget * 2;
        if congested {
            self.overload += elapsed;
            self.healthy = Duration::ZERO;
        } else {
            self.overload = Duration::ZERO;
            if dropped == 0 && counters.latency_us <= budget && link.loss.is_none_or(|p| p < 0.75) {
                self.healthy += elapsed;
            } else {
                self.healthy = Duration::ZERO;
            }
        }

        let threshold = if priority == Priority::Smooth { 4 } else { 6 };
        let mut next = current;
        if priority != Priority::Fixed && self.overload >= Duration::from_secs(threshold) {
            // Step down from the actual agreed mode, not an unsupported preference.
            let lower = [2160, 1800, 1440, 1080]
                .into_iter()
                .find(|&h| h < actual.height);
            if priority == Priority::Smooth
                && let Some(height) = lower
            {
                next.height = height;
            } else if let Some(&fps) = RATES.iter().rev().find(|&&r| r < actual.fps) {
                next.fps = fps;
                if priority == Priority::Smooth {
                    next.height = actual.height;
                }
            }
        } else if self.healthy >= Duration::from_secs(25) {
            if current.fps < base.fps {
                next.fps = RATES
                    .iter()
                    .copied()
                    .find(|&r| r > current.fps)
                    .unwrap_or(base.fps);
            } else if current.height < base.height {
                next.height = [1440, 1800, 2160]
                    .into_iter()
                    .find(|&h| h > current.height && h < base.height)
                    .unwrap_or(base.height);
            }
        }
        if next != current {
            self.overload = Duration::ZERO;
            self.healthy = Duration::ZERO;
            self.requested = Some(next);
        }
        next
    }

    pub(crate) fn preview_period(&self, profile: Profile, pressure: bool) -> Duration {
        let ms = if pressure {
            500
        } else if !self.overload.is_zero()
            || self
                .base
                .is_some_and(|(base, _)| self.requested != Some(base))
        {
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
                counters.link.downstream = true;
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
}
