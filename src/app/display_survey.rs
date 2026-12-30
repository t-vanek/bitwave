//! A single-flight, read-only survey for the picker and both settings panels.
//! The network negotiator remains authoritative for the remote decoders.
use super::*;
use crate::{
    av1,
    display::{Display, Hdr, Limits},
    screen::Target,
    video::{
        self, Color, Quality, RATES, VideoCodec,
        negotiation::{Caps, Offer},
    },
};
use std::sync::{Arc, mpsc};

type Size = (u32, u32);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Source {
    pub target: Target,
    pub captured: Option<Size>,
}

#[derive(Default, Clone)]
pub(crate) struct Profile {
    adapter_epoch: u64,
    pub native: Option<Size>,
    pub window: bool,
    awaiting_size: bool,
    pub monitor: Option<Arc<Display>>,
    pub heights: Vec<u32>,
    gpu: Option<Arc<Matrix>>,
}

type RatesByHeight = Vec<(u32, [u8; 3])>;

struct Matrix {
    preferred: Option<(VideoCodec, RatesByHeight)>,
    sampled: Instant,
    rates: RatesByHeight,
    cpu: Vec<u32>,
}
impl Matrix {
    fn at(&self, height: u32) -> Option<[u8; 3]> {
        self.rates.iter().find(|r| r.0 == height).map(|r| r.1)
    }
    fn preferred_at(&self, height: u32) -> Option<[u8; 3]> {
        self.preferred
            .as_ref()?
            .1
            .iter()
            .find(|r| r.0 == height)
            .map(|r| r.1)
    }
    fn visible_mode(&self, height: u32) -> Option<(VideoCodec, [u8; 3])> {
        self.preferred_at(height)
            .filter(|m| *m != [0; 3])
            .map(|rates| (self.codec(), rates))
            .or_else(|| self.at(height).map(|rates| (VideoCodec::Av1, rates)))
    }
    fn visible(&self, height: u32) -> Option<[u8; 3]> {
        self.visible_mode(height).map(|(_, rates)| rates)
    }
    fn codec(&self) -> VideoCodec {
        self.preferred.as_ref().map_or(VideoCodec::Av1, |p| p.0)
    }
    fn probe(native: Size, mut heights: Vec<u32>, selected: u32, kind: VideoCodec) -> Self {
        // Include legacy heights and negotiation fallbacks even if a driver
        // does not expose them as desktop modes.
        heights.extend([selected, video::MIN_HEIGHT, 1440, 2160]);
        heights.sort_unstable();
        heights.dedup();
        let _keep = av1::Codec::decoder();
        let mut cpu = Vec::new();
        let mut preferred = (kind != VideoCodec::Av1).then(|| (kind, Vec::new()));
        let rates = heights
            .into_iter()
            .filter_map(|height| {
                let offer = Offer::new(
                    native,
                    Quality {
                        height,
                        ..Default::default()
                    },
                );
                if !offer.valid() || offer.height != height {
                    return None;
                }
                let (w, h) = offer.dimensions();
                if let Some((codec, rows)) = &mut preferred {
                    rows.push((
                        height,
                        [Color::Sdr8, Color::Sdr10, Color::Hdr10]
                            .map(|c| av1::codec_rates(*codec, w, h, c, true)),
                    ));
                }
                let mut masks =
                    [Color::Sdr8, Color::Sdr10, Color::Hdr10].map(|c| av1::rates(w, h, c, true));
                if masks[0] == 0 {
                    masks[0] = av1::cpu_rates(w, h, Color::Sdr8);
                    if masks[0] != 0 {
                        cpu.push(height);
                    }
                }
                Some((height, masks))
            })
            .collect();
        Self {
            preferred,
            sampled: Instant::now(),
            rates,
            cpu,
        }
    }
}
impl Profile {
    pub fn basic(native: Option<Size>, window: bool) -> Self {
        Self {
            adapter_epoch: av1::adapter_epoch(),
            native,
            window,
            awaiting_size: window && native.is_none(),
            heights: native.map(resolution::presets).unwrap_or_default(),
            ..Default::default()
        }
    }
    pub(crate) fn read(source: Source, q: Quality, previous: Self) -> Self {
        let window = source.target.is_window();
        let monitor = Display::read(source.target, !window).map(Arc::new);
        let native = if source.target == Target::Unavailable {
            monitor.as_ref().map(|m| m.current.size())
        } else {
            source.captured
        };
        let mut next = Self::basic(native, window);
        next.monitor = monitor;
        let Some(size) = native else { return next };
        if !window
            && let Some(m) = &next.monitor
            && m.current.size() == size
        {
            next.heights = resolution::monitor_steps(m);
        }
        let selected = q.height.min(size.1) & !1;
        if !av1::device_lost() {
            let reuse = previous.adapter_epoch == next.adapter_epoch
                && previous.native == next.native
                && previous.monitor == next.monitor;
            next.gpu = previous.gpu.filter(|m| {
                reuse
                    && m.codec() == q.codec
                    && m.sampled.elapsed() < Duration::from_secs(30)
                    && m.at(selected).is_some()
            });
            if next.gpu.is_none() && av1::bridge_loaded() {
                let matrix = Matrix::probe(size, next.heights.clone(), selected, q.codec);
                if next.adapter_epoch == av1::adapter_epoch() && !av1::device_lost() {
                    next.gpu = Some(Arc::new(matrix));
                }
            }
        }
        if let Some(matrix) = &next.gpu {
            let limits = next.limits();
            next.heights.retain(|&h| {
                matrix.visible(h).is_none_or(|rates| {
                    rates.iter().enumerate().any(|(i, &r)| {
                        (i != Color::Hdr10 as usize || limits.hdr_possible())
                            && RATES
                                .iter()
                                .enumerate()
                                .any(|(j, &fps)| limits.supports_rate(fps) && r & (1 << j) != 0)
                    })
                })
            });
        }
        next
    }

