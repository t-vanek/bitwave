//! Personal overrides belong to a room, never to its invitation or its peers.
use super::*;
use crate::net::{
    archive::Hash,
    history::{
        Saved,
        ambience::{Accent, Chime, Choice, Messages, Mode, Pattern, Theme},
    },
};
use settings_ui::{card, heading, hint};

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
        for (mine, label) in [(false, "Sejdeme se v osm?"), (true, "Platí, těším se!")] {
            let b = rect(
                if mine {
                    r.left() + 12.
                } else {
                    r.right() - 167.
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
    Look,
    Alerts,
    Audio,
    Ambient,
    Video,
    Shared,
}
#[derive(Default)]
pub(super) struct Editor {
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
            true,
            format!("Nastavení místnosti {name}"),
        )
    });
    let active = resp.hovered() || resp.has_focus();
    if !visible && !active {
        return resp.clicked();
    }
    if active {
        ui.painter().rect_filled(r, radius(8), swatch().action);
    }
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
        self.scan_room_video();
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
        if section == Section::Shared {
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
                if let Some(key) = self.my_room_key()
                    && ui.link("Upravit popis, banner a zvuk vstupu →").clicked()
                {
                    self.request_room_action(room_settings::Action::Card(
                        crate::net::custom::Slot::Profile(key),
                    ));
                }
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
                    spell::room_shortcuts(&mut self.spellbook, ui, room)
                });
            }
            return;
        }
        let default = self.global_choice();
        let base = self.preferences.look;
        let mut editor = std::mem::take(&mut self.preferences.editor);
        ui.horizontal(|ui| {
            hint(ui, "Výchozí volby se řídí nastavením aplikace.");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Obnovit výchozí na této kartě").clicked() {
                    let p = &mut editor.draft;
                    match section {
                        Section::Look => {
                            p.ignore_style = false;
                            p.quiet_pack = false;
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
                            p.adaptive = None;
                            p.auto_pip = None;
                        }
                        Section::Ambient => editor.choice = Default::default(),
                        Section::General | Section::Badge | Section::Access | Section::Shared => {}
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
                    ui.checkbox(&mut p.ignore_style, "Ignorovat společný vzhled a uvítání");
                    ui.checkbox(
                        &mut p.quiet_pack,
                        "Vypnout zvuky, které vybrali členové místnosti",
                    );
                    base.resolve(*p).preview(ui);
                    field(ui, "Motiv chatu", &mut p.theme, base.theme, theme_ui);
                    field(ui, "Zvýraznění", &mut p.accent, base.accent, accent_ui);
                    field(ui, "Vzor pozadí", &mut p.pattern, base.pattern, pattern_ui);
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
            Section::Video => self.room_video_ui(ui, p),
            Section::Ambient => ambient_ui(ui, &mut editor.choice, default),
            Section::General | Section::Badge | Section::Access | Section::Shared => {}
        }
        self.preferences.editor = editor;
    }
}
fn field<T: Copy>(
    ui: &mut Ui,
    label: &str,
    value: &mut Option<T>,
    base: T,
    edit: impl FnOnce(&mut Ui, &mut T),
) {
    ui.push_id(label, |ui| {
        ui.horizontal(|ui| {
            ui.add_sized(
                [149., 30.],
                Label::new(RichText::new(label).color(swatch().text)).halign(Align::Min),
            );
            let custom = value.is_some();
            let b = Button::new(
                RichText::new(if custom { "Vlastní" } else { "Výchozí" }).color(if custom {
                    swatch().accent
                } else {
                    swatch().sub
                }),
            )
            .fill(if custom {
                swatch().selected
            } else {
                swatch().field
            });
            if ui
                .add_sized([81., 28.], b)
                .on_hover_text(if custom {
                    "Převzít z aplikace"
                } else {
                    "Nastavit jen v této místnosti"
                })
                .clicked()
            {
                *value = if custom { None } else { Some(base) };
            }
            let mut shown = value.unwrap_or(base);
            ui.add_enabled_ui(value.is_some(), |ui| {
                ui.spacing_mut().slider_width = 235.;
                edit(ui, &mut shown);
            });
            if value.is_some() {
                *value = Some(shown);
            }
        });
    });
}
fn flag(ui: &mut Ui, label: &str, v: &mut Option<bool>, base: bool) {
    field(ui, label, v, base, |ui, n| {
        ui.selectable_value(n, true, "Zapnuto");
        ui.selectable_value(n, false, "Vypnuto");
    });
}
fn percent(ui: &mut Ui, label: &str, v: &mut Option<u8>, base: u8, top: u8) {
    field(ui, label, v, base, |ui, n| {
        ui.add(Slider::new(n, 0..=top).suffix(" %"));
    });
}
fn options<T: Copy + PartialEq>(ui: &mut Ui, value: &mut T, items: &[(T, &str)]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding.x = 7.;
        for &(item, title) in items {
            ui.selectable_value(value, item, title);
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
        theme_ui(ui, &mut look.theme);
        accent_ui(ui, &mut look.accent);
        pattern_ui(ui, &mut look.pattern);
        ui.add(
            Slider::new(&mut look.opacity, 0..=100)
                .text("Krytí vzoru")
                .suffix(" %"),
        );
        ui.add(
            Slider::new(&mut look.intensity, 0..=100)
                .text("Jas pozadí")
                .suffix(" %"),
        );
        settings_ui::switch(ui, &mut look.compact, "Kompaktní zprávy");
    });
}

