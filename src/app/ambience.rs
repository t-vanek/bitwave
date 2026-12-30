//! Local ambience picker. Room choices never travel with an invite.
use super::*;
use crate::{
    audio::Soundscape,
    net::history::ambience::{Choice, Mode},
};

impl BitWave {
    pub(super) fn ambient_blocked(&self) -> bool {
        self.room.sharing.is_some() || self.requesting || self.voice.trial.active()
    }

    pub(super) fn global_choice(&self) -> Choice {
        let p = self.alerts.prefs;
        Choice {
            mode: if p.drift { Mode::Custom } else { Mode::Quiet },
            track: p.soundscape,
            volume: p.drift_volume,
        }
    }
    pub(super) fn load_ambience(&mut self, code: &str) {
        let key = if self.find.ephemeral {
            None
        } else {
            crate::net::identity::room_id(code)
        };
        self.effects.room_key = key;
        self.local = key
            .map(|id| self.find.saved().ambiences.personal(id))
            .unwrap_or_default();
        self.alerts.room = self.local.notices;
        self.effects.choice = key
            .and_then(|id| self.find.saved().ambiences.get(id))
            .unwrap_or(Choice {
                mode: Mode::Inherit,
                ..self.global_choice()
            });
    }
    pub(super) fn playing_choice(&self) -> Choice {
        let default = self.global_choice();
        if self.effects.preview && self.preferences.tab == Some(Tab::Room) {
            let e = &self.preferences.editor;
            return e
                .choice
                .resolve(self.ambient_base(&e.draft, e.detached.is_some()).0);
        }
        if self.effects.preview && (self.effects.global || !self.in_room()) {
            default
        } else {
            self.effects
                .choice
                .resolve(self.ambient_base(&self.local, false).0)
        }
    }
    pub(super) fn ambient_options(&mut self, ui: &mut Ui) -> bool {
        let room = self.in_room();
        let global = self.global_choice();
        let mut dragging = false;
        settings_ui::card(ui, |ui| {
            ui.horizontal(|ui| {
                settings_ui::heading(ui, "Zvukové pozadí");
                if room {
                    ui.add_space(6.);
                    for (all, name) in [(false, "Tato místnost"), (true, "Všechny místnosti")] {
                        if ui
                            .add(settings_ui::choice(name, self.effects.global == all))
                            .clicked()
                        {
                            self.effects.global = all;
                            self.effects.preview = false;
                        }
                    }
                } else {
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
                    motion::waves(
                        ui,
                        r.with_min_x(r.right() - 122.),
                        self.drift_audible() && !self.alerts.prefs.reduced_motion,
                    );
                }
            });
            let local = room && !self.effects.global;
            let (room_base, shared_track) = self.ambient_base(&self.local, false);
            let base = if local { room_base } else { global };
            let old = if local { self.effects.choice } else { global };
            let mut choice = old;
            if local {
                ui.horizontal(|ui| {
                    for (mode, label) in [
                        (Mode::Inherit, "Výchozí"),
                        (Mode::Custom, "Vlastní"),
                        (Mode::Quiet, "Ticho"),
                    ] {
                        if ui
                            .add(settings_ui::choice(label, choice.mode == mode))
                            .clicked()
                        {
                            choice.mode = mode;
                            self.effects.preview = false;
                        }
                    }
                    let name = if self.find.ephemeral {
                        "Jen do odchodu"
                    } else {
                        self.find.title.as_str()
                    };
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
                    fit_text(ui.painter(), r, name, 13., swatch().sub);
                });
            } else {
                let mut enabled = choice.mode == Mode::Custom;
                if settings_ui::switch(ui, &mut enabled, "Přehrávat pozadí ve výchozím nastavení")
                    .changed()
                {
                    choice.mode = if enabled { Mode::Custom } else { Mode::Quiet };
                    self.effects.preview = false;
                }
            }
            let effective = choice.resolve(base);
            let mut selected = effective.track;
            let clicked = tiles(ui, &mut selected, local && choice.mode == Mode::Quiet);
            if clicked {
                choice.track = selected;
                choice.volume = effective.volume;
                if local {
                    choice.mode = Mode::Custom;
                }
                self.effects.preview = !local
                    && (!room
                        || choice.mode == Mode::Quiet
                        || self.effects.choice.mode != Mode::Inherit
                        || shared_track);
            }
            let playing = choice.resolve(base);
            let auto = room
                && playing.mode == Mode::Custom
                && (local || (self.effects.choice.mode == Mode::Inherit && !shared_track));
            let sharing = self.room.sharing.is_some() || self.requesting;
            let muted = self.voice_settings.silent();
            ui.horizontal(|ui| {
                const ACTION_WIDTH: f32 = 104.;
                let caption = ui.label("Hlasitost");
                settings_ui::fit_slider(ui, 64., ACTION_WIDTH);
                let mut volume = playing.volume;
                let slider = ui.add_enabled(
                    !local || choice.mode != Mode::Quiet,
                    settings_ui::slider(Slider::new(&mut volume, 0..=100).suffix(" %")),
                );
                let slider = slider.labelled_by(caption.id);
                dragging = slider.dragged();
                if slider.changed() {
                    if local {
                        choice.mode = Mode::Custom;
                        choice.track = playing.track;
                    }
                    choice.volume = volume;
                }
                if auto {
                    let audible = self.drift_audible();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.colored_label(
                            if audible {
                                swatch().accent
                            } else {
                                swatch().sub
                            },
                            if audible { "Hraje" } else { "Ztišeno" },
                        );
                    });
                } else if ui
                    .add_enabled(
                        self.effects.preview
                            || (volume > 0
                                && !sharing
                                && !muted
                                && (!local || choice.mode != Mode::Quiet)),
                        controls::secondary(if self.effects.preview {
                            "Zastavit"
                        } else {
                            "Poslechnout"
                        })
                        .min_size(vec2(ACTION_WIDTH, TEXT_BOX_HEIGHT)),
                    )
                    .clicked()
                {
                    self.effects.preview = !self.effects.preview;
                }
            });
            settings_ui::hint(
                ui,
                if sharing {
                    "Během sdílení obrazovky je pozadí ztišené."
                } else if muted {
                    "Poslech je vypnutý."
                } else if local && choice.mode == Mode::Quiet {
                    "Tady je ticho. Výběrem zvuku zapneš vlastní pozadí."
                } else if local && choice.mode == Mode::Inherit && shared_track {
                    "Skladbu určuje místnost, hlasitost přebíráš z aplikace. Úpravou vytvoříš vlastní volbu."
                } else if local && choice.mode == Mode::Inherit {
                    "Používáš výchozí nastavení. Výběr zvuku nebo hlasitosti ho změní jen tady."
                } else if local {
                    "Pozadí slyšíš jen ty. Při řeči a sdílení se automaticky ztiší."
                } else {
                    "Tuto volbu převezmou místnosti s režimem Výchozí. Zvuk slyšíš jen ty."
                },
            );
            if local {
                self.effects.choice = choice;
                if let Some(key) = self.effects.room_key {
                    let store = &mut self.find.saved().ambiences;
                    if choice != old {
                        store.change(key, choice);
                    }
                    if !dragging && store.error.is_none() {
                        store.flush();
                    }
                    if let Some(e) = &store.error {
                        ui.colored_label(ROSE, e);
                        if store.can_retry() && ui.action_button("Zkusit uložit znovu").clicked() {
                            store.flush();
                        }
                    }
                }
            } else {
                self.alerts.prefs.drift = choice.mode == Mode::Custom;
                self.alerts.prefs.drift_volume = choice.volume;
                self.alerts.prefs.soundscape = choice.track;
            }
            if let Some(e) = self.effects.output.error() {
                ui.colored_label(ROSE, format!("Pozadí nelze přehrát. {e}"));
                if ui.action_button("Zkusit přehrát znovu").clicked() {
                    self.effects.output = Default::default();
                }
            }
        });
        dragging
    }
}
pub(super) fn tiles(ui: &mut Ui, selected: &mut Soundscape, quiet: bool) -> bool {
    let mut clicked = false;
    let width = (ui.available_width() - 24.) / 4.;
    for row in Soundscape::ALL.chunks(4) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            for &track in row {
                let (r, response) = ui.allocate_exact_size(vec2(width, 91.), Sense::click());
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let (name, subtitle) = track.label();
                let active = !quiet && track == *selected;
                let p = ui.painter();
                let c = swatch();
                let (fill, edge) = controls::interaction(
                    &response,
                    if active { c.selected } else { c.input },
                    if active { c.accent } else { c.control_border() },
                );
                panel(p, r, 10, fill, edge);
                let sky = r.shrink(3.).with_max_y(r.top() + 43.);
                landscape(p, sky, track);
                controls::reveal(p, &response, r);
                if active {
                    let at = pos2(sky.right() - 14., sky.top() + 13.);
                    p.circle_filled(at, 10., swatch().accent);
                    icon(p, at, Icon::Check, swatch().ink);
                }
                text(
                    p,
                    r.left() + 10.,
                    r.top() + 57.,
                    name,
                    14.5,
                    if active {
                        swatch().accent
                    } else {
                        swatch().text
                    },
                );
                fit_text(
                    p,
                    rect(r.left() + 10., r.top() + 65., r.width() - 16., 19.),
                    subtitle,
                    12.,
                    swatch().sub,
                );
                response.widget_info(|| {
                    WidgetInfo::selected(WidgetType::RadioButton, ui.is_enabled(), active, name)
                });
                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    *selected = track;
                    clicked = true;
                }
            }
        });
    }
    clicked
}

