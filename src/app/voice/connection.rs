use super::*;
use std::thread::JoinHandle;

// Layout shared with Info in audio/link.cpp. Only levels 0..=100 are valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub(in crate::app) struct Link {
    kind: u8,
    level: u8,
    charging: u8,
    offline: u8,
    vendor: u16,
    headset: u8,
    estimated: u8,
}
const _: () = assert!(std::mem::size_of::<Link>() == 8);

impl Default for Link {
    fn default() -> Self {
        Self {
            kind: 0,
            level: 255,
            charging: 0,
            offline: 0,
            vendor: 0,
            headset: 0,
            estimated: 0,
        }
    }
}

const CABLE: u8 = 1;
const USB: u8 = 2;
const BLUETOOTH: u8 = 3;
const RADIO: u8 = 5;
const USB_CABLE: u8 = 6;
const DISPLAY: u8 = 7;
const SPDIF: u8 = 8;
const DIGITAL: u8 = 9;
const NETWORK: u8 = 10;

impl Link {
    fn metadata(id: &str) -> Self {
        unsafe extern "C" {
            fn bw_audio_metadata(endpoint: *const u16, info: *mut Link);
        }
        let wide = id.encode_utf16().chain([0]).collect::<Vec<_>>();
        let mut info = Self::default();
        // SAFETY: the terminated ID and the writable Link are live for this call.
        unsafe { bw_audio_metadata(wide.as_ptr(), &mut info) };
        info.refine(id);
        info
    }

    fn refine(&mut self, id: &str) {
        use cpal::platform::{WasapiDevice, WasapiTransport};
        if matches!(self.kind, 0 | CABLE) {
            self.kind = match WasapiDevice::endpoint_transport(id) {
                Some(WasapiTransport::Display) => DISPLAY,
                Some(WasapiTransport::Spdif) => SPDIF,
                Some(WasapiTransport::Digital) => DIGITAL,
                Some(WasapiTransport::Network) => NETWORK,
                None => self.kind,
            };
        }
    }

    #[cfg(test)]
    pub fn disconnected() -> Self {
        Self {
            offline: 1,
            ..Self::radio(255)
        }
    }

    #[cfg(test)]
    pub fn radio(level: u8) -> Self {
        Self {
            kind: RADIO,
            level,
            ..Default::default()
        }
    }

    pub fn battery(self) -> Option<u8> {
        (matches!(self.kind, USB | BLUETOOTH | RADIO | USB_CABLE)
            && self.level <= 100
            && self.offline == 0)
            .then_some(self.level)
    }

    pub fn is_headset(self) -> bool {
        self.headset == 1
    }

    pub(super) fn radio_receiver(self) -> bool {
        self.kind == RADIO
    }

    pub(super) fn offline(self) -> bool {
        self.offline != 0
    }

    pub fn percent(self, level: u8) -> String {
        if self.estimated == 1 {
            format!("≈{level} %")
        } else {
            format!("{level} %")
        }
    }

