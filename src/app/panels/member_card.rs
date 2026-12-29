//! Fluent roster interactions are attached to a member in the current room.
use super::*;

pub(super) fn highlight(ui: &Ui, hit: &Response, moving: bool, open: bool) {
    let c = swatch();
    let active = hit.hovered() || hit.has_focus() || open;
    let t = if moving {
        ui.ctx()
            .animate_bool_with_time(hit.id.with("hover"), active, 0.1)
    } else {
        f32::from(u8::from(active))
    };
    if t > 0. {
        let r = hit.rect.shrink(1.);
        let fill = if open { c.selected } else { c.field };
        ui.painter()
            .rect_filled(r, 4, c.panel.lerp_to_gamma(fill, t));
        if hit.has_focus() {
            ui.painter()
                .rect_stroke(r, 4, Stroke::new(1.5_f32, c.accent), StrokeKind::Inside);
        }
    }
}

pub(super) fn speaking(ui: &Ui, at: Pos2, size: f32, right: f32, level: f32, moving: bool) {
    let p = ui.painter();
    let accent = swatch().accent;
    let pulse = if moving {
        ui.ctx().request_repaint_after(Duration::from_millis(32));
        ui.input(|i| (i.time * 8.).sin() as f32 * 0.2 + 0.8)
    } else {
        1.
    };
    p.rect_stroke(
        Rect::from_center_size(at, Vec2::splat(size)).expand(2.5),
        5,
        Stroke::new(1.5 + level.sqrt(), accent.gamma_multiply(pulse)),
        StrokeKind::Inside,
    );
    // The meter follows this member's actual audio envelope.
    for (i, factor) in [0.4, 0.75, 1., 0.58].into_iter().enumerate() {
        let height = 3. + factor * if moving { 15. * level } else { 12. };
        let center = pos2(right - 21. + 4. * i as f32, at.y);
        p.rect_filled(Rect::from_center_size(center, vec2(2.5, height)), 1, accent);
    }
}

impl BitWave {
    pub(super) fn member_card(&mut self, hit: &Response, peer: Peer) {
        let Some(m) = self.room.members.get(&peer) else {
            return;
        };
        let info = self.roster_info(m);
        let Some(key) = m.profile.filter(|_| info.profile) else {
            return;
        };
        let name = m.name.clone();
        let c = swatch();
        let frame = Frame::popup(&hit.ctx.style())
            .fill(c.panel)
            .stroke(Stroke::new(1_f32, c.border))
            .inner_margin(14)
            .corner_radius(radius(6));
        Popup::from_toggle_button_response(hit)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .align(RectAlign::LEFT_START)
            .gap(8.)
            .frame(frame)
            .width(274.)
            .show(|ui| {
                if self.effects.moving {
                    let id = hit.id.with("profile-open");
                    if hit.clicked() {
                        ui.data_mut(|d| d.insert_temp(id, Instant::now()));
                    }
                    if let Some(start) = ui.data(|d| d.get_temp::<Instant>(id)) {
                        let f = motion::progress(start, 160.);
                        if f < 1. {
                            ui.multiply_opacity(0.65 + 0.35 * f);
                            ui.ctx().request_repaint();
                        }
                    }
                }
                ui.set_width(246.);
                ui.spacing_mut().item_spacing.y = 7.;
                let (header, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
                let at = header.left_center() + vec2(21., 0.);
                if !self
                    .media
                    .portraits
                    .draw(ui, at, 42., self.media.names.avatar(&key))
                {
                    avatar_sized(ui.painter(), at, &name, peer, 42.);
                }
                let title = header
                    .with_min_x(header.left() + 54.)
                    .with_max_y(header.top() + 23.);
                fit_text(ui.painter(), title, &name, 17., c.text);
                let detail = if info.friend { "Přítel" } else { "Člen" };
                fit_text(
                    ui.painter(),
                    title.translate(vec2(0., 22.)),
                    &format!("{detail}  ·  {}", crate::net::identity::short(&key)),
                    14.,
                    c.sub,
                );
                ui.separator();
                self.member_volume(ui, &key);
                ui.separator();
                let action = |ui: &mut Ui, title, glyph, fill, fg| {
                    let r = Rect::from_min_size(
                        ui.next_widget_position(),
                        vec2(ui.available_width(), 36.),
                    );
                    button(ui, r, title, Some(glyph), fill, fg)
                };
                if info.friend {
                    if action(ui, "Soukromá zpráva", Icon::Chat, c.selected, c.accent) {
                        self.open_roster_peer(peer, false);
                        ui.close();
                    }
                    ui.add_enabled_ui(info.call, |ui| {
                        if action(ui, "Zavolat", Icon::Phone, c.action, c.text) {
                            self.open_roster_peer(peer, true);
                            ui.close();
                        }
                    })
                    .response
                    .on_disabled_hover_text("Volání vyžaduje dostupného přítele a volnou linku.");
                }
                if action(ui, "Zobrazit profil", Icon::Members, c.action, c.text) {
                    self.open_roster_contact(peer);
                    ui.close();
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Event as E;

    fn render(ctx: &Context, app: &mut BitWave, events: Vec<E>) -> FullOutput {
        let input = RawInput {
            screen_rect: Some(rect(0., 0., 840., 590.)),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                app.members_panel(ui, rect(620., 0., 220., 590.), 1);
            });
        })
    }

    fn locate(frame: &FullOutput, label: &str) -> Option<Pos2> {
        // The voice footer is painted first and repeats the active speaker's name.
        frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
                _ => None,
            })
            .min_by(|a, b| a.y.total_cmp(&b.y))
    }

