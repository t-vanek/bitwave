use super::*;
use crate::audio::Placement;

struct Listener<'a> {
    key: [u8; 32],
    id: Peer,
    name: &'a str,
    original: Placement,
    value: Placement,
}

fn stage(ui: &mut Ui, rows: &mut [Listener<'_>], selected: usize) -> Response {
    let (r, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 176.), Sense::click_and_drag());
    let bounds = r.shrink2(vec2(42., 33.));
    if (response.clicked() || response.dragged())
        && let Some(at) = response.interact_pointer_pos()
    {
        let v = &mut rows[selected].value;
        v.pan = ((at.x - bounds.center().x) * 200. / bounds.width())
            .round()
            .clamp(-100., 100.) as i8;
        v.distance = ((bounds.bottom() - at.y) * 100. / bounds.height())
            .round()
            .clamp(0., 100.) as u8;
    }
    let p = ui.painter();
    panel(p, r, 10, swatch().input, swatch().border);
    let mid = bounds.center();
    for x in [bounds.left(), mid.x, bounds.right()] {
        p.vline(x, bounds.y_range(), Stroke::new(1_f32, swatch().border));
    }
    for y in [bounds.top(), mid.y, bounds.bottom()] {
        p.hline(bounds.x_range(), y, Stroke::new(1_f32, swatch().border));
    }
    center(p, pos2(mid.x, r.top() + 10.), "Dál", 12., swatch().sub);
    center(
        p,
        pos2(mid.x, r.bottom() - 11.),
        "Blíž k tobě",
        12.,
        swatch().sub,
    );
    center(p, pos2(r.left() + 13., mid.y), "L", 14., swatch().sub);
    center(p, pos2(r.right() - 13., mid.y), "P", 14., swatch().sub);
    // Draw the selected speaker last, even if several are still centred.
    for i in (0..rows.len()).filter(|&i| i != selected).chain([selected]) {
        let row = &rows[i];
        let at = pos2(
            mid.x + f32::from(row.value.pan) * bounds.width() / 200.,
            bounds.bottom() - f32::from(row.value.distance) * bounds.height() / 100.,
        );
        p.circle_filled(at, 18., swatch().card);
        avatar(p, at, row.name, row.id);
        if i == selected {
            p.circle_stroke(at, 19., Stroke::new(2_f32, swatch().accent));
        }
    }
    response.on_hover_cursor(CursorIcon::Crosshair)
}

impl BitWave {
    pub(in crate::app) fn member_volume(
        &mut self,
        ui: &mut Ui,
        key: &[u8; 32],
        menu: bool,
    ) -> (Response, Option<Response>) {
        let caption = if self.find.ephemeral {
            "Hlasitost pro tuto návštěvu"
        } else {
            "Hlasitost uživatele"
        };
        self.fader_controls(ui, key, caption, menu)
    }

    pub(in crate::app) fn member_fader(&mut self, ui: &mut Ui, key: &[u8; 32], caption: &str) {
        self.fader_controls(ui, key, caption, false);
    }

    fn fader_controls(
        &mut self,
        ui: &mut Ui,
        key: &[u8; 32],
        caption: &str,
        menu: bool,
    ) -> (Response, Option<Response>) {
        let temporary = self.find.ephemeral;
        let mixer = self.session.as_ref().map(|session| &session.mixer);
        let mut value = mixer
            .filter(|_| temporary)
            .and_then(|mix| mix.temporary(key))
            .unwrap_or_else(|| self.voice_settings.mix.lock().unwrap().get(key));
        let enabled = !temporary || mixer.is_some();
        let title = ui
            .add(Label::new(RichText::new(caption).color(swatch().sub)).truncate())
            .on_hover_text(caption);
        ui.spacing_mut().slider_width = (ui.available_width() - 78.).max(1.);
        let level = ui
            .add_enabled(
                enabled,
                settings_ui::slider(Slider::new(&mut value.volume, 0..=200).suffix(" %")),
            )
            .labelled_by(title.id);
        let mute = menu.then(|| {
            let (glyph, label) = if value.volume == 0 {
                (Icon::Speaker, "Obnovit zvuk")
            } else {
                (Icon::Silent, "Ztlumit u mě")
            };
            ui.add_enabled_ui(enabled, |ui| context_menu::row(ui, glyph, label, false))
                .inner
        });
        let toggled = mute.as_ref().is_some_and(|row| {
            if !row.clicked() {
                return false;
            }
            value.toggle_mute();
            row.request_focus();
            true
        });
        if level.changed() || toggled {
            if temporary {
                if let Some(mix) = mixer {
                    mix.set_temporary(key, value);
                }
            } else {
                self.voice_settings.mix.lock().unwrap().set(key, value);
            }
        }
        // Apply continuously to the audio mix, but save only once per drag.
        if !temporary && (toggled || level.drag_stopped() || level.changed() && !level.dragged()) {
            self.save_panel_layout();
        }
        (level, mute)
    }