    fn maker(self) -> Option<&'static str> {
        Some(match self.vendor {
            0x1038 => "SteelSeries",
            0x046d => "Logitech / ASTRO",
            0x03f0 => "HyperX",
            0x1b1c => "Corsair",
            0x054c => "Sony",
            0x0b05 => "ASUS ROG",
            0x0ecb => "JBL",
            0x1532 => "Razer",
            _ => return None,
        })
    }

    fn transport(self) -> &'static str {
        match self.kind {
            CABLE => "Kabel / vestavěné",
            USB => "USB",
            BLUETOOTH => "Bluetooth",
            DISPLAY => "Zvuk přes monitor",
            SPDIF => "S/PDIF",
            DIGITAL => "Digitální přenos",
            NETWORK => "Síťové zařízení",
            RADIO => "Bezdrátové · 2,4 GHz",
            USB_CABLE => "Kabel USB",
            _ => "",
        }
    }

    fn label(self) -> String {
        let name = self.transport();
        if name.is_empty() {
            return String::new();
        }
        if self.offline != 0 {
            format!("{name} · Odpojeno")
        } else if let Some(level) = self.battery() {
            let charging = if self.charging == 1 {
                " · Nabíjení"
            } else {
                ""
            };
            format!("{name} · {}{charging}", self.percent(level))
        } else {
            name.into()
        }
    }

    pub fn hint(self, action: &str) -> String {
        let mut label = self.label();
        if label.is_empty() {
            return action.into();
        }
        if let Some(maker) = self.maker() {
            label = format!("{maker} · {label}");
        }
        if matches!(self.kind, BLUETOOTH | RADIO) && self.offline == 0 && self.battery().is_none() {
            label.push_str(" · Stav baterie není dostupný");
        }
        if self.estimated == 1 {
            label.push_str(" · Odhad");
        }
        format!("{label}\n{action}")
    }

    pub fn color(self) -> Color32 {
        if self.offline != 0 || self.battery().is_some_and(|n| n <= 15) && self.charging == 0 {
            swatch().danger
        } else if self.charging == 1 {
            swatch().accent
        } else {
            swatch().sub
        }
    }

    pub fn settings(self, ui: &mut Ui) {
        if self.kind != 0 && ui.available_width() > 35. {
            let text = if ui.available_width() < 175. {
                self.battery()
                    .map(|n| self.percent(n))
                    .unwrap_or_else(|| self.label())
            } else {
                self.label()
            };
            ui.add(Label::new(RichText::new(text).size(12.).color(self.color())).truncate())
                .on_hover_text(self.hint("Údaje pro vybrané zařízení"));
        }
    }

    pub fn badge(self, p: &Painter, button: Rect) {
        if self.kind == 0 || button.width() < 36. {
            return;
        }
        let at = button.left_top() + vec2(7., 7.);
        let color = self.color();
        let stroke = Stroke::new(1.25_f32, color);
        let path = |points: &[(f32, f32)]| {
            p.add(Shape::line(
                points.iter().map(|&(x, y)| at + vec2(x, y)).collect(),
                stroke,
            ));
        };
        match self.kind {
            USB => {
                path(&[(0., 4.), (0., -4.)]);
                path(&[(-1.6, -2.), (0., -4.), (1.6, -2.)]);
                path(&[(-3., -1.), (-3., 1.), (0., 3.)]);
                path(&[(3., -2.), (3., 0.), (0., 2.)]);
                p.circle_filled(at + vec2(0., 4.), 1., color);
            }
            CABLE | USB_CABLE | DISPLAY | SPDIF | DIGITAL => {
                for x in [-1.5, 1.5] {
                    path(&[(x, -4.), (x, -1.)]);
                }
                path(&[(-3., -1.), (3., -1.), (2., 2.), (-2., 2.), (-3., -1.)]);
                path(&[(0., 2.), (0., 4.)]);
            }
            BLUETOOTH => path(&[
                (-3., -2.5),
                (2.5, 2.),
                (0., 4.),
                (0., -4.),
                (2.5, -2.),
                (-3., 2.5),
            ]),
            NETWORK => {
                path(&[(-3., 1.), (-3., -3.), (3., -3.), (3., 1.), (-3., 1.)]);
                path(&[(0., 1.), (0., 3.)]);
                path(&[(-3., 3.), (3., 3.)]);
            }
            _ => {
                path(&[
                    (-4.5, -1.),
                    (-2.5, -2.5),
                    (0., -3.),
                    (2.5, -2.5),
                    (4.5, -1.),
                ]);
                path(&[(-2.7, 1.), (0., 0.), (2.7, 1.)]);
                p.circle_filled(at + vec2(0., 3.), 1., color);
            }
        }
        if self.offline != 0 {
            path(&[(-4., 4.), (4., -4.)]);
        }
    }
}

#[derive(Default)]
pub(super) struct Catalog(std::collections::BTreeMap<String, Link>);

impl Catalog {
    pub(super) fn get(&self, id: &str) -> Link {
        self.0.get(id).copied().unwrap_or_default()
    }

    pub fn scan(&mut self, mic: &List, speakers: &List) {
        self.0 = mic
            .ports
            .iter()
            .chain(&speakers.ports)
            .filter_map(Port::id)
            .map(|id| (id.to_owned(), Link::metadata(id)))
            .collect();
    }

    pub fn label(&self, port: &Port, list: &List) -> String {
        let id = port.id().or(list.default_id.as_deref());
        let name = port.label();
        match id.and_then(|id| self.0.get(id)) {
            Some(link) if !link.transport().is_empty() => {
                let transport = match link.kind {
                    RADIO => "2,4 GHz",
                    CABLE => "Kabel / interní",
                    _ => link.transport(),
                };
                format!("{transport} · {name}")
            }
            _ => name.to_owned(),
        }
    }
}