impl BitWave {
    fn room_alert_ui(&self, ui: &mut Ui, p: &mut Personal) {
        let n = &mut p.notices;
        let g = self.alerts.prefs;
        card(ui, |ui| {
            heading(ui, "Ztišit oznámení");
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(!n.muted(), "Neztišovat").clicked() {
                    n.muted_until = 0;
                }
                for (title, hours) in [("1 hodinu", 1), ("8 hodin", 8), ("1 den", 24)] {
                    if ui.button(title).clicked() {
                        n.muted_until = chrono::Utc::now().timestamp() as u64 + hours * 3600;
                    }
                }
                if ui
                    .selectable_label(n.muted_until == u64::MAX, "Trvale")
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
            hint(ui, "Nepřečtené zprávy se počítají i při ztišení.");
        });
        card(ui, |ui| {
            heading(ui, "Zprávy a upozornění");
            field(ui, "Zprávy", &mut n.messages, g.messages, messages_ui);
            flag(ui, "Zobrazit oznámení", &mut n.visuals, g.visuals);
            flag(ui, "Náhled zprávy", &mut n.previews, g.previews);
            flag(ui, "Příchody a odchody", &mut n.presence, g.presence);
            hint(ui, "Při sdílení monitoru zůstává obsah oznámení skrytý.");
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
                "Připojit k hovoru",
                &mut p.auto_listen,
                self.preferences.auto_listen,
            );
            hint(
                ui,
                "Když někdo zahájí hovor v otevřeném chatu, připojíš se jen k poslechu.",
            );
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
    fn room_video_ui(&self, ui: &mut Ui, p: &mut Personal) {
        use crate::video::{Color, MIN_HEIGHT, RATES};
        let q = self.quality;
        let height = self
            .sharing
            .as_ref()
            .and_then(|s| *s.video.native.lock().unwrap())
            .or_else(|| self.gallery.as_ref().and_then(|g| g.native()))
            .or(self.preferences.native)
            .map(|(_, h)| h.min(8192) & !1)
            .unwrap_or(MIN_HEIGHT);
        let small_window = self.window_source() && height < MIN_HEIGHT;
        card(ui, |ui| {
            heading(ui, "Sdílení obrazovky · AV1");
            field(ui, "Rozlišení", &mut p.height, q.height, |ui, n| {
                if small_window {
                    ui.label("Automaticky podle velikosti okna");
                    return;
                }
                let mut v = (*n).min(height.max(MIN_HEIGHT));
                if ui
                    .add(
                        Slider::new(&mut v, MIN_HEIGHT..=height.max(MIN_HEIGHT))
                            .step_by(2.)
                            .suffix("p"),
                    )
                    .changed()
                {
                    *n = v & !1;
                }
            });
            field(ui, "Snímky za sekundu", &mut p.fps, q.fps, |ui, n| {
                for rate in RATES {
                    ui.selectable_value(n, rate, rate.to_string());
                }
            });
            field(ui, "Datový tok", &mut p.kbps, q.kbps, |ui, n| {
                let mut v = *n as f32 / 1000.;
                if ui
                    .add(Slider::new(&mut v, 0.5..=100.).step_by(0.5).suffix(" Mb/s"))
                    .changed()
                {
                    *n = (v * 1000.).round() as u32;
                }
            });
            field(ui, "Barvy", &mut p.color, q.color, |ui, v| {
                for c in [Color::Sdr8, Color::Sdr10, Color::Hdr10] {
                    ui.selectable_value(v, c, c.label());
                }
            });
            flag(ui, "Adaptivní tok", &mut p.adaptive, q.adaptive);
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
            let mut effective = p.quality(q);
            if small_window {
                effective.height = height;
            }
            ui.colored_label(
                swatch().accent,
                format!("{}  ·  {}", effective.label(), effective.color.label()),
            );
            hint(
                ui,
                "Výsledný obraz omezí rozlišení zdroje, schopnosti zařízení a síť. Zdroj i souhlas se sdílením zvuku vybíráš při každém spuštění.",
            );
        });
    }
}
fn ambient_ui(ui: &mut Ui, c: &mut Choice, base: Choice) {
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
        ui.add_enabled_ui(c.mode == Mode::Custom, |ui| {
            ambience::tiles(ui, &mut current.track, current.mode == Mode::Quiet);
            ui.add(
                Slider::new(&mut current.volume, 0..=100)
                    .suffix(" %")
                    .text("Hlasitost"),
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
