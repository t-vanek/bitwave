//! Probe the actual padded sizes, not a single "AV1 supported" bit.
//! A mask bit identifies an FPS from RATES for one size and color.
use super::{Color, Quality, RATES, fit};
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
    pub fn valid(self) -> bool {
        (16..=16384).contains(&self.native.0)
            && (1080..=16384).contains(&self.native.1)
            && (1080..=8192).contains(&self.height)
            && self.height <= self.native.1
            && self.height.is_multiple_of(2)
            && RATES.contains(&self.fps)
    }
    fn choices(self) -> impl Iterator<Item = (usize, Self)> {
        [self.height, 2160, 1440, 1080]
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
            let (w, h) = fit(s.native.0, s.native.1, s.height);
            caps.rates[i] = av1::rates(w, h, s.color, encode);
        }
        caps
    }
    pub fn legacy(self) -> Caps {
        let mut caps = Caps::default();
        for (i, s) in self.choices() {
            if s.height == 1080 && s.color == Color::Sdr8 {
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
        *self.state.lock().unwrap() = State::default();
        self.force.store(false, Ordering::Release);
        self.suspended.store(false, Ordering::Release);
        self.ready.notify_all();
    }
    pub fn desired(&self) -> Option<Offer> {
        self.state.lock().unwrap().desired
    }
    pub fn applied(&self) -> Option<Option<Offer>> {
        self.state.lock().unwrap().agreed
    }
    pub fn resolve(&self, offer: Offer, result: Option<Option<Offer>>) {
        let mut s = self.state.lock().unwrap();
        if s.desired == Some(offer) {
            s.agreed = result;
            self.ready.notify_all();
        }
    }
    pub fn negotiate(&self, offer: Offer) -> Option<Option<Offer>> {
        let mut s = self.state.lock().unwrap();
        if s.desired != Some(offer) {
            s.desired = Some(offer);
            s.agreed = None;
        }
        // Keep the first WGC frame of a static window while peers respond.
        if s.agreed.is_none() {
            s = self
                .ready
                .wait_timeout_while(s, Duration::from_secs(3), |v| {
                    v.desired == Some(offer) && v.agreed.is_none()
                })
                .unwrap()
                .0;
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