    fn click(ctx: &Context, app: &mut BitWave, pos: Pos2) {
        render(ctx, app, vec![E::PointerMoved(pos)]);
        for pressed in [true, false] {
            render(
                ctx,
                app,
                vec![E::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
    }

    #[test]
    fn fluent_card_keeps_the_voice_group_first_and_follows_the_verified_identity() {
        let ctx = Context::default();
        let mut a = BitWave {
            me: Some(1),
            ..Default::default()
        };
        a.room.join(1, "Eva".into()).unwrap();
        a.room.join(2, "Ilona".into()).unwrap();
        a.room.members.get_mut(&1).unwrap().profile = Some([1; 32]);
        a.room.members.get_mut(&2).unwrap().listening = true;
        a.refresh_contacts();
        activate(Appearance {
            scheme: Scheme::Fluent,
            ..Default::default()
        });
        let first = render(&ctx, &mut a, vec![]);
        let point = locate(&first, "Ilona").unwrap();
        assert!(locate(&first, "V HOVORU  ·  1").unwrap().y < point.y);
        assert!(locate(&first, "ONLINE  ·  1").unwrap().y > point.y);
        assert!(locate(&first, "V místnosti").is_some());
        click(&ctx, &mut a, point);
        let label = "Hlasitost uživatele";
        assert!(locate(&render(&ctx, &mut a, vec![]), label).is_none());
        a.room.members.get_mut(&2).unwrap().profile = Some([2; 32]);
        render(&ctx, &mut a, vec![]);
        click(&ctx, &mut a, point);
        let card = render(&ctx, &mut a, vec![]);
        assert!(locate(&card, label).is_some());
        assert!(locate(&card, "Soukromá zpráva").is_none());
        assert!(locate(&card, "Zavolat").is_none());
        assert!(!a.social.open);
        // The slider sits one row below the volume caption. It must leave the
        // popup open and adjust only this member, even if the peer ID is reused.
        let slider = locate(&card, label).unwrap() + vec2(-20., 24.);
        click(&ctx, &mut a, slider);
        assert!(locate(&render(&ctx, &mut a, vec![]), label).is_some());
        {
            let mix = a.voice_settings.mix.lock().unwrap();
            assert!(mix.get(&[2; 32]).volume < 80);
            assert_eq!(mix.get(&[1; 32]).volume, 100);
            assert_eq!(mix.get(&[3; 32]).volume, 100);
        }
        a.room.members.get_mut(&2).unwrap().profile = Some([3; 32]);
        assert!(locate(&render(&ctx, &mut a, vec![]), label).is_none());
        click(&ctx, &mut a, point);
        let card = render(&ctx, &mut a, vec![]);
        click(&ctx, &mut a, locate(&card, "Zobrazit profil").unwrap());
        assert!(a.social.open);
        activate(Appearance {
            scheme: Scheme::Emerald,
            ..Default::default()
        });
    }
}
