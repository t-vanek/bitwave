//! Personal overrides belong to a room, never to its invitation or its peers.
use super::*;
use crate::net::{
    archive::Hash,
    history::{
        Saved,
        ambience::{Accent, Chime, Choice, Messages, Mode, Pattern, Theme},
    },
};
use settings_ui::{card, choice, choose, heading, hint, slider};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Look {
    pub theme: Theme,
    pub pattern: Pattern,
    pub opacity: u8,
    pub accent: Accent,
    pub intensity: u8,
    pub compact: bool,
}
impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::Midnight,
            pattern: Pattern::Plain,
            opacity: 12,
            accent: Accent::Mint,
            intensity: 100,
            compact: false,
        }
    }
}
impl Look {
    pub fn resolve(self, p: Personal) -> Self {
        Self {
            theme: p.theme.unwrap_or(self.theme),
            pattern: p.pattern.unwrap_or(self.pattern),
            opacity: p.opacity.unwrap_or(self.opacity).min(100),
            accent: p.accent.unwrap_or(self.accent),
            compact: p.compact.unwrap_or(self.compact),
            intensity: p.intensity.unwrap_or(self.intensity).min(100),
        }
    }
    pub fn ink(self) -> Color32 {
        match self.accent {
            Accent::Mint => swatch().accent,
            Accent::Blue => Color32::from_rgb(124, 193, 255),
            Accent::Amber => Color32::from_rgb(255, 200, 112),
            Accent::Rose => Color32::from_rgb(255, 148, 185),
        }
    }
    pub fn background(self) -> Color32 {
        let color = match self.theme {
            Theme::Midnight => swatch().bg,
            Theme::Ocean => Color32::from_rgb(10, 36, 49),
            Theme::Plum => Color32::from_rgb(40, 23, 52),
            Theme::Graphite => Color32::from_rgb(31, 32, 35),
        };
        Color32::BLACK.lerp_to_gamma(color, self.intensity as f32 / 100.)
    }
    pub fn bubble(self, mine: bool) -> Color32 {
        if mine && self.accent == Accent::Mint && self.theme == Theme::Midnight {
            return swatch().selected;
        }
        if mine {
            self.background().lerp_to_gamma(self.ink(), 0.19)
        } else if self.theme == Theme::Midnight {
            swatch().card
        } else {
            self.background().lerp_to_gamma(Color32::WHITE, 0.07)
        }
    }
    pub fn paint(self, painter: &Painter, r: Rect) {
        painter.rect_filled(r, radius(10), self.background());
        if self.pattern == Pattern::Plain || self.opacity == 0 || !r.is_finite() {
            return;
        }
        let p = painter.with_clip_rect(painter.clip_rect().intersect(r.shrink(2.)));
        let color = self.ink().gamma_multiply(self.opacity as f32 / 100.);
        let line = Stroke::new(1.0_f32, color);
        let step = if self.pattern == Pattern::Dots {
            36.
        } else {
            52.
        };
        let cols = (r.width() / step).ceil() as i32;
        let rows = (r.height() / step).ceil() as i32;
        if self.pattern == Pattern::Dots {
            for x in 0..cols {
                for y in 0..rows {
                    p.circle_filled(
                        r.min + vec2(x as f32 * step + 18., y as f32 * step + 18.),
                        1.4,
                        color,
                    );
                }
            }
        } else {
            for i in -rows..=cols {
                let x = r.left() + step * i as f32;
                p.line_segment([pos2(x, r.top()), pos2(x + r.height(), r.bottom())], line);
                if self.pattern == Pattern::Lattice {
                    p.line_segment([pos2(x, r.bottom()), pos2(x + r.height(), r.top())], line);
                }
            }
        }
    }
    fn preview(self, ui: &mut Ui) {
        let (r, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), if self.compact { 88. } else { 104. }),
            Sense::hover(),
        );
        let p = ui.painter();
        self.paint(p, r);
        self.preview_messages(ui, r);
    }
    pub(super) fn preview_messages(self, ui: &Ui, r: Rect) {
        let p = ui.painter();
        for (mine, label) in [(false, "Sejdeme se v osm?"), (true, "Platí, těším se!")] {
            let b = rect(
                if mine {
                    r.right() - 167.
                } else {
                    r.left() + 12.
                },
                if mine { r.bottom() - 43. } else { 9. + r.top() },
                155.,
                34.,
            );
            p.rect_filled(b, radius(10), self.bubble(mine));
            center(
                p,
                b.center(),
                label,
                14.,
                if mine { self.ink() } else { swatch().text },
            );
        }
    }
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    #[default]
    General,
    Badge,
    Access,
    Moderation,
    Look,
    Alerts,
    Audio,
    Ambient,
    Video,
    Shared,
}
#[derive(Default)]
pub(super) struct Editor {
    pub advanced_video: bool,
    pub confirm: Option<room_settings::Action>,
    pub initial: (Personal, Choice),
    pub studio: studio::Studio,
    pub detached: Option<(Hash, String)>,
    pub section: Section,
    pub draft: Personal,
    pub image: portraits::Editor,
    pub choice: Choice,
    pub error: Option<String>,
}
pub(super) fn gear(ui: &Ui, r: Rect, id: impl std::hash::Hash, name: &str) -> bool {
    gear_when(ui, r, id, name, true)
}

