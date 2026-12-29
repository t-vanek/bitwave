//! Live theme, command palette entry points and local navigation transitions.
use super::*;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    #[default]
    Style,
    Panels,
    Chat,
}

impl Section {
    pub fn tabs(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for (page, title) in [
                (Self::Style, "Motiv a písmo"),
                (Self::Panels, "Navigace"),
                (Self::Chat, "Chat"),
            ] {
                if tab_button(ui, 128., title, *self == page).clicked() {
                    *self = page;
                }
            }
        });
    }
}
#[derive(Default)]
pub(super) struct Transition {
    tab: Option<u64>,
    entered: Option<Instant>,
    roster_visible: bool,
    roster_entered: Option<Instant>,
}

impl BitWave {
    pub(super) fn apply_appearance(&self, ctx: &Context) {
        let config = self.room_appearance();
        let key = Id::new("desktop-appearance");
        let before = ctx.data_mut(|d| d.get_temp::<Appearance>(key));
        activate(config);
        apply_heading(ctx);
        if before == Some(config) {
            return;
        }
        ctx.data_mut(|d| d.insert_temp(key, config));
        if before.is_none_or(|a| a.typeface != config.typeface) {
            install_fonts(ctx, config.typeface);
        }
        ctx.set_visuals(visuals());
        ctx.style_mut(|s| {
            s.interaction.tooltip_delay = 0.35;
            s.text_styles
                .insert(TextStyle::Body, FontId::proportional(14.));
            s.text_styles
                .insert(TextStyle::Button, FontId::proportional(14.));
            s.text_styles
                .insert(TextStyle::Small, FontId::proportional(12.));
        });
        ctx.request_repaint();
    }

