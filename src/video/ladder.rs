//! A single optional economy rendition at a mutually supported size and FPS.
//! Submit after the main job. Drain in lockstep, with a hard timeout on
//! the secondary so a weak GPU never strands the main reference chain.
use super::{Compressor, Duration, Instant, Pixels, Quality, Rc};
use crate::metrics::{Metrics, RateMode};

const COOLDOWN: Duration = Duration::from_secs(15);

#[derive(Default)]
pub(crate) struct Ladder {
    low: Option<Compressor>,
    ready: Option<Vec<u8>>,
    retry: Option<Instant>,
    metrics: Metrics,
}
fn target(main: Quality, requested: u32) -> Option<Quality> {
    (main.mode() != RateMode::Manual && main.kbps >= 1500 && requested >= 500).then(|| Quality {
        kbps: requested.min(main.kbps / 2),
        ..main
    })
}
impl Ladder {
    fn fail(&mut self) {
        self.reset();
        self.retry = Some(Instant::now() + COOLDOWN);
    }
    fn timeout(&mut self, now: Instant) {
        // Drop the late reference chain immediately. Allow one restart
        // at the next common keyframe, then back off on repeated stalls.
        self.reset();
        self.retry = Some(match self.retry {
            Some(last) if now < last + COOLDOWN => now + COOLDOWN,
            _ => now,
        });
    }
    pub fn reset(&mut self) {
        self.low = None;
        self.ready = None;
    }
    pub fn active(&self) -> bool {
        self.low.is_some()
    }
    pub fn submit(&mut self, raw: Option<Rc<Pixels>>, main: Quality, key: bool, requested: u32) {
        // A missing second conversion must never silently become a full
        // resolution second encode. Resume at the next common keyframe.
        let Some(raw) = raw else {
            self.reset();
            return;
        };
        let main = Quality {
            height: raw.height,
            ..main
        };
        if key {
            let Some(q) = target(main, requested) else {
                self.reset();
                return;
            };
            let [used, budget, tight, ..] = crate::av1::memory();
            if tight != 0
                || budget.saturating_sub(used) < 1024 * 1024 * 1024
                || u64::from(raw.width) * u64::from(raw.height) > 3840 * 2160
                || self.retry.is_some_and(|t| t > Instant::now())
            {
                self.reset();
                return;
            }
            if self.low.as_ref().is_none_or(|low| low.format_changed(q)) {
                self.reset();
                self.low = Compressor::new(q).ok();
            }
            if let Some(low) = &mut self.low {
                low.quality = q;
            }
        }
        let Some(low) = &mut self.low else { return };
        // Never feed an alternate size between common keyframes.
        if low.format_changed(main) || main.mode() == RateMode::Manual {
            self.reset();
            return;
        }
        if crate::av1::memory_pressure() || !matches!(low.submit(raw, key, "AV1"), Ok(true)) {
            self.fail();
        }
    }
    pub fn pending(&mut self) -> bool {
        if self.ready.is_some() {
            return false;
        }
        let Some(low) = &mut self.low else {
            return false;
        };
        if !low.active() {
            return false;
        }
        match low.poll(&self.metrics) {
            Ok(Some((data, _))) if !data.is_empty() => self.ready = Some(data),
            Ok(None) => {
                if low
                    .jobs
                    .front()
                    .is_some_and(|p| p.submitted.elapsed() >= low.quality.period() * 2)
                {
                    self.timeout(Instant::now());
                } else if low.arm().is_ok() {
                    return true;
                } else {
                    self.fail();
                }
            }
            _ => self.fail(),
        }
        false
    }
    pub fn take(&mut self, main: &[u8]) -> Option<Vec<u8>> {
        let mut low = self.ready.take()?;
        // Never allow two different reference boundaries to diverge.
        if main.len() < 10 || low.len() < 10 || low[4] != main[4] {
            self.fail();
            return None;
        }
        low[..4].copy_from_slice(&main[..4]);
        Some(low)
    }
}
#[test]
fn secondary_timeout_allows_one_keyframe_retry_then_backs_off() {
    let now = Instant::now();
    let mut ladder = Ladder {
        low: Some(Compressor::new(Quality::default()).unwrap()),
        ready: Some(vec![1]),
        ..Default::default()
    };
    ladder.timeout(now);
    assert!(!ladder.active() && ladder.ready.is_none());
    assert_eq!(ladder.retry, Some(now));
    let next = now + Duration::from_secs(1);
    ladder.timeout(next);
    assert_eq!(ladder.retry, Some(next + COOLDOWN));
    let recovered = next + 2 * COOLDOWN;
    ladder.timeout(recovered);
    assert_eq!(ladder.retry, Some(recovered));
}
#[test]
fn missed_conversion_does_not_trigger_a_hardware_cooldown() {
    let q = Quality {
        height: 1080,
        kbps: 750,
        ..Default::default()
    };
    let mut l = Ladder {
        low: Some(Compressor::new(q).unwrap()),
        ..Default::default()
    };
    assert!(l.active());
    l.submit(None, q, false, 750);
    assert!(!l.active() && l.retry.is_none());
}
#[test]
fn secondary_budget_respects_manual_and_does_not_change_the_format() {
    let q = Quality {
        kbps: 20000,
        ..Default::default()
    };
    assert_eq!(target(q, 18000), Some(Quality { kbps: 10000, ..q }));
    assert_eq!(target(q, 0), None);
    assert_eq!(
        target(
            Quality {
                adaptive: false,
                ..q
            },
            2000
        ),
        None
    );
}
#[test]
fn only_aligned_reference_chains_may_be_paired() {
    let mut l = Ladder::default();
    let mut data = vec![0u8; 10];
    l.ready = Some(data.clone());
    data[3] = 37;
    assert_eq!(l.take(&data), Some(data.clone()));
    l.ready = Some(data.clone());
    data[4] = 1;
    assert_eq!(l.take(&data), None);
    assert!(l.retry.is_some());
}