pub(super) fn gear_when(
    ui: &Ui,
    r: Rect,
    id: impl std::hash::Hash,
    name: &str,
    visible: bool,
) -> bool {
    let resp = ui
        .interact(r, ui.id().with(("room-gear", id)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(format!("Nastavení místnosti · {name}"));
    resp.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            resp.enabled(),
            format!("Nastavení místnosti {name}"),
        )
    });
    let active = resp.hovered() || resp.has_focus() || resp.is_pointer_button_down_on();
    if !visible && !active {
        return resp.clicked();
    }
    let (fill, edge) = controls::interaction(&resp, Color32::TRANSPARENT, Color32::TRANSPARENT);
    panel(ui.painter(), r, 8, fill, edge);
    controls::reveal(ui.painter(), &resp, r);
    icon(
        ui.painter(),
        r.center(),
        Icon::Settings,
        if active {
            swatch().accent
        } else {
            swatch().sub
        },
    );
    resp.clicked()
}

impl BitWave {
    pub(super) fn edit_saved(&mut self, e: &Saved) {
        if !self.ticket.is_empty() && self.ticket == e.code {
            self.open_tab(Tab::Room);
            return;
        }
        if let Some(id) = self.hub.by_code(&e.code) {
            self.hub.settings(id);
            return;
        }
        let Some(key) = crate::net::identity::room_id(&e.code) else {
            self.error = "Místnost nelze rozpoznat.".into();
            return;
        };
        self.close_tabs();
        self.preferences.tab = Some(Tab::Room);
        self.preferences.editor.detached = Some((key, e.title.clone()));
        self.preferences.editor.section = Section::Look;
        self.prepare_personal();
    }
    pub(super) fn prepare_personal(&mut self) {
        let edit = &mut self.preferences.editor;
        if let Some((id, _)) = edit.detached {
            let store = &self.find.saved().ambiences;
            edit.draft = store.personal(id);
            edit.choice = store.get(id).unwrap_or_default();
        } else {
            edit.draft = self.local;
            edit.choice = self.effects.choice;
        }
        edit.initial = (edit.draft, edit.choice);
        edit.image = Default::default();
        edit.error = None;
    }
    pub(super) fn commit_personal(&mut self) -> anyhow::Result<()> {
        let edit = &self.preferences.editor;
        anyhow::ensure!(!edit.image.busy(), "Počkej na načtení obrázku místnosti.");
        let image = edit.image.change.as_deref();
        let (next, choice) = (edit.draft, edit.choice);
        let detached = edit.detached.as_ref().map(|(id, _)| *id);
        if let Some(key) = detached.or(self.effects.room_key) {
            let store = &mut self.find.saved().ambiences;
            if image.is_some()
                || store.personal(key) != next
                || store.get(key).unwrap_or_default() != choice
            {
                store.save_personal(key, next, choice, image)?;
            }
        } else if let Some(pixels) = image {
            self.find.rooms.temporary_icon = (!pixels.is_empty()).then(|| pixels.into());
        }
        if detached.is_some() {
            return Ok(());
        }
        if self.local.audio.ptt.unwrap_or(self.keys.config.ptt)
            != next.audio.ptt.unwrap_or(self.keys.config.ptt)
            && self.call.is_some()
        {
            self.stop_mic();
            self.keys.blocked = true;
        }
        let quality = next.quality(self.quality);
        if let Some(share) = &self.sharing
            && quality != self.local.quality(self.quality)
        {
            share.configure(quality);
        }
        self.local = next;
        self.alerts.room = next.notices;
        self.effects.choice = choice;
        if self.call.is_some() {
            self.register_keys();
        }
        self.sync_room_audio();
        Ok(())
    }
    pub(super) fn personal_options(&mut self, ui: &mut Ui) {
        self.preferences.editor.image.poll(ui.ctx());
        let section = self.preferences.editor.section;
        if section == Section::Moderation {
            self.moderation_options(ui);
            return;
        }
        if section == Section::Shared {
            self.studio_options(ui);
            return;
        }
        if section == Section::Badge
            && let Some(me) = self.my_room_key()
        {
            self.preferences.editor.section = Section::Shared;
            self.preferences
                .editor
                .studio
                .select(&self.media.board, crate::net::custom::Slot::Profile(me));
            self.studio_options(ui);
            return;
        }
        if section == Section::Badge {
            card(ui, |ui| {
                heading(ui, "Moje jméno a avatar");
                hint(
                    ui,
                    "Po zveřejnění uvidí členové nové jméno a avatar i u tvých dřívějších zpráv.",
                );
                self.badge_settings(ui);
            });
            return;
        }
        if section == Section::Access {
            self.room_access(ui);
            return;
        }
        if section == Section::General {
            self.room_options(ui);
            if let Some(room) = self.effects.room_key {
                card(ui, |ui| {
                    hint(
                        ui,
                        "Textové zkratky se ukládají hned. Zahození ostatních změn je nevrátí.",
                    );
                    spell::room_shortcuts(&mut self.spellbook, ui, room)
                });
            }
            return;
        }
        let base = self.preferences.look;
        let mut editor = std::mem::take(&mut self.preferences.editor);
        ui.horizontal(|ui| {
            if matches!(section, Section::Look | Section::Ambient) {
                hint(
                    ui,
                    if editor.detached.is_some() {
                        "Offline · bez společných voleb místnosti."
                    } else {
                        "Vlastní volby mají přednost."
                    },
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.action_button("Obnovit výchozí na této kartě").clicked() {
                    let p = &mut editor.draft;
                    match section {
                        Section::Look => {
                            p.ignore_style = false;

                            p.theme = None;
                            p.pattern = None;
                            p.opacity = None;
                            p.accent = None;
                            p.intensity = None;
                            p.compact = None;
                            p.reduced_motion = None;
                            editor.image = Default::default();
                            editor.image.change = Some(Vec::new());
                        }
                        Section::Audio => {
                            p.audio = Default::default();
                            p.auto_listen = None;
                        }
                        Section::Alerts => p.notices = Default::default(),
                        Section::Video => {
                            p.height = None;
                            p.fps = None;
                            p.kbps = None;
                            p.color = None;
                            p.codec = None;
                            p.encoder = None;
                            p.set_mode_override(None);
                            p.auto_pip = None;
                        }
                        Section::Ambient => {
                            editor.choice = Default::default();
                            p.quiet_pack = false;
                        }
                        Section::General | Section::Badge | Section::Moderation | Section::Access | Section::Shared => {}
                    }
                }
            });
        });
        let p = &mut editor.draft;
        match section {
            Section::Look => {
                card(ui, |ui| {
                    self.edit_room_icon(
                        ui,
                        &mut editor.image,
                        editor.detached.as_ref().map(|(key, _)| *key),
                    )
                });
                card(ui, |ui| {
                    let mut common = !p.ignore_style;
                    if settings_ui::switch(ui, &mut common, "Použít společný vzhled a uvítání")
                        .changed()
                    {
                        p.ignore_style = !common;
                    }
                    let shared = self.draft_style(p, editor.detached.is_some());
                    let base = shared.map_or(base, |s| studio::shared_look(base, s));
                    base.resolve(*p).preview(ui);
                    inherited_field(
                        ui,
                        "Motiv chatu",
                        &mut p.theme,
                        base.theme,
                        shared.is_some_and(|s| s.theme.is_some()),
                        |ui, value, _| theme_ui(ui, value),
                    );
                    inherited_field(
                        ui,
                        "Zvýraznění",
                        &mut p.accent,
                        base.accent,
                        shared.is_some_and(|s| s.accent.is_some()),
                        |ui, value, _| accent_ui(ui, value),
                    );
                    inherited_field(
                        ui,
                        "Vzor pozadí",
                        &mut p.pattern,
                        base.pattern,
                        shared.is_some_and(|s| s.pattern.is_some()),
                        |ui, value, _| pattern_ui(ui, value),
                    );
                    percent(ui, "Krytí vzoru", &mut p.opacity, base.opacity, 100);
                    percent(ui, "Jas pozadí", &mut p.intensity, base.intensity, 100);
                    flag(ui, "Kompaktní zprávy", &mut p.compact, base.compact);
                    flag(
                        ui,
                        "Omezit pohyb",
                        &mut p.reduced_motion,
                        self.alerts.prefs.reduced_motion,
                    );
                });
            }
            Section::Alerts => self.room_alert_ui(ui, p),
            Section::Audio => self.room_audio_ui(ui, p),
            Section::Video => self.room_video_ui(ui, p, &mut editor.advanced_video),
            Section::Ambient => {
                settings_ui::switch(
                    ui,
                    &mut p.quiet_pack,
                    "Ztišit zvuky vybrané členy místnosti",
                );
                let (default, shared) = self.ambient_base(p, editor.detached.is_some());
                ambient_ui(ui, &mut editor.choice, default, shared);
                let effective = editor.choice.resolve(default);
                let allowed = effective.volume > 0
                    && !self.voice_settings.silent()
                    && self.room.sharing.is_none()
                    && !self.requesting
                    && !self.remote_media()
                    && self.social.audio.is_none();
                if ui.add_enabled(allowed,controls::secondary(if self.effects.preview{"Zastavit ukázku"}else{"Poslechnout · 5 s"})).on_disabled_hover_text("Zkontroluj hlasitost a poslech. Ukázka není dostupná při sdílení nebo jiném hovoru.").clicked(){
                    self.effects.preview = !self.effects.preview;
                    self.preferences.nav.sample_until=self.effects.preview.then(||Instant::now()+Duration::from_secs(5));
                    ui.ctx().request_repaint_after(Duration::from_secs(5));
                }
            }
            Section::General | Section::Badge | Section::Moderation | Section::Access | Section::Shared => {}
        }
        self.preferences.editor = editor;
    }
}
pub(super) fn notice_summary(
    ui: &mut Ui,
    n: crate::net::history::ambience::Notices,
    g: alerts::settings::Preferences,
) {
    // The global exception list always shows each room's effective settings.
    notice_details(ui, n, g, false);
}
fn notice_details(
    ui: &mut Ui,
    n: crate::net::history::ambience::Notices,
    g: alerts::settings::Preferences,
    collapsible: bool,
) {
    let messages = n.messages.unwrap_or(g.messages);
    let visual = n.visuals.unwrap_or(g.visuals) && !n.muted() && messages != Messages::None;
    let on = |yes| if yes { "ano" } else { "ne" };
    let kind = if n.muted() {
        "Ztišeno"
    } else {
        match messages {
            Messages::All => "Všechny zprávy",
            Messages::Mentions => "Zmínky a odpovědi",
            Messages::None => "Žádné zprávy",
        }
    };
    let summary = |ui: &mut Ui| {
        hint(
            ui,
            &format!(
                "{}  ·  V aplikaci {}  ·  Windows {}  ·  Odznaky {}  ·  Náhled {}  ·  Příchody {}",
                kind,
                on(visual),
                on(visual && g.visuals && g.windows_toasts),
                on(visual && g.visuals && (g.taskbar_badge || g.tray_badge)),
                on(visual && n.previews.unwrap_or(g.previews)),
                on(!n.muted()
                    && n.visuals.unwrap_or(g.visuals)
                    && n.presence.unwrap_or(g.presence))
            ),
        );
    };
    if visual && !g.previews && n.previews == Some(true) {
        ui.colored_label(
            ROSE,
            "Tato výjimka dovoluje ukázat text zprávy i přes skrytí náhledů v aplikaci.",
        );
    }
    if collapsible {
        hint(ui, "Při sdílení monitoru zůstává obsah oznámení skrytý.");
        ui.collapsing("Jak budou oznámení fungovat", summary);
    } else {
        summary(ui);
    }
}
trait Inherited: Copy {
    fn display(self, label: &str) -> String;
}
macro_rules! names {
    ($t:ty,$($v:pat=>$s:literal),+) => {impl Inherited for $t {fn display(self,_:&str)->String{match self{$($v=>$s),+}.to_owned()}}};
}
names!(bool,true=>"Zapnuto",false=>"Vypnuto");
names!(Theme,Theme::Midnight=>"Dle motivu",Theme::Plum=>"Švestka",Theme::Graphite=>"Grafit",Theme::Ocean=>"Oceán");
names!(Accent,Accent::Mint=>"Dle motivu",Accent::Amber=>"Jantar",Accent::Blue=>"Modrá",Accent::Rose=>"Růže");
names!(Pattern,Pattern::Plain=>"Čisté",Pattern::Dots=>"Tečky",Pattern::Lattice=>"Mřížka",Pattern::Lines=>"Linky");
names!(Messages,Messages::All=>"Všechny",Messages::Mentions=>"Zmínky a odpovědi",Messages::None=>"Žádné");
names!(Chime,Chime::Message=>"Zpráva",Chime::Join=>"Příchod",Chime::Connect=>"Spojení",Chime::Listen=>"Poslech");
use crate::audio::Noise;
names!(Noise,Noise::Off=>"Vypnuto",Noise::Mild=>"Mírné",Noise::Normal=>"Střední",Noise::Strong=>"Silné",Noise::Neural=>"RNNoise");
impl Inherited for crate::video::EncoderChoice {
    fn display(self, _: &str) -> String {
        self.label().into()
    }
}
impl Inherited for crate::video::VideoCodec {
    fn display(self, _: &str) -> String {
        self.label().into()
    }
}
impl Inherited for crate::video::Color {
    fn display(self, _: &str) -> String {
        self.label().into()
    }
}
impl Inherited for crate::metrics::RateMode {
    fn display(self, _: &str) -> String {
        self.label().into()
    }
}
impl Inherited for u32 {
    fn display(self, label: &str) -> String {
        match label {
            "Rozlišení" => format!("{}p", self),
            "Snímky za sekundu" => format!("{} FPS", self),
            _ => format!("{} Mb/s", performance::bitrate_number(self)),
        }
    }
}
impl Inherited for u8 {
    fn display(self, label: &str) -> String {
        if label == "Snímky za sekundu" {
            format!("{} FPS", self)
        } else {
            format!("{} %", self)
        }
    }
}
fn field<T: Inherited>(
    ui: &mut Ui,
    label: &str,
    value: &mut Option<T>,
    base: T,
    edit: impl FnOnce(&mut Ui, &mut T),
) {
    inherited_field(ui, label, value, base, false, |ui, value, _| {
        edit(ui, value)
    });
}
fn inherited_field<T: Inherited>(
    ui: &mut Ui,
    label: &str,
    value: &mut Option<T>,
    base: T,
    shared: bool,
    edit: impl FnOnce(&mut Ui, &mut T, Id),
) {
    ui.push_id(label, |ui| {
        ui.horizontal(|ui| {
            let title_width = 149.;
            let title_id = ui
                .allocate_ui_with_layout(
                    vec2(title_width, TEXT_BOX_HEIGHT),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_min_width(title_width);
                        ui.add(
                            Label::new(RichText::new(label).color(swatch().text))
                                .wrap()
                                .halign(Align::Min),
                        )
                        .id
                    },
                )
                .inner;
            let custom = value.is_some();
            let b = choice(if custom { "Vrátit" } else { "Změnit" }, custom);
            let action = match (custom, shared) {
                (true, true) => "Převzít z místnosti",
                (true, false) => "Převzít z aplikace",
                _ => "Nastavit jen v této místnosti",
            };
            let hit = ui
                .add_sized([81., TEXT_BOX_HEIGHT], b)
                .on_hover_text(format!("{label} · {action}"));
            hit.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::Button,
                    ui.is_enabled(),
                    format!("{label} · {action}"),
                )
            });
            if hit.clicked() {
                *value = if custom { None } else { Some(base) };
            }
            if let Some(shown) = value {
                ui.spacing_mut().slider_width = (ui.available_width() - 93.).clamp(90., 235.);
                ui.horizontal_wrapped(|ui| edit(ui, shown, title_id));
            } else {
                ui.label(
                    RichText::new(format!(
                        "{} · {}",
                        if shared { "Z místnosti" } else { "Z aplikace" },
                        base.display(label)
                    ))
                    .color(swatch().text),
                );
            }
        });
    });
}
fn flag(ui: &mut Ui, label: &str, v: &mut Option<bool>, base: bool) {
    inherited_field(ui, label, v, base, false, |ui, n, title_id| {
        let state = n.display(label);
        settings_ui::inline_switch(ui, n, &state).labelled_by(title_id);
    });
}
fn percent(ui: &mut Ui, label: &str, v: &mut Option<u8>, base: u8, top: u8) {
    inherited_field(ui, label, v, base, false, |ui, n, title| {
        ui.add(slider(Slider::new(n, 0..=top).suffix(" %")))
            .labelled_by(title);
    });
}
fn options<T: Copy + PartialEq>(ui: &mut Ui, value: &mut T, items: &[(T, &str)]) {
    ui.horizontal_wrapped(|ui| {
        for &(item, title) in items {
            choose(ui, value, item, title);
        }
    });
}
fn pattern_ui(ui: &mut Ui, v: &mut Pattern) {
    options(
        ui,
        v,
        &[
            (Pattern::Plain, "Čisté"),
            (Pattern::Lines, "Linky"),
            (Pattern::Dots, "Tečky"),
            (Pattern::Lattice, "Mřížka"),
        ],
    );
}
fn theme_ui(ui: &mut Ui, v: &mut Theme) {
    options(
        ui,
        v,
        &[
            (Theme::Midnight, "Dle motivu"),
            (Theme::Ocean, "Oceán"),
            (Theme::Plum, "Švestka"),
            (Theme::Graphite, "Grafit"),
        ],
    );
}
fn accent_ui(ui: &mut Ui, v: &mut Accent) {
    options(
        ui,
        v,
        &[
            (Accent::Mint, "Dle motivu"),
            (Accent::Blue, "Modrá"),
            (Accent::Amber, "Jantar"),
            (Accent::Rose, "Růže"),
        ],
    );
}
pub(super) fn messages_ui(ui: &mut Ui, v: &mut Messages) {
    options(
        ui,
        v,
        &[
            (Messages::All, "Všechny"),
            (Messages::Mentions, "Zmínky a odpovědi"),
            (Messages::None, "Žádné"),
        ],
    );
}
pub(super) fn chime_ui(ui: &mut Ui, v: &mut Chime) {
    options(
        ui,
        v,
        &[
            (Chime::Message, "Zpráva"),
            (Chime::Join, "Příchod"),
            (Chime::Connect, "Spojení"),
            (Chime::Listen, "Poslech"),
        ],
    );
}
pub(super) fn defaults(ui: &mut Ui, look: &mut Look) {
    card(ui, |ui| {
        heading(ui, "Výchozí vzhled chatu");
        look.preview(ui);
        ui.label("Motiv chatu");
        theme_ui(ui, &mut look.theme);
        ui.label("Zvýraznění");
        accent_ui(ui, &mut look.accent);
        ui.label("Vzor pozadí");
        pattern_ui(ui, &mut look.pattern);
        settings_ui::slider_row(
            ui,
            "Krytí vzoru",
            Slider::new(&mut look.opacity, 0..=100).suffix(" %"),
        );
        settings_ui::slider_row(
            ui,
            "Jas pozadí",
            Slider::new(&mut look.intensity, 0..=100).suffix(" %"),
        );
        settings_ui::switch(ui, &mut look.compact, "Kompaktní zprávy");
    });
}

