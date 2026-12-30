use super::*;
mod automatic;
pub(super) use automatic::AutoAudio;
mod connection;
mod mix;
use crate::audio::{List, Noise, OutputKind, Port, Settings, Trial};
pub(super) use connection::Link;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Default)]
pub(super) struct Panel {
    mic: List,
    speakers: List,
    idle_output: std::cell::Cell<Option<OutputKind>>,
    input_mute: DeviceMute,
    output_mute: DeviceMute,
    links: connection::Monitor,
    catalog: connection::Catalog,
    pub trial: Trial,
    message: String,
    selected: Option<[u8; 32]>,
    undo: Option<(
        Settings,
        crate::audio::MixSettings,
        u8,
        u8,
        crate::audio::Routing,
    )>,
}

// Read the endpoint control on the UI thread, never in the audio callback.
// The default endpoint can change while a call is idle.
#[derive(Default)]
struct DeviceMute {
    id: Option<String>,
    resolved: Option<String>,
    reader: Option<Box<dyn Fn() -> Option<bool>>>,
    checked: Option<Instant>,
    opened: Option<Instant>,
    muted: bool,
}

impl DeviceMute {
    fn update(&mut self, id: Option<&str>, input: bool) {
        let changed = self.id.as_deref() != id;
        if !changed
            && self
                .checked
                .is_some_and(|t| t.elapsed() < Duration::from_millis(250))
        {
            return;
        }
        self.checked = Some(Instant::now());
        if changed
            || self.opened.is_none_or(|t| {
                (id.is_none() || self.reader.is_none()) && t.elapsed() >= Duration::from_secs(2)
            })
        {
            self.id = id.map(str::to_owned);
            self.opened = self.checked;
            self.resolved = None;
            self.reader =
                cpal::platform::WasapiDevice::mute_reader(id, input).map(|(resolved, read)| {
                    self.resolved = Some(resolved);
                    Box::new(read) as _
                });
        }
        let state = self.reader.as_ref().and_then(|read| read());
        if state.is_none() {
            self.reader = None;
            self.resolved = None;
        }
        self.muted = state == Some(true);
    }
}

#[derive(Clone, Copy)]
pub(super) struct Listening {
    pub kind: OutputKind,
    pub link: Link,
    pub muted: bool,
    pub device_muted: bool,
    pub waiting: bool,
}

impl Listening {
    pub fn silent(self) -> bool {
        self.muted || self.device_muted || self.waiting
    }

    pub fn icon(self) -> Icon {
        match self.kind {
            OutputKind::Headphones => Icon::Headphones,
            OutputKind::Speakers => Icon::Speaker,
        }
    }

    pub fn hint(self) -> String {
        self.link.hint(self.mute_hint())
    }

    fn mute_hint(self) -> &'static str {
        if self.waiting {
            return if self.muted {
                "Výstup je odpojený. Po návratu zůstane poslech vypnutý. Kliknutím povolíš jeho obnovení."
            } else {
                "Výstup je odpojený. Poslech čeká na návrat zařízení. Kliknutím zrušíš automatické obnovení."
            };
        }
        if self.device_muted {
            return match (self.kind, self.muted) {
                (OutputKind::Headphones, true) => {
                    "Sluchátka jsou ztlumená na zařízení nebo ve Windows i v BitWave. Kliknutím zapneš jen poslech v BitWave."
                }
                (OutputKind::Speakers, true) => {
                    "Reproduktory jsou ztlumené na zařízení nebo ve Windows i v BitWave. Kliknutím zapneš jen poslech v BitWave."
                }
                (OutputKind::Headphones, false) => {
                    "Sluchátka jsou ztlumená na zařízení nebo ve Windows. V BitWave je poslech zapnutý."
                }
                (OutputKind::Speakers, false) => {
                    "Reproduktory jsou ztlumené na zařízení nebo ve Windows. V BitWave je poslech zapnutý."
                }
            };
        }
        match (self.kind, self.muted) {
            (OutputKind::Headphones, true) => {
                "Sluchátka · Poslech je vypnutý. Kliknutím ho zapneš."
            }
            (OutputKind::Speakers, true) => {
                "Reproduktory · Poslech je vypnutý. Kliknutím ho zapneš."
            }
            (OutputKind::Headphones, false) => {
                "Sluchátka · Poslech je zapnutý. Kliknutím vypneš poslech hovoru, sdílení a pozadí."
            }
            (OutputKind::Speakers, false) => {
                "Reproduktory · Poslech je zapnutý. Kliknutím vypneš poslech hovoru, sdílení a pozadí."
            }
        }
    }
}

