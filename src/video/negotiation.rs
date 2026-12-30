//! Probe the actual padded sizes, not a single "AV1 supported" bit.
//! A mask bit identifies an FPS from RATES for one size and color.
use super::{BOUNDS, Color, MIN_FRAME, MIN_HEIGHT, Quality, RATES, fit, valid_frame};
use crate::{av1, room::Id, video::VideoCodec};
use serde::{Deserialize, Serialize};
use std::sync::{
    Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    // Keep postcard's legacy AV1 layout. New peers transport codec preferences
    // and confirmations in the authenticated optional control-message tail.
    #[serde(skip)]
    pub codec: VideoCodec,
    pub native: (u32, u32),
    pub height: u32,
    pub fps: u32,
    pub color: Color,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caps {
    #[serde(skip)]
    pub additional: Option<(VideoCodec, [u8; 8])>,
    pub rates: [u8; 8],
    pub hdr_display: bool,
    pub tone_map: bool,
}

// Probing the encoder opens a hardware session per size, colour and FPS.
// Reuse a successful local result for the same offer and adapter binding.
// A new survey still asks every viewer, including its current HDR state.
#[derive(Clone, Copy)]
struct LocalRates {
    epoch: u64,
    offer: Offer,
    caps: Caps,
}

impl LocalRates {
    fn matches(self, epoch: u64, offer: Offer) -> bool {
        self.epoch == epoch && self.offer == offer
    }
}
impl Offer {
    pub fn new(native: (u32, u32), mut q: Quality) -> Self {
        if q.encoder == super::EncoderChoice::Cpu && q.encoder.supports(q.codec) {
            q.height = q.height.min(1080);
            q.fps = q.fps.min(30);
            q.color = Color::Sdr8;
        }
        Self {
            codec: q.codec,
            native,
            height: q.height.min(native.1) & !1,
            fps: q.fps,
            // H.264 uses SDR8. Keep the saved 10-bit preference in Quality,
            // but never propose HDR or silently enable it on an AV1 fallback.
            color: if q.codec.supports(q.color) {
                q.color
            } else {
                Color::Sdr8
            },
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
    pub(crate) fn choices(self) -> impl Iterator<Item = (usize, Self)> {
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
        if !self.valid() || av1::device_lost() {
            return Caps::default();
        }
        if !encode {
            return Caps {
                hdr_display: self.color == Color::Hdr10 && av1::hdr_active(),
                tone_map: true,
                ..self.probe_rates(false)
            };
        }
        static ENCODER: Mutex<Option<LocalRates>> = Mutex::new(None);
        let epoch = av1::adapter_epoch();
        if let Some(hit) = ENCODER
            .lock()
            .unwrap()
            .filter(|entry| entry.matches(epoch, self))
        {
            return hit.caps;
        }
        let caps = self.probe_rates(true);
        if self.select(caps, &[]) == Some(self)
            && epoch == av1::adapter_epoch()
            && !av1::device_lost()
        {
            *ENCODER.lock().unwrap() = Some(LocalRates {
                epoch,
                offer: self,
                caps,
            });
        }
        caps
    }
    fn probe_rates(self, encode: bool) -> Caps {
        let mut caps = Caps::default();
        // Hold the adapter across all the probes on a headless client.
        let _keep = av1::Codec::decoder();
        if self.codec != VideoCodec::Av1 {
            caps.additional = Some((self.codec, [0; 8]));
        }
        for (i, s) in self.choices() {
            let (w, h) = s.dimensions();
            if valid_frame(w, h) {
                caps.rates[i] = av1::effective_rates(w, h, s.color, encode);
                if let Some((kind, extra)) = &mut caps.additional {
                    extra[i] = av1::codec_rates(*kind, w, h, s.color, encode);
                }
            }
        }
        caps
    }
    pub fn legacy(self) -> Caps {
        let mut caps = Caps::default();
        for (i, s) in self.choices() {
            // Legacy viewers never advertised support for small windows.
            if s.height == MIN_HEIGHT && s.color == Color::Sdr8 {
                caps.rates[i] = 0b111;
            }
        }
        caps
    }
    pub fn common(self, encoder: Caps, viewers: &[Caps]) -> Caps {
        let mut common = encoder;
        common.additional = common
            .additional
            .filter(|(c, _)| *c == self.codec && *c != VideoCodec::Av1);
        for (i, s) in self.choices() {
            for c in viewers {
                if let Some((kind, extra)) = &mut common.additional {
                    extra[i] &= c
                        .additional
                        .filter(|(k, _)| k == kind)
                        .map_or(0, |(_, r)| r[i]);
                    if s.color == Color::Hdr10 && !c.hdr_display && !c.tone_map {
                        extra[i] = 0;
                    }
                }
                if s.color == Color::Hdr10 && !c.hdr_display && !c.tone_map {
                    common.rates[i] = 0;
                } else {
                    common.rates[i] &= c.rates[i];
                }
            }
        }
        common
    }
    // A cached mask is indexed by the original offer's choices. Never
    // assume support for an unprobed intermediate size such as 1800p.
    pub fn project(self, probed: Offer, caps: Caps) -> Option<Self> {
        // SDR is explicitly probed as a fallback in every HDR survey.
        if probed.codec != self.codec
            || probed.native != self.native
            || (probed.color != self.color && self.color != Color::Sdr8)
        {
            return None;
        }
        let mut remapped = Caps {
            additional: caps.additional.map(|(kind, _)| (kind, [0; 8])),
            ..Default::default()
        };
        for (i, f) in self.choices() {
            let j = probed
                .choices()
                .find(|(_, old)| old.height == f.height && old.color == f.color)?
                .0;
            remapped.rates[i] = caps.rates[j];
            if let (Some((_, src)), Some((_, dst))) = (caps.additional, &mut remapped.additional) {
                dst[i] = src[j];
            }
        }
        self.select(remapped, &[])
    }
    pub fn select(self, encoder: Caps, viewers: &[Caps]) -> Option<Self> {
        // Respect the user's resolution limit, then color, then frame rate.
        let common = self.common(encoder, viewers);
        if let Some((kind, rates)) = common.additional
            && let Some(chosen) = self.best(kind, rates)
        {
            return Some(chosen);
        }
        self.best(VideoCodec::Av1, common.rates)
    }
    fn best(self, codec: VideoCodec, rates: [u8; 8]) -> Option<Self> {
        for (i, s) in self.choices() {
            if !codec.supports(s.color) {
                continue;
            }
            let mask = rates[i];
            for (j, &fps) in RATES.iter().enumerate().rev() {
                if fps <= self.fps && mask & (1 << j) != 0 {
                    return Some(Self { fps, codec, ..s });
                }
            }
        }
        None
    }
    pub fn apply(self, mut q: Quality) -> Quality {
        q.codec = self.codec;
        q.height = self.height;
        q.color = self.color;
        q.fps = self.fps;
        q
    }
}
#[derive(Default)]
struct State {
    failed_codec: Option<VideoCodec>,
    generation: u64,
    desired: Option<Offer>,
    // None = pending, Some(None) = no common mode.
    agreed: Option<Option<Offer>>,
    forecast: Option<(Offer, Caps)>,
}
#[derive(Default)]
pub struct Shared {
    pub(crate) changed: tokio::sync::Notify,
    pub(crate) encoding_economy: AtomicBool,
    critical: Mutex<Option<(std::time::Instant, u32)>>,
    economy: Mutex<Option<(std::time::Instant, u32)>>,
    state: Mutex<State>,
    ready: Condvar,
    force: AtomicBool,
    suspended: AtomicBool,
    repair: Mutex<Option<Id>>,
    backpressure: Mutex<Option<std::time::Instant>>,
}
impl Shared {
    pub fn warn_congestion(&self, kbps: u32) {
        *self.critical.lock().unwrap() = Some((std::time::Instant::now(), kbps));
    }
    pub fn emergency(&self) -> Option<u32> {
        self.critical
            .lock()
            .unwrap()
            .filter(|(at, _)| at.elapsed() < Duration::from_millis(500))
            .map(|(_, k)| k)
    }
    pub fn request_economy(&self, kbps: u32) {
        *self.economy.lock().unwrap() = (kbps > 0).then(|| (std::time::Instant::now(), kbps));
    }
    pub fn economy(&self) -> u32 {
        self.economy
            .lock()
            .unwrap()
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(3))
            .map_or(0, |(_, k)| k)
    }
    pub fn set_backpressure(&self, blocked: bool) {
        *self.backpressure.lock().unwrap() = blocked.then(std::time::Instant::now);
    }
    pub fn paced(&self) -> bool {
        self.backpressure
            .lock()
            .unwrap()
            .is_some_and(|t| t.elapsed() < Duration::from_millis(80))
    }
    pub fn clear(&self) {
        self.set_backpressure(false);
        self.request_economy(0);
        self.encoding_economy.store(false, Ordering::Relaxed);
        *self.critical.lock().unwrap() = None;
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
    pub fn agreed_for(&self, generation: u64) -> Option<Offer> {
        let s = self.state.lock().unwrap();
        if s.generation != generation {
            return None;
        }
        s.agreed.flatten()
    }
    // A replacement adapter may support different formats even when the
    // window, offered resolution and complete list of viewers are identical.
    pub fn proposal(&self) -> Option<(u64, Offer)> {
        let s = self.state.lock().unwrap();
        Some((s.generation, s.desired?))
    }
    pub fn resolve(&self, generation: u64, offer: Offer, result: Option<Option<Offer>>) -> bool {
        self.resolve_modes(generation, offer, result, None)
    }
    pub fn forecast(&self, candidate: Offer) -> Option<Offer> {
        let s = self.state.lock().unwrap();
        let (basis, caps) = s.forecast?;
        let candidate = if s.failed_codec == Some(candidate.codec) {
            Offer {
                codec: VideoCodec::Av1,
                ..candidate
            }
        } else {
            candidate
        };
        // A lower rendition of an agreed AV1 fallback is also AV1.
        // Reuse only the AV1 masks, never a preferred codec's rates.
        if candidate.codec == VideoCodec::Av1
            && s.agreed
                .flatten()
                .is_some_and(|o| o.codec == VideoCodec::Av1)
        {
            candidate.project(
                Offer {
                    codec: VideoCodec::Av1,
                    ..basis
                },
                Caps {
                    additional: None,
                    ..caps
                },
            )
        } else {
            candidate.project(basis, caps)
        }
    }
    // Called by the encoder worker. Re-propose immediately even if Windows
    // has stopped supplying new frames for a static desktop.
    pub fn fallback_to_av1(&self, failed: Quality) -> bool {
        let mut s = self.state.lock().unwrap();
        let (Some(mut desired), Some(active)) = (s.desired, s.agreed.flatten()) else {
            return false;
        };
        if failed.codec == VideoCodec::Av1
            || desired.codec != failed.codec
            || (active.codec, active.height, active.color, active.fps)
                != (failed.codec, failed.height, failed.color, failed.fps)
        {
            return false;
        }
        desired.codec = VideoCodec::Av1;
        s.failed_codec = Some(failed.codec);
        s.desired = Some(desired);
        s.generation = s.generation.wrapping_add(1);
        s.agreed = None;
        s.forecast = None;
        self.ready.notify_all();
        self.changed.notify_one();
        true
    }
    pub fn resolve_modes(
        &self,
        generation: u64,
        offer: Offer,
        result: Option<Option<Offer>>,
        forecast: Option<(Offer, Caps)>,
    ) -> bool {
        let mut s = self.state.lock().unwrap();
        if s.generation != generation || s.desired != Some(offer) {
            return false;
        }
        s.agreed = result;
        s.forecast = forecast;
        self.ready.notify_all();
        true
    }
    pub fn negotiate(&self, mut offer: Offer) -> Option<Option<Offer>> {
        let mut s = self.state.lock().unwrap();
        if s.failed_codec == Some(offer.codec) {
            offer.codec = VideoCodec::Av1;
        } else {
            s.failed_codec = None;
        }
        if s.desired != Some(offer) {
            s.generation = s.generation.wrapping_add(1);
            s.desired = Some(offer);
            // Wake the mesh immediately without counting another pacing tick.
            self.changed.notify_one();
            s.agreed = None;
            s.forecast = None;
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
    fn local_rates_require_the_same_adapter_and_offer() {
        let offer = Offer::new((3840, 2160), Quality::default());
        let rates = LocalRates {
            epoch: 7,
            offer,
            caps: Caps::default(),
        };
        assert!(rates.matches(7, offer));
        assert!(!rates.matches(8, offer));
        assert!(!rates.matches(
            7,
            Offer {
                native: (3200, 2160),
                ..offer
            }
        ));
        assert!(!rates.matches(
            7,
            Offer {
                color: Color::Hdr10,
                ..offer
            }
        ));
        assert!(!rates.matches(
            7,
            Offer {
                codec: VideoCodec::H264,
                ..offer
            }
        ));
    }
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
    fn codec_failure_reproposes_av1_and_rejects_stale_results() {
        let shared = Shared::default();
        let pref = Quality {
            codec: VideoCodec::Hevc,
            height: 2160,
            color: Color::Hdr10,
            ..Default::default()
        };
        let original = Offer::new((3840, 2160), pref);
        let active = Offer {
            height: 1080,
            fps: 30,
            color: Color::Sdr8,
            ..original
        };
        {
            let mut s = shared.state.lock().unwrap();
            s.desired = Some(original);
            s.agreed = Some(Some(active));
        }
        assert!(!shared.fallback_to_av1(pref));
        assert!(shared.fallback_to_av1(active.apply(pref)));
        assert!(!shared.resolve(0, original, Some(Some(active))));
        let (generation, offer) = shared.proposal().unwrap();
        assert_eq!(
            offer,
            Offer {
                codec: VideoCodec::Av1,
                ..original
            }
        );
        assert_eq!(shared.applied(), None);
        let av1 = Offer {
            codec: VideoCodec::Av1,
            ..active
        };
        let caps = Caps {
            rates: [7; 8],
            ..Default::default()
        };
        assert!(shared.resolve_modes(generation, offer, Some(Some(av1)), Some((offer, caps))));
        assert_eq!(shared.agreed_for(0), None);
        assert_eq!(shared.agreed_for(generation), Some(av1));
        assert_eq!(shared.negotiate(original), Some(Some(av1)));
        assert_eq!(shared.forecast(active), Some(av1));
        assert!(!shared.fallback_to_av1(av1.apply(pref)));
        shared.clear();
        assert!(shared.state.lock().unwrap().failed_codec.is_none());
    }

    #[test]
    fn codec_avc_small_window_requires_confirmation_and_keeps_sdr() {
        let q = Quality {
            codec: VideoCodec::H264,
            color: Color::Hdr10,
            ..Default::default()
        };
        let offer = Offer::new((1000, 700), q);
        assert_eq!(offer.color, Color::Sdr8);
        assert_eq!(q.color, Color::Hdr10);
        let caps = Caps {
            rates: [31; 8],
            additional: Some((q.codec, [31; 8])),
            ..Default::default()
        };
        assert!(offer.select(caps, &[offer.legacy()]).is_none());
        let av1_only = Caps {
            additional: None,
            ..caps
        };
        let chosen = offer.select(caps, &[av1_only]).unwrap();
        assert_eq!(
            (chosen.codec, chosen.color, chosen.fps, chosen.height),
            (VideoCodec::Av1, Color::Sdr8, q.fps, 700)
        );
    }

    #[test]
    fn codec_requires_matching_support_from_every_viewer() {
        let offer = Offer::new(
            (3840, 2160),
            Quality {
                codec: VideoCodec::Hevc,
                height: 2160,
                color: Color::Hdr10,
                ..Default::default()
            },
        );
        let original = Offer {
            codec: VideoCodec::Av1,
            ..offer
        };
        let all = Caps {
            rates: [31; 8],
            additional: Some((VideoCodec::Hevc, [31; 8])),
            tone_map: true,
            ..Default::default()
        };
        let legacy = Caps {
            additional: None,
            ..all
        };
        assert_eq!(
            postcard::to_allocvec(&offer).unwrap(),
            postcard::to_allocvec(&original).unwrap()
        );
        assert_eq!(
            postcard::to_allocvec(&all).unwrap(),
            postcard::to_allocvec(&legacy).unwrap()
        );
        assert_eq!(offer.select(all, &[all, all]), Some(offer));
        assert_eq!(offer.select(all, &[all, legacy]), Some(original));
        assert_eq!(offer.select(legacy, &[all]), Some(original));
        for codec in [VideoCodec::Vp8, VideoCodec::Vp9] {
            let vpx = Offer { codec, ..offer };
            let caps = Caps {
                additional: Some((codec, [7; 8])),
                ..all
            };
            let chosen = vpx.select(caps, &[caps]).unwrap();
            assert_eq!(
                (chosen.codec, chosen.color, chosen.fps),
                (codec, Color::Sdr8, 30)
            );
            assert_eq!(vpx.select(caps, &[caps, legacy]), Some(original));
            assert_eq!(vpx.select(caps, &[all]), Some(original));
        }
        let avc = Offer {
            codec: VideoCodec::H264,
            ..offer
        };
        let support = Caps {
            additional: Some((VideoCodec::H264, [31; 8])),
            ..all
        };
        assert_eq!(
            avc.select(support, &[support]),
            Some(Offer {
                color: Color::Sdr8,
                ..avc
            })
        );
        assert_eq!(offer.select(all, &[support]), Some(original));
        assert!(offer.project(avc, support).is_none());
        assert_eq!(
            offer.select(all, &[offer.legacy()]).unwrap().codec,
            VideoCodec::Av1
        );
    }

    #[test]
    fn software_sender_or_viewer_limits_only_the_common_stream() {
        let offer = Offer::new(
            (3840, 2160),
            Quality {
                height: 2160,
                color: Color::Hdr10,
                fps: 60,
                ..Default::default()
            },
        );
        let hw = Caps {
            rates: [31; 8],
            tone_map: true,
            ..Default::default()
        };
        let mut cpu = Caps::default();
        cpu.rates[7] = 7;
        for selected in [offer.select(cpu, &[hw]), offer.select(hw, &[hw, cpu])] {
            let mode = selected.unwrap();
            assert_eq!(
                (mode.dimensions(), mode.color, mode.fps),
                ((1920, 1080), Color::Sdr8, 30)
            );
        }
        assert_eq!(offer.select(hw, &[hw]), Some(offer));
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
        let small = Offer {
            color: Color::Sdr8,
            height: 1080,
            ..o
        };
        assert_eq!(small.project(o, o.common(all, &[v])), Some(small));
        assert_eq!(small.project(o, Caps::default()), None);
        assert_eq!(o.project(small, all), None);
        v.rates = [0; 8];
        v.rates[5] = 3;
        let mode = o.select(all, &[v]).unwrap();
        assert_eq!((mode.height, mode.fps, mode.color), (1440, 24, Color::Sdr8));
        assert_eq!(o.select(all, &[o.legacy()]).unwrap().height, 1080);
        assert!(o.select(all, &[Caps::default()]).is_none());
    }
}