    pub fn limits(&self) -> Limits {
        self.monitor.as_ref().map(|d| d.limits).unwrap_or_default()
    }

    pub(crate) fn masks(&self, height: u32) -> Option<[u8; 3]> {
        self.gpu.as_ref()?.visible(height.min(self.native?.1) & !1)
    }
    #[allow(dead_code)] // Standalone diagnostics binary.
    pub(crate) fn mask_codec(&self, height: u32) -> Option<VideoCodec> {
        self.gpu
            .as_ref()?
            .visible_mode(height.min(self.native?.1) & !1)
            .map(|(codec, _)| codec)
    }
    pub(crate) fn encoder_failed(&self) -> bool {
        self.gpu.as_ref().is_some_and(|matrix| {
            !matrix.rates.is_empty()
                && matrix
                    .rates
                    .iter()
                    .all(|(h, _)| matrix.visible(*h) == Some([0; 3]))
        })
    }
    pub(crate) fn uses_cpu(&self, height: u32, color: Color) -> bool {
        color == Color::Sdr8 && self.gpu.as_ref().is_some_and(|m| m.cpu.contains(&height))
    }
    pub fn rate_ok(&self, height: u32, color: Color, fps: u32) -> bool {
        let c = self
            .limits()
            .apply(Quality {
                color,
                ..Default::default()
            })
            .color;
        self.limits().supports_rate(fps)
            && self.masks(height).is_none_or(|m| {
                RATES
                    .iter()
                    .enumerate()
                    .any(|(i, &r)| r == fps && m[c as usize] & (1 << i) != 0)
            })
    }
    pub fn color_ok(&self, height: u32, color: Color) -> bool {
        (color != Color::Hdr10 || self.limits().hdr_possible())
            && RATES.iter().any(|&r| self.rate_ok(height, color, r))
    }
    pub fn source_size(&self) -> Result<Size, &'static str> {
        self.native.ok_or(if self.awaiting_size {
            "Rozlišení zdroje zatím není k dispozici."
        } else {
            "Monitor nebo okno vybereš při zahájení sdílení."
        })
    }
    pub fn output(&self, q: Quality) -> Result<Offer, &'static str> {
        let size = self.source_size()?;
        let requested = Offer::for_source(size, self.limits().apply(q), self.window)?;
        if self.encoder_failed() {
            return Err(
                "Enkodér videa se nespustil v žádném z testovaných režimů. Spusť test GPU v diagnostice BitWave.",
            );
        }
        let Some(matrix) = &self.gpu else {
            return Ok(requested);
        };
        let mut caps = Caps::default();
        if q.codec != VideoCodec::Av1 && matrix.codec() == q.codec {
            caps.additional = Some((q.codec, [0; 8]));
        }
        for (i, s) in requested.choices() {
            let Some(rates) = matrix.at(s.height) else {
                return Ok(requested);
            };
            caps.rates[i] = rates[s.color as usize];
            if let Some((_, extra)) = &mut caps.additional {
                extra[i] = matrix.preferred_at(s.height).unwrap_or_default()[s.color as usize];
            }
        }
        requested
            .select(caps, &[])
            .ok_or("Tento režim není dostupný. Změň kodek, rozlišení, barvy nebo FPS.")
    }

    pub fn signal(&self) -> String {
        let Some(m) = &self.monitor else {
            return "Údaje monitoru nejsou k dispozici".into();
        };
        let hdr = match m.limits.hdr {
            Hdr::Unknown => "HDR nezjištěno",
            Hdr::Unsupported => "Bez HDR",
            Hdr::Off => "HDR vypnuto",
            Hdr::Active => "HDR aktivní",
        };
        let hz = match m.limits.milli_hz {
            0 => "Hz nezjištěny".to_owned(),
            r if r % 1000 == 0 => format!("{} Hz", r / 1000),
            r => format!("{:.2} Hz", r as f64 / 1000.).replace('.', ","),
        };
        format!("{hz}  ·  {hdr}")
    }
    pub fn monitor_line(&self) -> String {
        let Some(m) = &self.monitor else {
            return self.signal();
        };
        let (w, h) = m.current.size();
        format!("{w} × {h}  ·  {}", self.signal())
    }
    pub fn details(&self, ui: &mut Ui, q: Quality) {
        if self.native.is_none() {
            return;
        }
        let name = if self.window {
            "Monitor okna"
        } else if self.monitor.as_ref().is_some_and(|m| m.primary) {
            "Hlavní monitor"
        } else {
            "Monitor"
        };
        ui.label(
            RichText::new(format!("{name}  ·  {}", self.monitor_line()))
                .color(swatch().sub)
                .size(13.),
        )
        .on_hover_ui(|ui| {
            if let Some(m) = &self.monitor
                && !m.modes.is_empty()
            {
                ui.strong("Režimy monitoru ve Windows");
                for mode in m
                    .modes
                    .iter()
                    .filter(|v| v.height >= video::MIN_HEIGHT)
                    .take(16)
                {
                    ui.label(format!(
                        "{} × {}  ·  až {} Hz",
                        mode.width, mode.height, mode.hz
                    ));
                }
            }
            ui.label("Výstup zachová poměr stran zdroje. Nastavení Windows se nezmění.");
        });
        if self.encoder_failed() {
            if let Some(adapter) = av1::adapter_name() {
                ui.colored_label(swatch().sub, format!("GPU · {adapter}"));
            }
        } else if let Ok(actual) = self.output(q) {
            let adjusted = actual.codec != q.codec
                || actual.fps != q.fps
                || actual.color != q.color
                || actual.height != (q.height.min(actual.native.1) & !1);
            let available = self.masks(actual.height).is_some();
            let status =
                if actual.codec == VideoCodec::Av1 && q.encoder == crate::video::EncoderChoice::Cpu {
                    "AV1 · CPU"
                } else if actual.codec == VideoCodec::Av1 && self.uses_cpu(actual.height, actual.color) {
                    "AV1 · záloha na CPU"
                } else if available {
                    actual.codec.label()
                } else {
                    "Podpora GPU neověřena"
                };
            let note = if adjusted {
                " · upraveno pro zdroj nebo GPU"
            } else {
                ""
            };
            ui.label(
                RichText::new(format!(
                    "{status} · {} · {} FPS{note}",
                    actual.color.label(),
                    actual.fps
                ))
                .size(13.)
                .color(if available {
                    swatch().accent
                } else {
                    swatch().sub
                }),
            )
            .on_hover_text(
                "Jde o možnosti odesílatele. Výslednou kvalitu ovlivní i zařízení příjemců a síť.",
            );
        }
    }
}