#[test]
fn endpoint_mute_is_independent_of_local_controls_and_clears_on_error() {
    let mut app = BitWave::default();
    for local in [false, true] {
        app.voice_settings.set_silent(local);
        for external in [Some(false), Some(true), None] {
            for probe in [&mut app.voice.input_mute, &mut app.voice.output_mute] {
                probe.opened = Some(Instant::now());
                probe.checked = None;
                probe.reader = Some(Box::new(move || external));
                probe.update(None, false);
            }
            let state = app.listening();
            assert_eq!(state.silent(), local || external == Some(true));
            assert_eq!(state.hint().contains("Windows"), external == Some(true));
            assert_eq!(app.device_mic_muted(), external == Some(true));
            assert_eq!(app.voice_settings.silent(), local);
            assert!(!app.active_mic());
        }
    }
}

#[test]
fn endpoint_mute_badge_marks_only_the_affected_button() {
    let ctx = Context::default();
    let mut app = BitWave::default();
    let mic = rect(0., 0., 40., 36.);
    let output = rect(46., 0., 40., 36.);
    for (input_muted, output_muted) in [(true, false), (false, true), (true, true), (false, false)]
    {
        app.voice.input_mute.muted = input_muted;
        app.voice.output_mute.muted = output_muted;
        app.voice.idle_output.set(Some(OutputKind::Headphones));
        let frame = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                app.microphone_button(ui, mic, Icon::Mute, "Mikrofon", true);
                panels::listening_button(ui, output, app.listening(), true);
            });
        });
        let marked = |r: Rect| {
            frame.shapes.iter().any(|entry| {
                matches!(&entry.shape,
                    Shape::Circle(c) if c.fill == AMBER && r.contains(c.center)
                )
            })
        };
        assert_eq!((marked(mic), marked(output)), (input_muted, output_muted));
    }
}

#[test]
#[ignore = "Reads Windows endpoint mute flags without opening audio streams"]
fn windows_endpoint_mute_read_only() {
    for input in [true, false] {
        let mut probe = DeviceMute::default();
        probe.update(None, input);
        assert!(
            probe.reader.is_some(),
            "Cannot read endpoint mute, input={input}"
        );
        println!("input={input} muted={}", probe.muted);
        let port = Port::default();
        let device = if input { port.input() } else { port.output() }.unwrap();
        let cpal::platform::DeviceInner::Wasapi(wasapi) = device.as_inner();
        let id = wasapi.endpoint_id().unwrap();
        probe.update(Some(&id), input);
        assert!(probe.reader.is_some());
    }
}

#[test]
fn output_kind_override_tracks_resolved_endpoint() {
    let mut app = BitWave::default();
    app.voice.idle_output.set(Some(OutputKind::Speakers));
    app.voice.output_mute.resolved = Some("output-1".into());
    app.ports
        .output_icons
        .insert("output-1".into(), OutputKind::Headphones);
    app.voice.output_mute.muted = true;
    assert_eq!(app.listening().kind, OutputKind::Headphones);
    app.voice.output_mute.resolved = Some("output-2".into());
    assert_eq!(app.listening().kind, OutputKind::Speakers);
    assert!(app.listening().device_muted);
}

#[test]
fn listening_icon_follows_device_and_preserves_mute() {
    let app = BitWave::default();
    for muted in [false, true] {
        app.voice_settings.set_silent(muted);
        for kind in [OutputKind::Speakers, OutputKind::Headphones] {
            app.voice.idle_output.set(Some(kind));
            let state = app.listening();
            assert_eq!(state.muted, muted);
            assert!(matches!(
                (kind, state.icon()),
                (OutputKind::Speakers, Icon::Speaker) | (OutputKind::Headphones, Icon::Headphones)
            ));
            assert!(
                state
                    .hint()
                    .contains(if muted { "vypnutý" } else { "zapnutý" })
            );
        }
    }
}