// Only the four values shown in the summary determine whether it is useful.
fn mixed_video_values(p: &Personal) -> bool {
    let custom = [
        p.height.is_some(),
        p.fps.is_some(),
        p.kbps.is_some(),
        p.color.is_some(),
        p.codec.is_some(),
        p.encoder.is_some(),
    ];
    custom.contains(&true) && custom.contains(&false)
}

impl BitWave {
    fn room_alert_ui(&self, ui: &mut Ui, p: &mut Personal) {
        let n = &mut p.notices;
        let g = self.alerts.prefs;
        card(ui, |ui| {
            heading(ui, "Ztišit oznámení");
            ui.horizontal_wrapped(|ui| {
                if ui.add(choice("Neztišovat", !n.muted())).clicked() {
                    n.muted_until = 0;
                }
                for (title, hours) in [("1 hodinu", 1), ("8 hodin", 8), ("1 den", 24)] {
                    if ui.add(choice(title, false)).clicked() {
                        n.muted_until = chrono::Utc::now().timestamp() as u64 + hours * 3600;
                    }
                }
                if ui
                    .add(choice("Trvale", n.muted_until == u64::MAX))
                    .clicked()
                {
                    n.muted_until = u64::MAX;
                }
            });
            if n.muted()
                && n.muted_until != u64::MAX
                && let Some(t) = chrono::DateTime::from_timestamp(n.muted_until as i64, 0)
            {
                ui.colored_label(
                    swatch().accent,
                    format!(
                        "Ztišeno do {}",
                        t.with_timezone(&chrono::Local).format("%d. %m. %H:%M")
                    ),
                );
            }
            if n.muted() {
                hint(ui, "Nepřečtené zprávy se počítají i při ztišení.");
            }
        });
        card(ui, |ui| {
            heading(ui, "Zprávy a upozornění");
            field(ui, "Zprávy", &mut n.messages, g.messages, messages_ui);
            flag(ui, "Zobrazit oznámení", &mut n.visuals, g.visuals);
            flag(ui, "Náhled zprávy", &mut n.previews, g.previews);
            flag(ui, "Příchody a odchody", &mut n.presence, g.presence);
            notice_details(ui, *n, g, true);
        });
        card(ui, |ui| {
            heading(ui, "Zvuky");
            percent(ui, "Hlasitost", &mut n.volume, g.volume, 100);
            flag(ui, "Nová zpráva", &mut n.message_sound, g.message_sound);
            field(ui, "Tón zprávy", &mut n.chime, g.chime, chime_ui);
            flag(
                ui,
                "Změny členství",
                &mut n.presence_sound,
                g.presence_sound,
            );
            flag(ui, "Vyzvánění", &mut n.ring, g.actions.ring);
            flag(ui, "Sdílení obrazovky", &mut n.share, g.actions.share);
        });
    }
    fn room_audio_ui(&self, ui: &mut Ui, p: &mut Personal) {
        use crate::audio::Noise;
        use std::sync::atomic::Ordering;
        let g = &self.voice_settings;
        let a = &mut p.audio;
        let f = g.get();
        let (automatic, spatial) = {
            let mix = g.mix.lock().unwrap();
            (mix.automatic, mix.spatial)
        };
        card(ui, |ui| {
            heading(ui, "Hlas a poslech");
            flag(
                ui,
                "Automaticky připojit k\u{a0}poslechu",
                &mut p.auto_listen,
                self.preferences.auto_listen,
            );
            if p.auto_listen.unwrap_or(self.preferences.auto_listen) {
                hint(
                    ui,
                    "Platí jen pro otevřený chat. Mikrofon i Push to Talk zůstanou vypnuté do ručního zapnutí.",
                );
            }
            percent(
                ui,
                "Poslech",
                &mut a.volume,
                g.volume.load(Ordering::Relaxed),
                100,
            );
            percent(
                ui,
                "Citlivost mikrofonu",
                &mut a.microphone,
                g.microphone.load(Ordering::Relaxed),
                200,
            );
            flag(ui, "Push to Talk", &mut a.ptt, self.keys.config.ptt);
            if a.ptt.unwrap_or(self.keys.config.ptt) && self.unavailable() {
                ui.colored_label(
                    ROSE,
                    "Nastav dostupnou zkratku Push to Talk v nastavení aplikace.",
                );
            }
            hint(
                ui,
                "Změna režimu Push to Talk při hovoru ztlumí mikrofon. Zapni ho ručně.",
            );
        });
        card(ui, |ui| {
            heading(ui, "Zpracování zvuku");
            field(ui, "Potlačení ruchu", &mut a.noise, f.noise, |ui, n| {
                options(
                    ui,
                    n,
                    &[
                        (Noise::Off, "Vyp."),
                        (Noise::Mild, "Mírné"),
                        (Noise::Normal, "Střední"),
                        (Noise::Strong, "Silné"),
                        (Noise::Neural, "RNNoise"),
                    ],
                )
            });
            flag(ui, "Potlačení ozvěny", &mut a.echo, f.echo);
            flag(ui, "Omezení špiček", &mut a.peaks, f.peaks);
            flag(ui, "Vyrovnání hlasů", &mut a.automatic, automatic);
            flag(ui, "Prostorový zvuk", &mut a.spatial, spatial);
        });
    }
    fn room_video_ui(&mut self, ui: &mut Ui, p: &mut Personal, advanced: &mut bool) {
        use crate::video::{Color, RATES};
        let q = self.quality;
        let profile = self.video_profile(ui.ctx(), p.quality(q));
        card(ui, |ui| {
            heading(ui, "Sdílení obrazovky");
            if mixed_video_values(p) {
                let effective = p.quality(q);
                ui.colored_label(
                    swatch().accent,
                    format!(
                        "Pro tuto místnost · {} · {} · {} · {}",
                        effective.codec.label(),
                        effective.encoder.label(),
                        effective.label(),
                        effective.color.label()
                    ),
                );
            }
            field(ui, "Rozlišení", &mut p.height, q.height, |ui, n| {
                resolution::slider(ui, n, &profile);
            });
            let current = p.quality(q);
            field(ui, "Snímky za sekundu", &mut p.fps, q.fps, |ui, n| {
                for rate in RATES {
                    let color = if current.codec.supports(current.color) {
                        current.color
                    } else {
                        Color::Sdr8
                    };
                    ui.add_enabled_ui(profile.rate_ok(current.height, color, rate), |ui| {
                        choose(ui, n, rate, rate.to_string())
                    })
                    .inner
                    .on_disabled_hover_text("Frekvenci omezuje zdroj nebo enkodér.");
                }
            });
            settings_ui::switch(ui, advanced, "Pokročilé nastavení obrazu");
            if !*advanced {
                hint(ui, "Kodek, enkodér, datový tok a barvy");
                return;
            }
            field(ui, "Kodek", &mut p.codec, q.codec, |ui, value| {
                for kind in crate::video::VideoCodec::ALL {
                    choose(ui, value, kind, kind.label());
                }
            });
            let current = p.quality(q);
            field(ui, "Enkodér", &mut p.encoder, q.encoder, |ui, value| {
                Self::encoder_options(ui, current.codec, value);
            });
            inherited_field(
                ui,
                "Datový tok",
                &mut p.kbps,
                q.kbps,
                false,
                performance::bitrate_slider,
            );
            if !current.codec.supports(Color::Sdr10) {
                hint(
                    ui,
                    "Tento kodek používá SDR 8 bitů. Volba barev pro ostatní kodeky zůstane uložená.",
                );
            } else {
                field(ui, "Barvy", &mut p.color, q.color, |ui, v| {
                    for c in [Color::Sdr8, Color::Sdr10, Color::Hdr10] {
                        ui.add_enabled_ui(
                            current.codec.supports(c) && profile.color_ok(current.height, c),
                            |ui| choose(ui, v, c, c.label()),
                        )
                        .inner
                        .on_disabled_hover_text(
                            "Tento kodek používá SDR 8 bitů. Další režimy závisí na GPU a nastavení HDR.",
                        );
                    }
                });
            }
            let mut custom = p.mode_override();
            field(ui, "Režim toku", &mut custom, q.mode(), performance::modes);
            if custom != p.mode_override() {
                p.set_mode_override(custom);
            }
            hint(ui, p.quality(q).mode().hint());
            if let Ok(offer) = profile.output(p.quality(q))
                && let Some(kbps) = performance::recommend(ui, offer, p.quality(q).kbps)
            {
                p.kbps = Some(kbps);
            }
            let requested = p.quality(q);
            profile.details(ui, requested);
            match profile.output(requested) {
                Ok(mode) => {
                    let (w, h) = mode.dimensions();
                    ui.colored_label(
                        swatch().accent,
                        format!("{w} × {h}  ·  {}", mode.apply(requested).label()),
                    );
                }
                Err(reason) => {
                    if profile.native.is_some() {
                        hint(ui, reason);
                    }
                }
            }
        });
        card(ui, |ui| {
            flag(
                ui,
                "Obraz v obraze",
                &mut p.auto_pip,
                self.preferences.auto_pip,
            );
            hint(
                ui,
                "Při minimalizaci se sledovaný přenos otevře v plovoucím okně.",
            );
            hint(
                ui,
                "Výsledný obraz omezí rozlišení zdroje, schopnosti zařízení a síť. Zdroj i souhlas se sdílením zvuku vybíráš při každém spuštění.",
            );
        });
    }
}
impl BitWave {
    fn draft_style(&self, p: &Personal, detached: bool) -> Option<&crate::net::custom::Style> {
        if detached || p.ignore_style || !self.in_room() {
            return None;
        }
        self.media.board.style()
    }
    pub(super) fn ambient_base(&self, p: &Personal, detached: bool) -> (Choice, bool) {
        let mut base = self.global_choice();
        if !p.quiet_pack
            && let Some(i) = self.draft_style(p, detached).and_then(|s| s.ambience)
        {
            base.track = crate::audio::Soundscape::ALL[i as usize];
            return (base, true);
        }
        (base, false)
    }
}
fn ambient_ui(ui: &mut Ui, c: &mut Choice, base: Choice, shared: bool) {
    card(ui, |ui| {
        heading(ui, "Zvukové pozadí");
        let effective = c.resolve(base);
        options(
            ui,
            &mut c.mode,
            &[
                (Mode::Inherit, "Výchozí"),
                (Mode::Custom, "Vlastní"),
                (Mode::Quiet, "Ticho"),
            ],
        );
        if c.mode == Mode::Custom && effective != *c {
            c.volume = effective.volume;
            c.track = effective.track;
        }
        let mut current = c.resolve(base);
        let source = if c.mode == Mode::Inherit {
            if shared && current.mode != Mode::Quiet {
                "Skladba z místnosti, hlasitost z aplikace"
            } else {
                "Z aplikace"
            }
        } else {
            "Pro tuto místnost"
        };
        ui.colored_label(
            swatch().accent,
            if current.mode == Mode::Quiet {
                format!("{source} · vypnuto")
            } else {
                format!(
                    "{source} · {} · {} %",
                    current.track.label().0,
                    current.volume
                )
            },
        );
        ui.add_enabled_ui(c.mode == Mode::Custom, |ui| {
            ambience::tiles(ui, &mut current.track, current.mode == Mode::Quiet);
            settings_ui::slider_row(
                ui,
                "Hlasitost",
                Slider::new(&mut current.volume, 0..=100).suffix(" %"),
            );
        });
        if c.mode == Mode::Custom {
            *c = current;
        }
        hint(
            ui,
            "Pozadí slyšíš jen ty. Při řeči a sdílení se automaticky ztiší.",
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn collapsed_room_notices_keep_the_privacy_warning_and_global_details() {
        let n = crate::net::history::ambience::Notices {
            previews: Some(true),
            ..Default::default()
        };
        let g = alerts::settings::Preferences {
            previews: false,
            visuals: true,
            messages: Messages::All,
            ..Default::default()
        };
        for room in [true, false] {
            let frame = Context::default().run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    if room {
                        notice_details(ui, n, g, true);
                    } else {
                        notice_summary(ui, n, g);
                    }
                });
            });
            let shown = |text: &str| {
                frame
                    .shapes
                    .iter()
                    .any(|e| matches!(&e.shape, Shape::Text(t) if t.galley.text().contains(text)))
            };
            assert!(shown("Tato výjimka dovoluje ukázat text zprávy"));
            assert_eq!(shown("V aplikaci ano"), !room);
            assert_eq!(shown("Jak budou oznámení fungovat"), room);
        }
    }

    #[test]
    fn room_encoder_can_override_and_restore_global_choice() {
        use crate::video::{EncoderChoice, Quality};
        let global=Quality { encoder:EncoderChoice::D3d12, ..Default::default() };
        let mut p=Personal::default();
        assert_eq!(p.quality(global).encoder,EncoderChoice::D3d12);
        p.encoder=Some(EncoderChoice::Auto);
        let saved=serde_json::to_string(&p).unwrap();
        let mut p:Personal=serde_json::from_str(&saved).unwrap();
        assert_eq!(p.quality(global).encoder,EncoderChoice::Auto);
        p.encoder=None;
        assert_eq!(p.quality(global),global);
    }

    #[test]
    fn video_summary_only_for_mixed_displayed_values() {
        for mask in 0..64 {
            let p = Personal {
                encoder: (mask & 32 != 0).then_some(crate::video::EncoderChoice::Cpu),
                height: (mask & 1 != 0).then_some(1080),
                fps: (mask & 2 != 0).then_some(60),
                kbps: (mask & 4 != 0).then_some(8_000),
                color: (mask & 8 != 0).then_some(crate::video::Color::Sdr8),
                codec: (mask & 16 != 0).then_some(crate::video::VideoCodec::H264),
                auto_pip: Some(true),
                adaptive: Some(false),
                ..Default::default()
            };
            assert_eq!(mixed_video_values(&p), mask != 0 && mask != 63);
        }
    }

    #[test]
    fn overrides_follow_only_unset_globals_and_never_change_them() {
        let mut a = BitWave::default();
        a.local.audio.volume = Some(27);
        a.local.audio.noise = Some(crate::audio::Noise::Neural);
        a.local.audio.ptt = Some(true);
        a.local.fps = Some(30);
        a.local.theme = Some(Theme::Ocean);
        a.sync_room_audio();
        a.voice_settings.volume.store(42, Ordering::Relaxed);
        a.quality.kbps = 27_000;
        a.preferences.look.accent = Accent::Amber;
        let look = a.preferences.look.resolve(a.local);
        assert_eq!((look.theme, look.accent), (Theme::Ocean, Accent::Amber));
        assert_eq!(a.local.quality(a.quality).fps, 30);
        assert_eq!(a.local.quality(a.quality).kbps, 27_000);
        assert_eq!(a.voice_settings.output_gain(), 0.27);
        assert_eq!(
            a.voice_settings.filters().noise,
            crate::audio::Noise::Neural
        );
        assert_eq!(a.voice_settings.get().noise, crate::audio::Noise::Normal);
        assert!(a.use_ptt() && !a.keys.config.ptt);
        a.local = Default::default();
        a.sync_room_audio();
        assert_eq!(a.voice_settings.output_gain(), 0.42);
        assert_eq!(a.voice_settings.filters(), a.voice_settings.get());
        assert_eq!(a.local.quality(a.quality).fps, 60);
        assert!(!a.use_ptt());
    }
}