#[derive(Default)]
pub(super) struct Detector {
    #[cfg(test)]
    pub fixed: Option<Profile>,
    pending: Option<mpsc::Receiver<(Source, Profile)>>,
    ready: Option<(Source, Instant, Profile)>,
    last_request: Option<Instant>,
}

impl Detector {
    pub fn inspect(
        &mut self,
        ctx: &Context,
        target: Target,
        captured: Option<Size>,
        quality: Quality,
    ) -> Profile {
        #[cfg(test)]
        if let Some(profile) = &self.fixed {
            return profile.clone();
        }
        let source = Source { target, captured };
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok((key, value)) => {
                    if key == source && value.adapter_epoch == av1::adapter_epoch() {
                        self.ready = Some((key, Instant::now(), value));
                    }
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let cached = self.ready.as_ref().filter(|(k, _, p)| {
            *k == source
                && p.adapter_epoch == av1::adapter_epoch()
                && p.gpu.as_ref().is_none_or(|m| m.codec() == quality.codec)
        });
        let mut result = cached
            .map(|(_, _, p)| p.clone())
            .unwrap_or_else(|| Profile::basic(captured, target.is_window()));
        // A selected source may not have supplied its first frame yet.
        result.awaiting_size = target != Target::Unavailable && result.native.is_none();
        let due = cached.is_none_or(|(_, t, _)| t.elapsed() >= Duration::from_secs(2));
        // A live window can change size every frame. Coalesce intermediate
        // dimensions without blocking the preview or using a stale GPU mask.
        if due && self.pending.is_none() {
            if let Some(last) = self.last_request {
                let delay = Duration::from_millis(250).saturating_sub(last.elapsed());
                if !delay.is_zero() {
                    ctx.request_repaint_after(delay);
                    return result;
                }
            }
            self.last_request = Some(Instant::now());
            let (tx, rx) = mpsc::channel();
            let wake = ctx.clone();
            let prior = result.clone();
            if std::thread::Builder::new()
                .name("display-survey".into())
                .spawn(move || {
                    let survey = Profile::read(source, quality, prior);
                    if tx.send((source, survey)).is_ok() {
                        wake.request_repaint();
                    }
                })
                .is_ok()
            {
                self.pending = Some(rx);
            }
        }
        ctx.request_repaint_after(Duration::from_secs(2));
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::Mode;

    fn sample() -> Profile {
        let current = Mode {
            width: 3440,
            height: 1440,
            hz: 60,
        };
        let m = Display {
            current,
            primary: true,
            limits: Limits {
                milli_hz: 59940,
                hdr: Hdr::Off,
            },
            modes: [
                (1920, 1080),
                (2560, 1080),
                (1600, 1200),
                (1920, 1200),
                (3024, 1296),
                (3440, 1440),
                (3840, 2160),
            ]
            .map(|(width, height)| Mode {
                width,
                height,
                hz: 144,
            })
            .to_vec(),
        };
        Profile {
            adapter_epoch: av1::adapter_epoch(),
            native: Some(current.size()),
            window: false,
            awaiting_size: false,
            heights: resolution::monitor_steps(&m),
            monitor: Some(Arc::new(m)),
            gpu: Some(Arc::new(Matrix {
                preferred: None,
                sampled: Instant::now(),
                cpu: vec![],
                rates: vec![(1080, [31, 31, 31]), (1296, [31, 7, 7]), (1440, [7, 0, 0])],
            })),
        }
    }

    #[test]
    fn zero_encoder_masks_are_distinct_from_an_untested_gpu_or_one_bad_mode() {
        let mut p = sample();
        assert!(!p.encoder_failed());
        p.gpu = None;
        assert!(!p.encoder_failed());
        p.gpu = Some(Arc::new(Matrix {
            preferred: None,
            sampled: Instant::now(),
            cpu: vec![],
            rates: vec![(1080, [0; 3]), (1440, [0; 3])],
        }));
        assert!(p.encoder_failed());
        assert!(
            p.output(Quality::default())
                .unwrap_err()
                .contains("Enkodér videa")
        );
    }

    #[test]
    fn source_prompt_is_shown_once_and_only_before_selection() {
        for (profile, expected) in [
            (
                Profile::default(),
                "Monitor nebo okno vybereš při zahájení sdílení.",
            ),
            (
                Profile::basic(None, true),
                "Rozlišení zdroje zatím není k dispozici.",
            ),
            (
                Profile::basic(Some((1920, 1080)), false),
                "Údaje monitoru nejsou k dispozici",
            ),
        ] {
            let frame = Context::default().run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    BitWave::quality_ui(ui, &mut Quality::default(), &profile);
                });
            });
            let labels = frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            for prompt in [
                "Monitor nebo okno vybereš při zahájení sdílení.",
                "Rozlišení zdroje zatím není k dispozici.",
                "Údaje monitoru nejsou k dispozici",
            ] {
                assert_eq!(
                    labels.iter().filter(|s| s.contains(prompt)).count(),
                    usize::from(prompt == expected),
                    "{labels:?}"
                );
            }
        }
    }

    #[test]
    fn driver_steps_use_the_capture_aspect_and_active_rate() {
        let p = sample();
        assert_eq!(p.heights, [1080, 1296, 1440]);
        assert!(p.monitor_line().contains("59,94 Hz"));
        assert!(p.monitor_line().contains("HDR vypnuto"));
        for (h, w) in [(1080, 2580), (1296, 3096), (1440, 3440)] {
            let mode = p
                .output(Quality {
                    height: h,
                    ..Default::default()
                })
                .unwrap();
            assert_eq!(mode.dimensions(), (w, h));
        }
        let unknown = Display {
            current: Mode {
                width: 3840,
                height: 2160,
                hz: 60,
            },
            ..Default::default()
        };
        assert_eq!(resolution::monitor_steps(&unknown), [1080, 1440, 2160]);
    }

    #[test]
    fn software_fallback_keeps_the_requested_profile() {
        let p = Profile {
            native: Some((3840, 2160)),
            gpu: Some(Arc::new(Matrix {
                preferred: None,
                sampled: Instant::now(),
                cpu: vec![1080],
                rates: vec![(1080, [7, 0, 0]), (1440, [0; 3]), (2160, [0; 3])],
            })),
            ..Default::default()
        };
        let q = Quality {
            height: 2160,
            color: Color::Hdr10,
            fps: 60,
            ..Default::default()
        };
        let mode = p.output(q).unwrap();
        assert_eq!((mode.height, mode.color, mode.fps), (1080, Color::Sdr8, 30));
        assert!(p.uses_cpu(mode.height, mode.color));
        assert!(p.rate_ok(1080, Color::Sdr8, 24));
        assert!(!p.rate_ok(1080, Color::Sdr8, 45));
        assert!(!p.color_ok(1080, Color::Sdr10));
        assert_eq!(
            Profile::basic(p.native, false).output(q).unwrap().height,
            2160
        );
    }

    #[test]
    fn local_output_uses_the_same_av1_fallback_as_negotiation() {
        let mut p = sample();
        assert!(!p.color_ok(1080, Color::Hdr10));
        assert!(p.color_ok(1080, Color::Sdr10));
        assert!(!p.rate_ok(1296, Color::Sdr10, 60));
        assert!(p.rate_ok(1296, Color::Sdr10, 30));
        let q = Quality {
            height: 1440,
            color: Color::Hdr10,
            ..Default::default()
        };
        let output = p.output(q).unwrap();
        assert_eq!((output.color, output.fps), (Color::Sdr8, 30));
        Arc::make_mut(p.monitor.as_mut().unwrap()).limits = Limits {
            hdr: Hdr::Active,
            milli_hz: 30000,
        };
        assert!(p.color_ok(1080, Color::Hdr10));
        assert!(!p.rate_ok(1080, Color::Hdr10, 60));
        let mode = p.output(Quality { height: 1080, ..q }).unwrap();
        assert_eq!((mode.color, mode.fps), (Color::Hdr10, 30));
        p.gpu = Some(Arc::new(Matrix {
            preferred: None,
            sampled: Instant::now(),
            cpu: vec![],
            rates: vec![(1080, [0; 3]), (1440, [0; 3])],
        }));
        assert!(p.output(q).is_err());
    }

    #[test]
    fn adapter_change_discards_ready_and_in_flight_masks_even_for_the_same_monitor() {
        let mut stale = sample();
        stale.adapter_epoch = av1::adapter_epoch().wrapping_sub(1);
        let source = Source {
            target: Target::Unavailable,
            captured: stale.native,
        };
        let (send, recv) = mpsc::channel();
        send.send((source, stale.clone())).ok().unwrap();
        let mut detector = Detector {
            pending: Some(recv),
            ready: Some((source, Instant::now(), stale)),
            last_request: Some(Instant::now()),
            ..Default::default()
        };
        let current = detector.inspect(
            &Context::default(),
            source.target,
            source.captured,
            Quality::default(),
        );
        assert_eq!(current.adapter_epoch, av1::adapter_epoch());
        assert!(current.masks(1080).is_none());
        assert!(current.monitor.is_none());
    }

    #[test]
    fn old_monitor_results_cannot_replace_a_new_window_size() {
        let previous = Source {
            target: Target::Unavailable,
            captured: Some((3440, 1440)),
        };
        let (send, recv) = mpsc::channel();
        send.send((previous, sample())).ok().unwrap();
        let now = Source {
            target: Target::Unavailable,
            captured: Some((1920, 1080)),
        };
        let current = Profile::basic(now.captured, false);
        let mut detector = Detector {
            pending: Some(recv),
            ready: Some((now, Instant::now(), current)),
            ..Default::default()
        };
        let p = detector.inspect(
            &Context::default(),
            now.target,
            now.captured,
            Quality::default(),
        );
        assert_eq!(p.native, Some((1920, 1080)));
        assert!(p.monitor.is_none());
        assert_eq!(p.heights, [1080]);
    }

    #[test]
    #[ignore = "requires an active desktop and a DirectX 12 AV1 encoder"]
    fn active_display_profiles() {
        let monitors = windows_capture::monitor::Monitor::enumerate().unwrap();
        assert!(!monitors.is_empty());
        for monitor in monitors {
            let started = Instant::now();
            let size = (monitor.width().unwrap(), monitor.height().unwrap());
            let source = Source {
                target: Target::Display(monitor),
                captured: Some(size),
            };
            let q = Quality {
                height: size.1,
                ..Default::default()
            };
            let p = Profile::read(source, q, Profile::default());
            let info = p.monitor.as_ref().unwrap();
            assert_eq!(info.current.size(), size);
            let matrix = p.gpu.as_ref().expect("BitWave.Media.dll + GPU");
            eprintln!(
                "DISPLAY {} modes={:?} steps={:?} rates={:?} elapsed={:?}",
                p.monitor_line(),
                info.modes
                    .iter()
                    .filter(|v| v.height >= 1080)
                    .collect::<Vec<_>>(),
                p.heights,
                matrix.rates,
                started.elapsed()
            );
            if size.1 >= video::MIN_HEIGHT {
                assert!(!p.heights.is_empty());
                for &height in &p.heights {
                    let actual = p
                        .output(Quality {
                            height,
                            ..Default::default()
                        })
                        .unwrap();
                    assert!(actual.valid());
                    assert!(p.rate_ok(actual.height, actual.color, actual.fps));
                }
            }
            let again = Profile::read(source, q, p.clone());
            assert!(Arc::ptr_eq(matrix, again.gpu.as_ref().unwrap()));
        }
    }
}