fn devices(
    ui: &mut Ui,
    title: &str,
    list: &List,
    catalog: &connection::Catalog,
    glyph: Icon,
    link: Link,
    icon_choice: Option<&mut Option<OutputKind>>,
) -> Option<usize> {
    let title_id = ui
        .horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 22.;
            let (r, _) = ui.allocate_exact_size(vec2(19., 22.), Sense::hover());
            icon(ui.painter(), r.center(), glyph, swatch().accent);
            let id = settings_ui::heading_label(ui, title);
            link.settings(ui);
            id
        })
        .inner;
    let mut choice = None;
    let label = list
        .ports
        .get(list.selected)
        .map_or("Zařízení není dostupné", Port::label);
    let response = settings_ui::combo(title)
        .width(ui.available_width())
        .selected_text(label)
        .show_ui(ui, |ui| {
            if let Some(selected) = icon_choice {
                ui.label("Ikona výstupu")
                    .on_hover_text("Volba se uloží pro tento výstup. Zvuk zůstane beze změny.");
                for (value, name) in [
                    (None, "Automaticky"),
                    (Some(OutputKind::Headphones), "Sluchátka"),
                    (Some(OutputKind::Speakers), "Reproduktory"),
                ] {
                    ui.selectable_value(selected, value, name);
                }
                ui.separator();
                ui.label("Výstupní zařízení");
            }
            for (index, port) in list.ports.iter().enumerate() {
                let selected = index == list.selected;
                let text = catalog.label(port, list);
                if ui
                    .add(Button::selectable(selected, &text).truncate())
                    .on_hover_text(text)
                    .clicked()
                    && (!selected || !list.missing)
                {
                    choice = Some(index);
                }
            }
        });
    if response.response.has_focus() {
        settings_ui::hint(ui, label);
    }
    response
        .response
        .labelled_by(title_id)
        .on_hover_text(link.hint(label));
    choice
}

fn fader(ui: &mut Ui, title: &str, setting: &AtomicU8, max: u8) {
    let mut value = setting.load(Ordering::Relaxed);
    if settings_ui::slider_row(ui, title, Slider::new(&mut value, 0..=max).suffix(" %")).changed() {
        setting.store(value.min(max), Ordering::Relaxed);
    }
}

impl BitWave {
    fn live_output(&self) -> Option<&crate::audio::Output> {
        self.social
            .audio
            .as_ref()
            .or(self.call.as_ref())
            .map(Call::output)
            .or_else(|| self.hub.parked_output())
            .or_else(|| self.playback.as_ref().map(|p| &p.output))
            .or_else(|| self.voice.trial.output())
            .or_else(|| self.effects.output.output())
    }