    pub(super) fn quick_shortcut(&mut self, ctx: &Context) {
        if self.room_shortcuts_enabled(ctx)
            && !self.hub.sidebar.drawer
            && !self.view.fullscreen
            && !self.media_locked()
            && (self.session.is_none() || self.in_room())
            && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::K))
        {
            self.open_quick();
        }
    }

    pub(super) fn roster_opacity(&mut self, ctx: &Context, visible: bool) -> f32 {
        let t = &mut self.preferences.transition;
        let opened = !t.roster_visible && visible;
        t.roster_visible = visible;
        if !self.effects.moving || !visible || !swatch().fluent {
            t.roster_entered = None;
        } else if opened {
            t.roster_entered = Some(Instant::now());
        }
        if let Some(start) = t.roster_entered {
            let f = motion::progress(start, 180.);
            if f < 1. {
                ctx.request_repaint();
                return 0.65 + f * 0.35;
            }
            t.roster_entered = None;
        }
        1.
    }

    pub(super) fn room_transition(&mut self, ui: &mut Ui) {
        let t = &mut self.preferences.transition;
        let changed = t.tab.replace(self.tab_id);
        if !self.effects.moving || self.room.sharing.is_some() {
            t.entered = None;
            return;
        }
        if changed.is_some_and(|id| id != self.tab_id) {
            t.entered = Some(Instant::now());
        }
        if let Some(start) = t.entered {
            let f = motion::progress(start, 180.);
            if f >= 1. {
                t.entered = None;
            } else {
                ui.multiply_opacity(1. - 0.30 * (1. - f).powi(2));
                ui.ctx().request_repaint();
            }
        }
    }

    pub(super) fn appearance_options(&mut self, ui: &mut Ui) {
        use settings_ui::{card, heading, hint, switch};
        let appearance = &mut self.preferences.appearance;
        match self.preferences.look_page {
            Section::Chat => return personal::defaults(ui, &mut self.preferences.look),
            Section::Panels => {
                card(ui, |ui| {
                    heading(ui, "Navigace");
                    switch(ui, &mut appearance.custom_title, "Titulková lišta BitWave");
                    switch(
                        ui,
                        &mut appearance.always_on_top,
                        "Hlavní okno vždy navrchu",
                    );
                    hint(
                        ui,
                        "Alt + ← a Alt + → procházejí navštívené místnosti. Ctrl + K otevře hledání a příkazy i se systémovou lištou.",
                    );
                });

                card(ui, |ui| {
                    heading(ui, "Seznam členů");
                    let mut choice = (self.hub.members_hidden, self.hub.members_shown);
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut choice, (false, false), "Automaticky");
                        ui.selectable_value(&mut choice, (false, true), "Zobrazovat");
                        ui.selectable_value(&mut choice, (true, false), "Skrýt");
                    });
                    (self.hub.members_hidden, self.hub.members_shown) = choice;
                    hint(
                        ui,
                        "Automaticky od 1 200 bodů. Volba Zobrazovat ponechá panel i od 1 000 bodů. V užším okně jej otevřeš přes telefon vlevo.",
                    );
                });
                card(ui, |ui| {
                    heading(ui, "Rychlé ovládání");
                    for (key, action) in [
                        ("Ctrl + K", "Prohledat BitWave"),
                        ("Ctrl + F", "Hledat v aktuálním chatu"),
                        ("/", "Vyhledat místnost mimo rozepsanou zprávu"),
                    ] {
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [75., 20.],
                                Label::new(RichText::new(key).color(swatch().accent).strong()),
                            );
                            ui.label(action);
                        });
                    }
                });
                return;
            }
            Section::Style => {}
        }
        let original = *appearance;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                heading(ui, "Motiv aplikace");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .small_button("Obnovit motiv")
                        .on_hover_text(
                            "Vrátit Fluent Dark 2.0, výchozí akcent, intenzitu a pohyb záře",
                        )
                        .clicked()
                    {
                        appearance.scheme = Scheme::default();
                        appearance.acrylic = Appearance::default().acrylic;
                        appearance.animate_aurora = Appearance::default().animate_aurora;
                        appearance.voice_wave = Appearance::default().voice_wave;
                        appearance.accent = None;
                    }
                });
            });
            let count = Scheme::ALL.len() as f32;
            let w = ((ui.available_width() - (count - 1.) * 8.) / count).floor();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                for scheme in Scheme::ALL {
                    if preview(ui, w, scheme, appearance.scheme == scheme) {
                        appearance.scheme = scheme;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Pozadí Acrylic");
                let label = if appearance.acrylic == 0 {
                    "Vypnuto"
                } else {
                    "Intenzita"
                };
                ui.add(
                    Slider::new(&mut appearance.acrylic, 0..=100)
                        .suffix(" %")
                        .text(label),
                )
                .on_hover_text("Nastavením na 0 % vypneš záři ve všech oknech aplikace.");
            });
            ui.add_enabled_ui(appearance.acrylic > 0, |ui| {
                ui.columns(2, |cols| {
                    switch(&mut cols[0], &mut appearance.animate_aurora, "Animovat záři")
                        .on_hover_text("Aurora Wave se pohybuje v záhlaví místností. Při sdílení obrazovky nebo omezení pohybu se zastaví.");
                    cols[1].add_enabled_ui(appearance.animate_aurora, |ui| {
                        switch(ui, &mut appearance.voice_wave, "Reagovat na hlas")
                            .on_hover_text("Vlna zesílí podle aktivity mluvících v aktuálním hovoru. Používá stejný ukazatel jako seznam členů.");
                    });
                });
            });
            let mut custom = appearance.accent.is_some();
            if switch(ui, &mut custom, "Vlastní barva zvýraznění").changed() {
                let c = appearance.paint().accent;
                appearance.accent = custom.then_some([c.r(), c.g(), c.b()]);
            }
            if let Some(rgb) = appearance.accent.as_mut() {
                ui.horizontal_wrapped(|ui| {
                    ui.color_edit_button_srgb(rgb)
                        .on_hover_text("Vybrat vlastní barvu");
                    for (color, label) in [
                        ([96, 230, 193], "Tyrkysová"),
                        ([109, 204, 255], "Modrá"),
                        ([190, 166, 255], "Fialová"),
                        ([255, 158, 183], "Růžová"),
                        ([255, 198, 112], "Jantarová"),
                    ] {
                        let (r, hit) = ui.allocate_exact_size(vec2(28., 28.), Sense::click());
                        let hit = hit
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(label);
                        hit.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::Button,
                                ui.is_enabled(),
                                *rgb == color,
                                label,
                            )
                        });
                        if hit.clicked() {
                            *rgb = color;
                        }
                        let p = ui.painter();
                        p.circle_filled(
                            r.center(),
                            10.,
                            Color32::from_rgb(color[0], color[1], color[2]),
                        );
                        if *rgb == color || hit.has_focus() || hit.hovered() {
                            p.circle_stroke(r.center(), 13., Stroke::new(1.5_f32, swatch().text));
                        }
                    }
                    ui.monospace(format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]));
                });
                let raw = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                if raw != appearance.paint().accent {
                    hint(ui, "Pro čitelnost se v rozhraní použije světlejší odstín.");
                }
            }
        });
        card(ui, |ui| {
            let short = ui.ctx().content_rect().height() < 730.;
            ui.horizontal_wrapped(|ui| {
                heading(ui, "Písmo");
                ui.add_space(12.);
                ui.selectable_value(
                    &mut appearance.typeface,
                    Typeface::Windows,
                    "Segoe UI Variable",
                );
                ui.selectable_value(
                    &mut appearance.typeface,
                    Typeface::BuiltIn,
                    "Vestavěné písmo",
                );
                if short {
                    ui.spacing_mut().slider_width = 132.;
                    ui.add(Slider::new(&mut appearance.message_size, 12..=24).suffix(" bodů"))
                        .on_hover_text("Velikost zpráv");
                    ui.label(
                        RichText::new("Aa Čš")
                            .size(appearance.message_size as f32)
                            .color(swatch().text),
                    );
                }
            });
            if short {
                ui.add_space(12.);
            } else {
                ui.add(
                    Slider::new(&mut appearance.message_size, 12..=24)
                        .text("Velikost zpráv")
                        .suffix(" bodů"),
                );
            }
            ui.horizontal_wrapped(|ui| {
                for (value, label) in [
                    (ChatStyle::Fluent, "Fluent"),
                    (ChatStyle::Minimal, "Minimal"),
                    (ChatStyle::Compact, "Compact"),
                ] {
                    ui.selectable_value(&mut appearance.chat_style, value, label);
                }
            });
            ui.add(
                Slider::new(&mut appearance.line_spacing, 120..=180)
                    .text("Řádkování")
                    .suffix(" %"),
            );
            ui.add(
                Slider::new(&mut appearance.density, 60..=140)
                    .text("Rozestupy zpráv")
                    .suffix(" %"),
            );
            ui.add(
                Slider::new(&mut appearance.avatar_size, 28..=48)
                    .text("Velikost avatara")
                    .suffix(" bodů"),
            );
            let p = appearance.paint();
            Frame::new()
                .inner_margin(10)
                .corner_radius(8)
                .fill(p.bg)
                .show(ui, |ui| {
                    preview_palette(*appearance, || {
                        let compact = p.chat_style == ChatStyle::Compact;
                        let side = if compact {
                            p.avatar_size.min(32.)
                        } else {
                            p.avatar_size
                        };
                        for (i, (name, msg)) in [
                            ("Pavel", "Uvidíme se večer?"),
                            ("Tomáš", "Jasně, připojím se.\nKolem osmé."),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let width = ui.available_width().max(80.);
                            let doc = rich::Document::new(
                                ui,
                                ui.id().with(("sample", i)),
                                msg,
                                p.text,
                                width - side - 34.,
                                rich::Options::default(),
                                false,
                            );
                            let (r, _) = ui.allocate_exact_size(
                                vec2(width, (doc.size().y + 33.).max(side)),
                                Sense::hover(),
                            );
                            let mine = i == 1;
                            let at = pos2(
                                if mine {
                                    r.right() - side * 0.5
                                } else {
                                    r.left() + side * 0.5
                                },
                                r.top() + side * 0.5,
                            );
                            avatar_sized(ui.painter(), at, name, i as u32 + 1, side);
                            let x = if mine {
                                r.right() - side - 16. - doc.size().x
                            } else {
                                r.left() + side + 16.
                            };
                            if p.chat_style == ChatStyle::Fluent {
                                ui.painter().rect_filled(
                                    rect(x - 8., r.top(), doc.size().x + 16., r.height()),
                                    8,
                                    if mine {
                                        p.bg.lerp_to_gamma(p.accent, 0.10)
                                    } else {
                                        p.card
                                    },
                                );
                            }
                            ui.painter().text(
                                pos2(if mine { x + doc.size().x } else { x }, r.top() + 3.),
                                if mine {
                                    Align2::RIGHT_TOP
                                } else {
                                    Align2::LEFT_TOP
                                },
                                name,
                                FontId::proportional(15.),
                                if mine { p.accent } else { p.text },
                            );
                            doc.show(ui, pos2(x, r.top() + 25.), msg, None);
                            if !mine {
                                ui.add_space(if compact { 5. } else { 14. } * p.density)
                            }
                        }
                    })
                });
        });
        if original != *appearance {
            ui.ctx().request_repaint();
        }
    }
}