pub(super) fn inspect(ids: &[Option<String>; 2]) -> [Link; 2] {
    unsafe extern "C" {
        fn bw_audio_links(input: *const u16, output: *const u16, pair: *mut Link);
    }
    let wide = ids.each_ref().map(|id| {
        id.as_deref()
            .unwrap_or_default()
            .encode_utf16()
            .chain([0])
            .collect::<Vec<_>>()
    });
    let mut pair = [Link::default(); 2];
    // SAFETY: both terminated strings and the two writable records outlive this call.
    unsafe { bw_audio_links(wide[0].as_ptr(), wide[1].as_ptr(), pair.as_mut_ptr()) };
    for (info, id) in pair.iter_mut().zip(ids) {
        if let Some(id) = id {
            info.refine(id);
        }
    }
    pair
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Watch {
    #[default]
    Indicators,
    Selected,
    All,
}

#[derive(Default)]
pub(super) struct Monitor {
    ids: [Option<String>; 2],
    pub info: [Link; 2],
    last: Option<Instant>,
    watch: Watch,
    pub snapshot: Option<automatic::Snapshot>,
    pending: Option<JoinHandle<([Link; 2], Option<automatic::Snapshot>)>>,
}

impl Monitor {
    pub fn refresh(&mut self) {
        self.last = None;
    }

    pub fn update(
        &mut self,
        ctx: &Context,
        input: Option<&str>,
        output: Option<&str>,
        watch: Watch,
    ) {
        if self.watch != watch
            || self.ids[0].as_deref() != input
            || self.ids[1].as_deref() != output
        {
            // Discard any result for the old route, including an in-flight query.
            self.ids = [input.map(str::to_owned), output.map(str::to_owned)];
            self.watch = watch;
            self.snapshot = None;
            self.info = [Link::default(); 2];
            self.refresh();
        }
        if let Some(job) = &self.pending {
            if !job.is_finished() {
                return;
            }
            let (pair, snapshot) = self.pending.take().unwrap().join().unwrap_or_default();
            if self.last.is_some() {
                self.info = pair;
                self.snapshot = snapshot;
            }
        }
        let seconds = if watch != Watch::Indicators {
            2
        } else if self.info.iter().any(|link| link.offline != 0) {
            5
        } else {
            30
        };
        if (watch != Watch::All && input.is_none() && output.is_none())
            || self
                .last
                .is_some_and(|t| t.elapsed() < Duration::from_secs(seconds))
        {
            return;
        }
        self.last = Some(Instant::now());
        let ids = self.ids.clone();
        let ctx = ctx.clone();
        self.pending = std::thread::Builder::new()
            .name("audio-link".into())
            .spawn(move || {
                let pair = inspect(&ids);
                let snapshot = match watch {
                    Watch::All => automatic::Snapshot::scan(&ids, pair),
                    Watch::Selected => ids[1]
                        .as_deref()
                        .and_then(|id| automatic::Snapshot::selected(id, pair[1])),
                    Watch::Indicators => None,
                };
                ctx.request_repaint();
                (pair, snapshot)
            })
            .ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_link_discards_pending_sample_after_disconnect() {
        let mut monitor = Monitor {
            ids: [None, Some("old".into())],
            info: [Link::radio(90); 2],
            last: Some(Instant::now()),
            pending: Some(std::thread::spawn(|| ([Link::radio(75); 2], None))),
            ..Default::default()
        };
        let ctx = Context::default();
        monitor.update(&ctx, None, None, Watch::Indicators);
        assert_eq!(monitor.info, [Link::default(); 2]);
        while monitor
            .pending
            .as_ref()
            .is_some_and(|job| !job.is_finished())
        {
            std::thread::yield_now();
        }
        monitor.update(&ctx, None, None, Watch::Indicators);
        assert_eq!(monitor.info, [Link::default(); 2]);
        assert!(monitor.pending.is_none());
    }

    #[test]
    fn audio_link_profiles_and_estimates() {
        let mut info = Link {
            kind: USB_CABLE,
            vendor: 0x1532,
            headset: 1,
            level: 0,
            ..Default::default()
        };
        assert!(info.is_headset());
        assert!(info.hint("").contains("Razer · Kabel USB · 0 %"));
        info.vendor = 0x046d;
        info.kind = RADIO;
        info.estimated = 1;
        info.level = 52;
        assert!(info.hint("").contains("≈52 % · Odhad"));
        info.kind = USB;
        assert_eq!(info.battery(), Some(52));
    }

    #[test]
    fn audio_link_never_invents_a_charge() {
        let mut info = Link::radio(255);
        assert_eq!(info.battery(), None);
        assert!(!info.label().contains('%'));
        for n in [0, 15, 51, 100] {
            info.level = n;
            assert_eq!(info.battery(), Some(n));
            assert!(info.label().contains(&format!("{n} %")));
        }
        info.offline = 1;
        assert_eq!(info.battery(), None);
        assert!(info.label().contains("Odpojeno"));
        info.offline = 0;
        info.kind = USB;
        info.level = 255;
        assert_eq!(info.label(), "USB");
        assert_eq!(info.battery(), None);
    }

    #[test]
    #[ignore = "Reads local Windows endpoint and headset battery status"]
    fn windows_audio_link() {
        let mic = List::scan(true, &Port::default()).unwrap();
        let speakers = List::scan(false, &Port::default()).unwrap();
        let mut catalog = Catalog::default();
        catalog.scan(&mic, &speakers);
        for list in [&mic, &speakers] {
            for port in &list.ports {
                println!("{}", catalog.label(port, list));
            }
        }
        let ids = [true, false]
            .map(|input| cpal::platform::WasapiDevice::mute_reader(None, input).map(|(id, _)| id));
        for link in inspect(&ids) {
            println!("{}", link.hint("Stav zařízení"));
        }
    }
}