    pub(super) fn update_device_mutes(&mut self, ctx: &Context, background: bool) {
        let automatic = self.ports.auto_headphones && !self.voice.trial.active();
        let guard = !self.voice.trial.active() && self.can_recover_audio();
        if self.media_locked()
            || (background && !guard && !self.hub.floating && self.hub.pip.is_none())
            || !(self.in_room()
                || (guard
                    && (self.live_output().is_some() || self.voice_settings.waiting_for_output()))
                || (automatic
                    && (!background
                        || self.social.call.is_some()
                        || self.playback.is_some()
                        || self.effects.preview))
                || self.social.audio.is_some()
                || self.hub.connected()
                || self.preferences.tab == Some(Tab::Voice)
                || self.hub.floating)
        {
            self.voice.input_mute = DeviceMute::default();
            self.voice.output_mute = DeviceMute::default();
            self.voice.links = connection::Monitor::default();
            return;
        }
        let call = self
            .social
            .audio
            .as_ref()
            .or(self.call.as_ref())
            .or_else(|| self.hub.parked_audio().map(|(call, _)| call));
        let input = self
            .voice
            .trial
            .input_id()
            .or_else(|| call.and_then(Call::input_id))
            .or_else(|| self.auto_audio.input(&self.ports.mic).id());
        self.voice.input_mute.update(input, true);
        let mut output = std::mem::take(&mut self.voice.output_mute);
        let previous = output.opened;
        output.update(
            self.auto_audio
                .waiting_id()
                .or_else(|| self.live_output().and_then(|o| o.id.as_deref()))
                .or_else(|| self.playback_port().id()),
            false,
        );
        if output.opened != previous {
            self.voice.idle_output.set(None);
        }
        self.voice.output_mute = output;
        self.voice.links.update(
            ctx,
            self.voice
                .input_mute
                .resolved
                .as_deref()
                .or(self.voice.input_mute.id.as_deref()),
            self.voice
                .output_mute
                .resolved
                .as_deref()
                .or(self.voice.output_mute.id.as_deref()),
            if automatic {
                connection::Watch::All
            } else if guard {
                connection::Watch::Selected
            } else {
                connection::Watch::Indicators
            },
        );
        if let Some(snapshot) = self.voice.links.snapshot.take() {
            self.with_owner(|a| a.apply_devices(snapshot));
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    pub(super) fn device_mic_muted(&self) -> bool {
        self.voice.input_mute.muted
    }

    pub(super) fn mic_link(&self) -> Link {
        self.voice.links.info[0]
    }

    pub(super) fn device_mic_hint(&self) -> &'static str {
        if self.active_mic() {
            "Mikrofon je ztlumený na zařízení nebo ve Windows. V BitWave je zapnutý."
        } else {
            "Mikrofon je ztlumený na zařízení nebo ve Windows i v BitWave."
        }
    }

    fn output_id(&self) -> Option<&str> {
        self.live_output()
            .and_then(|o| o.id.as_deref())
            .or_else(|| self.playback_port().id())
            .or(self.voice.output_mute.resolved.as_deref())
            .or(self.voice.speakers.default_id.as_deref())
    }

    fn automatic_output_kind(&self) -> OutputKind {
        if self.voice.links.info[1].is_headset() {
            return OutputKind::Headphones;
        }
        self.live_output().map(|o| o.kind).unwrap_or_else(|| {
            if let Some(kind) = self.voice.idle_output.get() {
                return kind;
            }
            let kind = self.playback_port().output_kind();
            self.voice.idle_output.set(Some(kind));
            kind
        })
    }

    pub(super) fn listening(&self) -> Listening {
        let kind = self
            .output_id()
            .and_then(|id| self.ports.output_icons.get(id))
            .copied()
            .unwrap_or_else(|| self.automatic_output_kind());
        Listening {
            kind,
            link: self.voice.links.info[1],
            muted: self.voice_settings.silent(),
            device_muted: self.voice.output_mute.muted,
            waiting: self.voice_settings.waiting_for_output(),
        }
    }

    pub(super) fn scan_audio(&mut self) {
        self.voice.links.refresh();
        self.voice.idle_output.set(None);
        self.voice.message.clear();
        match List::scan(true, self.auto_audio.input(&self.ports.mic)) {
            Ok(m) => self.voice.mic = m,
            Err(e) => self.voice.message = format!("Mikrofony nelze načíst. {e}"),
        }
        match List::scan(false, self.playback_port()) {
            Ok(s) => self.voice.speakers = s,
            Err(e) => self.voice.message = format!("Výstupy nelze načíst. {e}"),
        }
        self.voice
            .catalog
            .scan(&self.voice.mic, &self.voice.speakers);
        if self.voice.mic.missing || self.voice.speakers.missing {
            self.voice.message =
                "Vybrané zařízení je odpojené. Vyber jiné nebo obnov seznam.".into();
        }
    }

    fn set_microphone(&mut self, index: usize) {
        let port = self.voice.mic.ports[index].clone();
        self.voice.message.clear();
        self.voice.mic.selected = index;
        self.ports.mic = port;
        self.auto_audio.manual_input();
        self.voice.input_mute = DeviceMute::default();
        self.voice.links.info[0] = Link::default();
        self.voice.links.refresh();
        let ptt = self.use_ptt();
        if let Some(audio) = &mut self.social.audio {
            audio.mute();
            self.social.sync_audio();
            self.voice.message = "Nový mikrofon zapni v soukromém hovoru.".into();
        }
        if let Some(call) = &mut self.call
            && call.mic()
        {
            let tx = self.session.as_ref().unwrap().tx.clone();
            if ptt {
                call.mute();
                self.sync_call();
            } else if let Err(e) = call.enable(tx, &self.ports.mic, None) {
                self.voice.message = format!("Mikrofon je vypnutý. {e}");
                self.sync_call();
            }
        }
        if self.voice.mic.missing {
            self.scan_audio();
        }
    }

    fn route_output(&mut self, port: &Port) -> anyhow::Result<()> {
        let replacement = if self.playback.is_some() {
            let session = self.session.as_ref().unwrap();
            Some(
                session
                    .track
                    .play(session.mixer.app_tap(), port, self.voice_settings.clone())?,
            )
        } else {
            None
        };
        if let Some(call) = &mut self.social.audio {
            call.switch_output(port)?;
        }
        if let Some(call) = &mut self.call {
            call.switch_output(port)?;
        }
        self.playback = replacement;
        self.effects.output = Default::default();
        self.voice.output_mute = DeviceMute::default();
        self.voice.links.info[1] = Link::default();
        self.voice.links.refresh();
        self.voice.idle_output.set(None);
        Ok(())
    }

    fn set_speaker(&mut self, index: usize) -> anyhow::Result<()> {
        let port = self.voice.speakers.ports[index].clone();
        self.route_output(&port)?;
        self.ports.speaker = port;
        self.auto_audio.manual();
        self.voice_settings.wait_for_output(false);
        self.voice.speakers.selected = index;
        self.voice.message.clear();
        if self.voice.speakers.missing {
            self.scan_audio();
        }
        Ok(())
    }

    fn start_trial(&mut self) {
        if let Some(audio) = &mut self.social.audio {
            audio.mute();
            self.social.sync_audio();
        }
        if let Some(call) = &mut self.call
            && call.mic()
        {
            call.mute();
            self.sync_call();
        }
        self.voice.message.clear();
        let mut trial_ports = self.ports.clone();
        trial_ports.mic = self.auto_audio.input(&self.ports.mic).clone();
        trial_ports.speaker = self.playback_port().clone();
        if let Err(e) = self.voice.trial.record(
            &trial_ports,
            self.social
                .audio_target()
                .or(self.session.as_ref())
                .map(|s| &s.mixer),
            self.voice_settings.clone(),
        ) {
            self.voice.message = format!("Test nelze spustit. {e}");
        }
    }

    fn trial_controls(&mut self, ui: &mut Ui) {
        let recording = self.voice.trial.recording();
        let playing = self.voice.trial.playing();
        let live = self.active_mic();
        let ready = self.voice.trial.ready();
        let peak = self.voice_settings.level.load(Ordering::Relaxed) as f32 / 100.;
        let level = ui
            .ctx()
            .animate_value_with_time(Id::new("voice-peak"), peak, 0.08);
        let progress = self.voice.trial.progress();
        let msg = if recording {
            format!("Nahrávám  ·  {:.1} / 5 s", progress * 5.)
        } else if playing {
            format!("Přehrávám  ·  {:.1} / 5 s", progress * 5.)
        } else if ready {
            "Test dokončen".into()
        } else if self.device_mic_muted() {
            "Ztlumeno na zařízení".into()
        } else if live {
            "Mikrofon je zapnutý".into()
        } else {
            "Mikrofon je vypnutý".into()
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 22.;
            settings_ui::heading(ui, "Test mikrofonu");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(msg).color(if live || recording || playing {
                    swatch().accent
                } else {
                    swatch().sub
                }));
            });
        });
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.), Sense::hover());
        ui.painter().rect_filled(r, 4, swatch().bg);
        let fill = if playing {
            progress
        } else if (live || recording) && !self.device_mic_muted() {
            level.sqrt().min(1.)
        } else {
            0.
        };
        if fill > 0.001 {
            ui.painter().rect_filled(
                Rect::from_min_size(r.min, vec2(r.width() * fill, r.height())),
                4,
                if level > 0.9 && !playing {
                    ROSE
                } else {
                    swatch().accent
                },
            );
        }
        if (live || recording || playing || ready)
            && let Some(message) = self.voice_settings.health.lock().unwrap().message()
        {
            ui.label(RichText::new(message).color(ROSE));
        }
        let width = ui.available_width().min(310.);
        if recording || playing {
            if ui
                .add_sized(
                    [width, TEXT_BOX_HEIGHT],
                    controls::secondary("Zastavit test"),
                )
                .clicked()
            {
                self.voice.trial = Trial::default();
            }
        } else {
            ui.horizontal(|ui| {
                let w = if ready { (width - 8.) / 2. } else { width };
                let title = if ready {
                    "Nahrát znovu"
                } else {
                    "Spustit test · 5 s"
                };
                if ui
                    .add_sized([w, TEXT_BOX_HEIGHT], controls::secondary(title))
                    .clicked()
                {
                    self.start_trial();
                }
                if ready
                    && ui
                        .add_sized([w, TEXT_BOX_HEIGHT], controls::secondary("Přehrát znovu"))
                        .clicked()
                    && let Err(e) = self.voice.trial.play(
                        self.auto_audio.port(&self.ports.speaker),
                        self.voice_settings.clone(),
                    )
                {
                    self.voice.message = format!("Přehrání selhalo. {e}");
                }
            });
        }
        let hint = if live {
            "Test tě v hovoru ztlumí. Po testu zapni mikrofon ručně."
        } else {
            if self.voice_settings.silent() {
                "Poslech je vypnutý. Před testem ho zapni v místnosti."
            } else {
                "Uslyšíš svůj hlas po filtraci. Nahrávka se při odchodu ze záložky smaže."
            }
        };
        ui.label(
            RichText::new(hint)
                .color(if live { swatch().accent } else { swatch().sub })
                .size(13.),
        );
    }

    fn output_options(&mut self, ui: &mut Ui) {
        let id = self.output_id();
        let old = id.and_then(|id| self.ports.output_icons.get(id)).copied();
        let mut choice = old;
        let state = self.listening();
        let index = devices(
            ui,
            "Výstupní zařízení",
            &self.voice.speakers,
            &self.voice.catalog,
            state.icon(),
            state.link,
            id.map(|_| &mut choice),
        );
        if let Some(id) = id
            && choice != old
        {
            let id = id.to_owned();
            if let Some(kind) = choice {
                self.ports.output_icons.insert(id, kind);
            } else {
                self.ports.output_icons.remove(&id);
            }
        }
        if let Some(index) = index
            && let Err(e) = self.set_speaker(index)
        {
            self.voice.message = format!("Výstup nelze přepnout. {e}");
        }
    }

    pub(super) fn voice_options(&mut self, ui: &mut Ui) {
        if let Err(e) = self.voice.trial.poll(
            self.auto_audio.port(&self.ports.speaker),
            self.voice_settings.clone(),
        ) {
            self.voice.message = e.to_string();
        }
        let mut settings = self.voice_settings.get();
        let active = self.voice.trial.active();
        let compact = ui.available_width() < 645.;
        let warning = match (self.device_mic_muted(), self.voice.output_mute.muted) {
            (true, true) => Some("Mikrofon i výstup jsou ztlumené na zařízení nebo ve Windows."),
            (true, false) => Some("Mikrofon je ztlumený na zařízení nebo ve Windows."),
            (false, true) => Some("Výstup je ztlumený na zařízení nebo ve Windows."),
            _ => None,
        };
        if self.voice_settings.waiting_for_output() {
            ui.colored_label(
                AMBER,
                "Poslech čeká na návrat zařízení. Jiný výstup můžeš vybrat ručně.",
            );
        } else if let Some(message) = warning {
            ui.colored_label(AMBER, message);
        }
        ui.columns(if compact { 1 } else { 2 }, |cols| {
            settings_ui::card(&mut cols[0], |ui| {
                ui.add_enabled_ui(!active, |ui| {
                    if let Some(index) = devices(
                        ui,
                        "Mikrofon",
                        &self.voice.mic,
                        &self.voice.catalog,
                        Icon::Mic,
                        self.mic_link(),
                        None,
                    ) {
                        self.set_microphone(index);
                    }
                });
                fader(ui, "Citlivost", &self.voice_settings.microphone, 200);
            });
            settings_ui::card(&mut cols[usize::from(!compact)], |ui| {
                ui.add_enabled_ui(!active, |ui| self.output_options(ui));
                fader(ui, "Hlasitost", &self.voice_settings.volume, 100);
            });
        });
        settings_ui::card(ui, |ui| self.trial_controls(ui));
        settings_ui::card(ui, |ui| {
            settings_ui::heading(ui, "Potlačení ruchu");
            ui.horizontal_wrapped(|ui| {
                for (mode, label) in [
                    (Noise::Off, "Vypnuto"),
                    (Noise::Mild, "Mírné"),
                    (Noise::Normal, "Střední"),
                    (Noise::Strong, "Silné"),
                    (Noise::Neural, "AI · RNNoise"),
                ] {
                    let selected = settings.noise == mode;
                    if ui
                        .add_sized(
                            [
                                if mode == Noise::Neural { 116. } else { 84. },
                                TEXT_BOX_HEIGHT,
                            ],
                            settings_ui::choice(label, selected),
                        )
                        .on_hover_text("Pokud hlas zní nepřirozeně, zkus mírnější potlačení.")
                        .clicked()
                    {
                        settings.noise = mode;
                    }
                }
            });
            if settings.noise == Noise::Neural {
                settings_ui::hint(
                    ui,
                    "RNNoise potlačuje okolní ruch přímo na tomto počítači. Výsledek si můžeš poslechnout v testu mikrofonu.",
                );
            }
            ui.separator();
            settings_ui::switch(ui, &mut settings.echo, "Potlačit ozvěnu")
                .on_hover_text("Omezí návrat zvuku z reproduktorů do mikrofonu.");
            settings_ui::switch(ui, &mut settings.peaks, "Omezit hlasité špičky a lupnutí")
                .on_hover_text("Po náhlé špičce se hlasitost postupně vrátí na původní úroveň.");
        });
        settings_ui::card(ui, |ui| self.voice_mix(ui));
        if !self.voice.message.is_empty() {
            ui.add(Label::new(RichText::new(&self.voice.message).color(ROSE)).truncate())
                .on_hover_text(&self.voice.message);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !active,
                    controls::secondary("Obnovit výchozí").min_size(vec2(165., TEXT_BOX_HEIGHT)),
                )
                .clicked()
            {
                self.voice.undo = Some((
                    settings,
                    self.voice_settings.mix.lock().unwrap().clone(),
                    self.voice_settings.microphone.load(Ordering::Relaxed),
                    self.voice_settings.volume.load(Ordering::Relaxed),
                    self.ports.clone(),
                ));
                settings = Settings::default();
                self.ports.output_icons.clear();
                if self.voice_settings.waiting_for_output() {
                    self.voice_settings.set_silent(true);
                }
                self.ports.auto_headphones = false;
                {
                    let mut mix = self.voice_settings.mix.lock().unwrap();
                    mix.automatic = true;
                    mix.spatial = false;
                }
                self.voice_settings.microphone.store(100, Ordering::Relaxed);
                self.voice_settings.volume.store(100, Ordering::Relaxed);
                if !self.voice.mic.ports.is_empty() {
                    self.set_microphone(0);
                }
                if !self.voice.speakers.ports.is_empty()
                    && let Err(e) = self.set_speaker(0)
                {
                    self.voice.message = format!("Výstup nelze přepnout. {e}");
                }
            }
            if ui
                .add_enabled(
                    !active,
                    controls::secondary("Znovu načíst zařízení")
                        .min_size(vec2(165., TEXT_BOX_HEIGHT)),
                )
                .clicked()
            {
                self.scan_audio();
            }
            if self.voice.undo.is_some()
                && ui
                    .add_enabled(!active, controls::secondary("Vrátit reset"))
                    .clicked()
                && let Some((before, mix, mic, vol, ports)) = self.voice.undo.take()
            {
                settings = before;
                self.ports.output_icons = ports.output_icons;
                self.ports.auto_headphones = ports.auto_headphones;
                *self.voice_settings.mix.lock().unwrap() = mix;
                self.voice_settings.microphone.store(mic, Ordering::Relaxed);
                self.voice_settings.volume.store(vol, Ordering::Relaxed);
                let mic = self.voice.mic.ports.iter().position(|p| *p == ports.mic);
                if let Some(i) = mic {
                    self.set_microphone(i);
                }
                if let Some(j) = self
                    .voice
                    .speakers
                    .ports
                    .iter()
                    .position(|p| *p == ports.speaker)
                {
                    if let Err(e) = self.set_speaker(j) {
                        self.voice.message = e.to_string();
                    }
                } else {
                    self.voice.message = "Původní výstup není dostupný.".into();
                }
                if mic.is_none() {
                    self.voice.message = "Původní mikrofon není dostupný.".into();
                }
                self.auto_audio = AutoAudio::default();
                self.voice.links.refresh();
            }
        });
        self.automatic_options(ui, active);
        settings_ui::card(ui, |ui| {
            settings_ui::switch(
                ui,
                &mut self.preferences.auto_listen,
                "Připojit se k poslechu při zahájení hovoru",
            );
            settings_ui::hint(
                ui,
                "Platí jen pro otevřený chat. Mikrofon i Push to Talk zůstanou zablokované do ručního zapnutí.",
            );
        });
        self.voice_settings.set(settings);
        if self.voice.trial.active() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}