fn preview(ui: &mut Ui, width: f32, scheme: Scheme, active: bool) -> bool {
    let c = Appearance {
        scheme,
        ..Default::default()
    }
    .paint();
    let (r, hit) = ui.allocate_exact_size(vec2(width, 85.), Sense::click());
    let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
    hit.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::RadioButton,
            ui.is_enabled(),
            active,
            scheme.label(),
        )
    });
    let p = ui.painter();
    let edge = if active {
        swatch().accent
    } else if hit.hovered() || hit.has_focus() {
        swatch().sub
    } else {
        swatch().border
    };
    p.rect(
        r,
        radius(10),
        c.bg,
        Stroke::new(if active { 2_f32 } else { 1_f32 }, edge),
        StrokeKind::Inside,
    );
    let tile = r.shrink(7.);
    let w = tile.width();
    let x = tile.left();
    let y = tile.top();
    p.rect_filled(rect(x, y, w, 8.), 1, c.field);
    let nav = rect(x, y, w * 0.27, 43.);
    p.rect_filled(nav, 0, c.glass);
    p.rect_filled(nav, 0, c.glow.gamma_multiply(0.52));
    p.rect_filled(rect(x, y, w * 0.09, 43.), 0, c.rail_bg);
    p.rect_filled(rect(x, y + 10., w * 0.04, 9.), 0, c.accent);
    p.rect_filled(rect(x + w * 0.44, y + 14., w * 0.56, 10.), 1, c.field);
    p.rect_filled(rect(x + w * 0.32, y + 29., w * 0.52, 10.), 1, c.selected);
    p.rect_filled(rect(x + w * 0.38, y + 33., w * 0.36, 2.), 0, c.accent);
    center(
        p,
        r.center_bottom() - vec2(0., 17.),
        scheme.label(),
        13.,
        if active { c.accent } else { c.text },
    );
    hit.clicked()
}