    pub(super) fn voice_mix(&mut self, ui: &mut Ui) {
        let mut settings = self.voice_settings.mix.lock().unwrap().clone();
        settings_ui::heading(ui, "Hlasy účastníků");
        settings_ui::switch(
            ui,
            &mut settings.automatic,
            "Automaticky vyrovnávat hlasitost",
        )
        .on_hover_text(
            "Ztlumí hlasité a zesílí tiché mluvčí. Tvoje vlastní nastavení se použije až potom.",
        );
        settings_ui::switch(ui, &mut settings.spatial, "Prostorový zvuk")
            .on_hover_text("Ve stereu uslyšíš směr i vzdálenost, v mono jen vzdálenost.");
        let direct = self.social.audio_friend();
        let temporary = direct.is_none() && self.find.ephemeral;
        let mixer = self.session.as_ref().map(|s| &s.mixer);
        let mut rows: Vec<_> = self
            .room
            .members
            .values()
            .filter(|m| direct.is_none() && Some(m.id) != self.me)
            .filter_map(|m| {
                let key = m.profile?;
                let original = mixer
                    .filter(|_| temporary)
                    .and_then(|mix| mix.temporary(&key))
                    .unwrap_or_else(|| settings.get(&key));
                Some(Listener {
                    key,
                    id: m.id,
                    name: &m.name,
                    original,
                    value: original,
                })
            })
            .collect();
        if let Some((key, name)) = direct {
            let original = settings.get(&key);
            rows.push(Listener {
                key,
                id: Peer::from_le_bytes(key[..4].try_into().unwrap()),
                name,
                original,
                value: original,
            });
        }
        if rows.is_empty() {
            settings_ui::hint(
                ui,
                "Hlasitost a polohu jednotlivých lidí upravíš, až bude v místnosti někdo další.",
            );
            self.voice.selected = None;
        } else {
            ui.separator();
            settings_ui::hint(
                ui,
                if temporary {
                    "Individuální změny platí jen po dobu této návštěvy."
                } else {
                    "Hlasitost a poloha se na tomto zařízení pamatují podle identity i v jiných místnostech."
                },
            );
            let mut selected = rows
                .iter()
                .position(|row| Some(row.key) == self.voice.selected)
                .unwrap_or(0);
            for (i, row) in rows.iter_mut().enumerate() {
                ui.push_id(row.key, |ui| {
                    ui.horizontal(|ui| {
                        let name_width = (ui.available_width() * 0.32).min(185.);
                        let name =
                            RichText::new(row.name).color(if settings.spatial && selected == i {
                                swatch().accent
                            } else {
                                swatch().text
                            });
                        let name_response = ui
                            .add_sized(
                                [name_width, TEXT_BOX_HEIGHT],
                                Label::new(name)
                                    .halign(Align::Min)
                                    .truncate()
                                    .sense(Sense::click()),
                            )
                            .on_hover_text(row.name);
                        if name_response.clicked() {
                            selected = i;
                        }
                        ui.spacing_mut().slider_width = (ui.available_width() - 158.).max(40.);
                        let level = ui.add(settings_ui::slider(
                            Slider::new(&mut row.value.volume, 0..=200).suffix(" %"),
                        ));
                        let level = level.labelled_by(name_response.id);
                        if level.changed() {
                            selected = i;
                        }
                        if ui
                            .add_enabled(
                                row.value != Placement::default(),
                                controls::secondary("Obnovit"),
                            )
                            .on_hover_text("Vrátit hlasitost na 100 % a polohu na střed")
                            .clicked()
                        {
                            row.value = Placement::default();
                            selected = i;
                        }
                    });
                });
            }
            self.voice.selected = Some(rows[selected].key);
            if settings.spatial {
                ui.add(
                    Label::new(
                        RichText::new(format!("Poloha · {}", rows[selected].name))
                            .color(swatch().accent),
                    )
                    .truncate(),
                );
                settings_ui::hint(
                    ui,
                    "Vyber jméno a kliknutím nebo tažením v ploše nastav směr a vzdálenost. Nejlépe je uslyšíš se sluchátky.",
                );
                stage(ui, &mut rows, selected);
            }
            for row in rows.into_iter().filter(|r| r.value != r.original) {
                if temporary {
                    if let Some(mixer) = mixer {
                        mixer.set_temporary(&row.key, row.value);
                    }
                } else {
                    settings.set(&row.key, row.value);
                }
            }
        }
        let mut current = self.voice_settings.mix.lock().unwrap();
        if *current != settings {
            *current = settings;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fader_uses_the_remote_profile_and_follows_a_rename() {
        let ctx = Context::default();
        let mut a = BitWave {
            me: Some(1),
            ..Default::default()
        };
        a.room.join(1, "Eva".into()).unwrap();
        a.room.join(2, "Klára".into()).unwrap();
        a.room.join(3, "Pavel".into()).unwrap();
        a.room.members.get_mut(&1).unwrap().profile = Some([1; 32]);
        a.room.members.get_mut(&2).unwrap().profile = Some([2; 32]);
        a.room.members.get_mut(&3).unwrap().profile = Some([3; 32]);
        let mut position = Pos2::ZERO;
        for pressed in [None, Some(true), Some(false)] {
            let mut input = RawInput::default();
            if let Some(pressed) = pressed {
                input
                    .events
                    .push(eframe::egui::Event::PointerMoved(position));
                input.events.push(eframe::egui::Event::PointerButton {
                    pos: position,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            let frame = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    settings_ui::control_style(ui);
                    ui.set_width(550.);
                    a.voice_mix(ui);
                });
            });
            if pressed.is_none() {
                let name_y = frame
                    .shapes
                    .into_iter()
                    .find_map(|s| match s.shape {
                        Shape::Text(t) if t.galley.text() == "Pavel" => {
                            Some(t.pos.y + t.galley.size().y * 0.5)
                        }
                        _ => None,
                    })
                    .unwrap();
                // Near the quiet end of the fader in the second remote row.
                position = pos2(230., name_y);
            }
        }
        assert_eq!(a.voice.selected, Some([3; 32]));
        a.room.members.get_mut(&3).unwrap().name = "Tom".into();
        let mix = a.voice_settings.mix.lock().unwrap();
        let key = a.room.members[&3].profile.unwrap();
        assert!(mix.get(&key).volume < 80);
        assert_eq!(mix.get(&[1; 32]), Placement::default());
        assert_eq!(mix.get(&[2; 32]), Placement::default());
    }

    #[test]
    fn map_click_moves_only_the_selected_voice() {
        let ctx = Context::default();
        let mut rows = [1, 2].map(|id| Listener {
            key: [id; 32],
            id: id.into(),
            name: "Tom",
            original: Placement::default(),
            value: Placement::default(),
        });
        let mut point = Pos2::ZERO;
        for pressed in [None, Some(true), Some(false)] {
            let mut input = RawInput::default();
            if let Some(pressed) = pressed {
                input.events.push(eframe::egui::Event::PointerMoved(point));
                input.events.push(eframe::egui::Event::PointerButton {
                    pos: point,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(470.);
                    point = stage(ui, &mut rows, 1).rect.left_top() + vec2(4., 4.);
                });
            });
        }
        assert_eq!(rows[0].value, Placement::default());
        assert_eq!(
            rows[1].value,
            Placement {
                pan: -100,
                distance: 100,
                ..Default::default()
            }
        );
    }
}