fn landscape(p: &Painter, r: Rect, track: Soundscape) {
    use Soundscape::*;
    let p = p.with_clip_rect(p.clip_rect().intersect(r));
    let rgb = Color32::from_rgb;
    let (sky, light) = match track {
        Drift => (rgb(41, 36, 82), swatch().accent),
        Rainfall => (rgb(44, 63, 97), rgb(165, 211, 255)),
        Tide => (rgb(38, 109, 138), rgb(255, 230, 174)),
        Ember => (rgb(80, 34, 52), rgb(255, 156, 76)),
        Grove => (rgb(42, 91, 86), rgb(195, 237, 173)),
        Orbit => (rgb(33, 28, 69), IRIS),
        Brook => (rgb(41, 77, 91), rgb(120, 214, 238)),
        Neon => (rgb(59, 38, 92), rgb(255, 140, 200)),
    };
    p.rect_filled(r, 7, sky);
    let at = |x: f32, y: f32| pos2(r.left() + x * r.width(), r.top() + y * r.height());
    let line = |x, y, u, v, c| {
        p.line_segment([at(x, y), at(u, v)], Stroke::new(1_f32, c));
    };
    let tri = |a, b, c, tint| {
        p.add(Shape::convex_polygon(vec![a, b, c], tint, Stroke::NONE));
    };
    let wave = |base: f32, amp: f32, hz: f32, phase: f32, c: Color32| {
        p.add(Shape::line(
            (0..=44)
                .map(|i| {
                    let x = i as f32 / 44.;
                    at(x, base + amp * (x * hz + phase).sin())
                })
                .collect(),
            Stroke::new(1_f32, c),
        ));
    };
    match track {
        Drift => {
            for i in 0..10 {
                let k = i as f32 / 10.;
                wave(
                    0.5,
                    0.28,
                    10.,
                    k * 2.7,
                    swatch().accent.lerp_to_gamma(IRIS, k).gamma_multiply(0.82),
                );
            }
        }
        Rainfall | Neon => {
            p.circle_filled(at(0.36, 0.4), 9., light.gamma_multiply(0.85));
            for i in 0..15 {
                let x = i as f32 / 15.;
                let y = 0.36 + (i * 19 % 11) as f32 * 0.044;
                p.rect_filled(
                    Rect::from_min_max(at(x, y), at(x + 0.07, 1.)),
                    0,
                    sky.gamma_multiply(0.35).lerp_to_gamma(swatch().input, 0.7),
                );
                line(
                    x + 0.025,
                    y + 0.07,
                    x + 0.025,
                    if track == Neon { 0.95 } else { y + 0.12 },
                    if i % 3 == 0 { light } else { IRIS },
                );
            }
            if track == Rainfall {
                for j in 0..29 {
                    let x = j as f32 / 29.;
                    let y = (j * 31 % 29) as f32 / 29.;
                    line(x, y, x - 0.017, y + 0.17, light.gamma_multiply(0.53));
                }
            }
        }
        Tide => {
            p.circle_filled(at(0.56, 0.41), 10., light);
            p.rect_filled(r.with_min_y(r.center().y), 0, rgb(27, 65, 112));
            for i in 0..5 {
                wave(
                    0.56 + i as f32 * 0.1,
                    0.05,
                    13.,
                    i as f32 * 0.7,
                    swatch().accent.gamma_multiply(0.65),
                );
            }
        }
        Grove => {
            p.circle_filled(at(0.64, 0.35), 9., light);
            for i in 0..15 {
                let x = i as f32 / 14.;
                tri(
                    at(x - 0.1, 1.),
                    at(x, 0.12 + (i * 7 % 11) as f32 * 0.05),
                    at(x + 0.1, 1.),
                    if i % 2 == 0 {
                        rgb(22, 51, 53)
                    } else {
                        rgb(37, 71, 63)
                    },
                );
            }
        }
        Orbit => {
            for i in 0..24 {
                p.circle_filled(
                    at((i * 17 % 25) as f32 / 25., (i * i % 23) as f32 / 23.),
                    0.7,
                    swatch().text,
                );
            }
            p.circle_filled(at(0.46, 0.51), 14., IRIS);
            p.circle_filled(at(0.43, 0.46), 12., rgb(91, 74, 164));
            line(0.22, 0.74, 0.7, 0.29, swatch().text);
        }
        Brook => {
            for i in 0..6 {
                wave(i as f32 * 0.16 + 0.1, 0.09, 12., i as f32 * 0.65, light);
            }
            for (x, y) in [(0.23, 0.5), (0.29, 0.57), (0.73, 0.76)] {
                p.circle_filled(at(x, y), 6., rgb(25, 49, 60));
            }
        }
        Ember => {
            for i in 0..18 {
                p.circle_filled(at(i as f32 / 18., (i * 7 % 17) as f32 / 17.), 0.8, light);
            }
            for (x, h) in [(0.44, 0.32), (0.54, 0.08), (0.59, 0.4)] {
                tri(
                    at(x - 0.1, 0.78),
                    at(x, h),
                    at(x + 0.03, 0.83),
                    rgb(251, 105, 60),
                );
                p.circle_filled(at(x - 0.03, 0.72), 6., light);
            }
            line(0.35, 0.89, 0.66, 0.89, light);
        }
    }
}
