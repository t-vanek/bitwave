//! Probe the actual padded sizes, not a single "AV1 supported" bit.
//! A mask bit identifies an FPS from RATES for one size and color.
use super::{BOUNDS, Color, MIN_FRAME, MIN_HEIGHT, Quality, RATES, fit, valid_frame};
use crate::{av1, room::Id};
use serde::{Deserialize, Serialize};
use std::sync::{
    Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub native: (u32, u32),
    pub height: u32,
    pub fps: u32,
    pub color: Color,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caps {
    pub rates: [u8; 8],
    pub hdr_display: bool,
    pub tone_map: bool,
}
impl Offer {
    pub fn new(native: (u32, u32), q: Quality) -> Self {
        Self {
            native,
            height: q.height.min(native.1) & !1,
            fps: q.fps,
            color: q.color,
        }
    }
    // Only the sender knows whether WGC is capturing a monitor or a window.
    // Keep the wire format unchanged, including the order of the capability bits.
    pub fn for_source(native: (u32, u32), q: Quality, window: bool) -> Result<Self, &'static str> {
        if !window && native.1 < MIN_HEIGHT {
            return Err("Monitor musí mít výšku alespoň 1080 px.");
        }
        let offer = Self::new(native, q);
        if offer.valid() {
            Ok(offer)
        } else if native.1 < MIN_FRAME || offer.dimensions().0 < MIN_FRAME {
            Err("Zdroj je příliš malý. Zvětši ho.")
        } else {
            Err("Zmenši zdroj nebo sniž rozlišení výstupu.")
        }
    }
    pub fn dimensions(self) -> (u32, u32) {
        fit(self.native.0, self.native.1, self.height)
    }
    pub fn valid(self) -> bool {
        let (w, h) = self.native;
        (MIN_FRAME..=16384).contains(&w)
            && (MIN_FRAME..=16384).contains(&h)
            && (MIN_HEIGHT.min(h & !1)..=BOUNDS.1).contains(&self.height)
            && self.height <= h
            && self.height.is_multiple_of(2)
            && RATES.contains(&self.fps)
            && valid_frame(self.dimensions().0, self.height)
    }
    fn choices(self) -> impl Iterator<Item = (usize, Self)> {
        [self.height, 2160, 1440, MIN_HEIGHT]
            .into_iter()
            .enumerate()
            .filter(move |(i, h)| *i == 0 || *h < self.height)
            .flat_map(move |(i, height)| {
                [self.color, Color::Sdr8]
                    .into_iter()
                    .enumerate()
                    .filter(move |(j, _)| *j == 0 || self.color != Color::Sdr8)
                    .map(move |(j, color)| {
                        (
                            2 * i + j,
                            Self {
                                height,
                                color,
                                ..self
                            },
                        )
                    })
            })
    }
    pub fn probe(self, encode: bool) -> Caps {
        let mut caps = Caps::default();
        if !self.valid() {
            return caps;
        }
        // Hold the adapter across all the probes on a headless client.
        let _keep = av1::Codec::decoder();
        caps.hdr_display = !encode && self.color == Color::Hdr10 && av1::hdr_active();
        caps.tone_map = !encode;
        for (i, s) in self.choices() {
            let (w, h) = s.dimensions();
            if valid_frame(w, h) {
                caps.rates[i] = av1::rates(w, h, s.color, encode);
            }
        }
        caps
    }
    pub fn legacy(self) -> Caps {
        let mut caps = Caps::default();
        for (i, s) in self.choices() {
            if s.height == MIN_HEIGHT && s.color == Color::Sdr8 {
                caps.rates[i] = 0b111;
            }
        }
        caps
    }
    pub fn select(self, encoder: Caps, viewers: &[Caps]) -> Option<Self> {
        // Respect the user's resolution limit, then color, then frame rate.
        for (i, s) in self.choices() {
            let mask = viewers.iter().fold(encoder.rates[i], |m, c| {
                if s.color == Color::Hdr10 && !c.hdr_display && !c.tone_map {
                    0
                } else {
                    m & c.rates[i]
                }
            });
            for (j, &fps) in RATES.iter().enumerate().rev() {
                if fps <= self.fps && mask & (1 << j) != 0 {
                    return Some(Self { fps, ..s });
                }
            }
        }
        None
    }
    pub fn apply(self, mut q: Quality) -> Quality {
        q.height = self.height;
        q.color = self.color;
        q.fps = self.fps;
        q
    }
}
#[derive(Default)]
struct State {
    generation: u64,
    desired: Option<Offer>,
    // None = pending, Some(None) = no common mode.
    agreed: Option<Option<Offer>>,
}
#[derive(Default)]
pub struct Shared {
    state: Mutex<State>,
    ready: Condvar,
    force: AtomicBool,
    suspended: AtomicBool,
    repair: Mutex<Option<Id>>,
}
impl Shared {
    pub fn clear(&self) {
        self.suspended.store(false, Ordering::Release);
        self.invalidate_adapter();
    }
    pub fn invalidate_adapter(&self) {
        let mut s = self.state.lock().unwrap();
        *s = State {
            generation: s.generation.wrapping_add(1),
            ..Default::default()
        };
        self.force.store(false, Ordering::Release);
        self.ready.notify_all();
    }
    pub fn desired(&self) -> Option<Offer> {
        self.state.lock().unwrap().desired
    }
    pub fn applied(&self) -> Option<Option<Offer>> {
        self.state.lock().unwrap().agreed
    }
    // A replacement adapter may support different formats even when the
    // window, offered resolution and complete list of viewers are identical.
    pub fn proposal(&self) -> Option<(u64, Offer)> {
        let s = self.state.lock().unwrap();
        Some((s.generation, s.desired?))
    }
    pub fn resolve(&self, generation: u64, offer: Offer, result: Option<Option<Offer>>) -> bool {
        let mut s = self.state.lock().unwrap();
        if s.generation != generation || s.desired != Some(offer) {
            return false;
        }
        s.agreed = result;
        self.ready.notify_all();
        true
    }
    pub fn negotiate(&self, offer: Offer) -> Option<Option<Offer>> {
        let mut s = self.state.lock().unwrap();
        if s.desired != Some(offer) {
            s.generation = s.generation.wrapping_add(1);
            s.desired = Some(offer);
            s.agreed = None;
        }
        let generation = s.generation;
        // Keep the first WGC frame of a static window while peers respond.
        if s.agreed.is_none() {
            s = self
                .ready
                .wait_timeout_while(s, Duration::from_secs(3), |v| {
                    v.generation == generation && v.agreed.is_none()
                })
                .unwrap()
                .0;
        }
        if generation != s.generation {
            return None;
        }
        s.agreed
    }
    pub fn request_repair(&self, id: Id) {
        *self.repair.lock().unwrap() = Some(id);
    }
    pub fn take_repair(&self) -> Option<Id> {
        self.repair.lock().unwrap().take()
    }
    pub fn suspend(&self) {
        self.suspended.store(true, Ordering::Release);
    }
    pub fn suspended(&self) -> bool {
        self.suspended.load(Ordering::Acquire)
    }
    pub fn resume(&self) {
        self.force_key();
        self.suspended.store(false, Ordering::Release);
    }
    pub fn force_key(&self) {
        self.force.store(true, Ordering::Release);
    }
    pub fn take_key(&self) -> bool {
        self.force.swap(false, Ordering::AcqRel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identical_offer_after_device_loss_rejects_the_old_gpu_survey() {
        let shared = Shared::default();
        let offer = Offer::new((3840, 2160), Quality::default());
        let mut last = None;
        for _ in 0..2 {
            std::thread::scope(|scope| {
                let waiter = scope.spawn(|| shared.negotiate(offer));
                let deadline = std::time::Instant::now() + Duration::from_secs(2);
                let current = loop {
                    if let Some((id, _)) = shared.proposal() {
                        break id;
                    }
                    assert!(std::time::Instant::now() < deadline);
                    std::thread::yield_now();
                };
                if let Some(stale) = last {
                    assert_ne!(stale, current);
                    assert!(!shared.resolve(stale, offer, Some(None)));
                    assert!(shared.applied().is_none());
                }
                assert!(shared.resolve(current, offer, Some(Some(offer))));
                assert_eq!(waiter.join().unwrap(), Some(Some(offer)));
                last = Some(current);
            });
            shared.suspend();
            shared.invalidate_adapter();
            assert!(shared.suspended());
            assert!(shared.proposal().is_none());
            shared.resume();
        }
    }

    #[test]
    fn window_changes_size_without_changing_the_preference() {
        let q = Quality {
            height: 1440,
            color: Color::Hdr10,
            ..Default::default()
        };
        let caps = Caps {
            rates: [31; 8],
            tone_map: true,
            ..Default::default()
        };
        let mut encoder = super::super::Compressor::new(q).unwrap();
        for (native, expected) in [
            ((3840, 2160), (2560, 1440)),
            ((1920, 1080), (1920, 1080)),
            ((1280, 720), (1280, 720)),
            ((1001, 701), (1000, 700)),
            ((640, 700), (640, 700)),
            ((1090, 1079), (1088, 1078)),
            ((1920, 1080), (1920, 1080)),
            ((3840, 2160), (2560, 1440)),
        ] {
            let offer = Offer::for_source(native, q, true).unwrap();
            let mode = offer.select(caps, &[caps]).unwrap();
            assert_eq!(mode.dimensions(), expected);
            assert_eq!((mode.color, mode.fps), (q.color, q.fps));
            assert!(encoder.reconfigure(mode.apply(q)).unwrap());
            assert_eq!(encoder.quality.height, expected.1);
            if native.1 < MIN_HEIGHT {
                assert!(Offer::for_source(native, q, false).is_err());
                assert!(mode.apply(q).validate().is_err());
                assert!(offer.select(caps, &[offer.legacy()]).is_none());
                assert!(
                    offer
                        .choices()
                        .all(|(_, choice)| choice.height == expected.1)
                );
            }
        }
        assert_eq!(q.height, 1440);
    }

    #[test]
    fn small_source_exception_does_not_relax_other_offer_bounds() {
        let q = Quality::default();
        for dims in [(0, 0), (15, 720), (640, 15), (16385, 2000), (8194, 720)] {
            assert!(Offer::for_source(dims, q, true).is_err());
        }
        let window = Offer::for_source((1281, 721), q, true).unwrap();
        assert_eq!(window.dimensions(), (1280, 720));
        for height in [0, 718, 719, 721, 722, 1080] {
            assert!(!Offer { height, ..window }.valid());
        }
        assert!(
            !Offer {
                native: (1920, 1080),
                ..window
            }
            .valid()
        );
        assert!(!Offer { fps: 0, ..window }.valid());
        assert!(
            !Offer {
                native: (8192, 8192),
                height: 8192,
                ..window
            }
            .valid()
        );
    }

    #[test]
    fn intersect_exact_formats_and_rates() {
        let o = Offer::new(
            (3840, 2160),
            Quality {
                height: 2160,
                color: Color::Hdr10,
                ..Quality::default()
            },
        );
        let all = Caps {
            rates: [31; 8],
            tone_map: true,
            ..Default::default()
        };
        let mut v = all;
        v.rates[0] = 7;
        assert_eq!(o.select(all, &[all, v]).unwrap().fps, 30);
        v.tone_map = false;
        assert_eq!(o.select(all, &[v]).unwrap().color, Color::Sdr8);
        v.rates = [0; 8];
        v.rates[5] = 3;
        let mode = o.select(all, &[v]).unwrap();
        assert_eq!((mode.height, mode.fps, mode.color), (1440, 24, Color::Sdr8));
        assert_eq!(o.select(all, &[o.legacy()]).unwrap().height, 1080);
        assert!(o.select(all, &[Caps::default()]).is_none());
    }
}
