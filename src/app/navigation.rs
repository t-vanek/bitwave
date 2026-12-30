//! Navigation in the current room. Popups and overlays never own a session.
use super::*;
use room_layout::{Header, RoomLayout};

impl BitWave {
    pub(super) fn focused_video(&self) -> bool {
        (self.expanded || self.watching())
            && self.room.sharing.is_some()
            && self.room.sharing != self.me
    }

    pub(super) fn room_layout(&self, area: Rect) -> RoomLayout {
        if self.focused_video() {
            return RoomLayout {
                rail: Rect::NOTHING,
                can_dock: false,
                main: area,
                members: None,
            };
        }
        if swatch().fluent {
            let mut layout = RoomLayout::fluent(
                area,
                self.hub.members_hidden || (area.width() < 1200. && !self.hub.members_shown),
                self.hub.sidebar.is_collapsed(),
                self.roster_has_audio(),
            );
            let style = self.preferences.appearance;
            layout.customize(area, style.rooms_width, style.members_width);
            return layout;
        }
        let auto = area.width() >= 1280. && self.room.members.len() > 1;
        let show =
            area.width() >= 1000. && !self.hub.members_hidden && (self.hub.members_shown || auto);
        RoomLayout::with_rail(
            area,
            !show,
            self.hub.sidebar.is_collapsed(),
            self.preferences.appearance.rail,
        )
    }

    pub(super) fn resize_chat_panels(&mut self, ui: &Ui, area: Rect, l: &RoomLayout) {
        if area.width() < 1200.
            || self.room_dialog_open()
            || self.hub.sidebar.drawer
            || self.members_drawer
            || self.hub.sidebar.sections_expanded
            || !ui.is_enabled()
        {
            return;
        }
        let mut save = false;
        for (left, x, shown) in [
            (true, l.main.left(), l.rail.width() > 60.),
            (false, l.main.right(), l.members.is_some()),
        ] {
            if !shown {
                continue;
            }
            let bar = rect(x - 3., area.top() + 4., 6., (area.height() - 8.).max(0.));
            let hit = ui
                .interact(
                    bar,
                    ui.id().with(("resize-chat", left)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::ResizeHorizontal)
                .on_hover_text("Tažením změň šířku · Dvojklik obnoví výchozí");
            if hit.hovered() || hit.dragged() {
                ui.painter()
                    .rect_filled(bar.shrink2(vec2(1.5, 0.)), 2, swatch().accent);
            }
            let pref = if left {
                &mut self.preferences.appearance.rooms_width
            } else {
                &mut self.preferences.appearance.members_width
            };
            if hit.double_clicked() {
                *pref = 0;
                save = true;
            } else if hit.dragged()
                && let Some(p) = hit.interact_pointer_pos()
            {
                *pref = if left {
                    (p.x - area.left()).clamp(
                        264.,
                        (area.width() - 560. - l.members.map_or(0., |m| m.width()))
                            .clamp(264., 440.),
                    )
                } else {
                    (area.right() - p.x).clamp(
                        220.,
                        (area.width() - 560. - l.rail.width()).clamp(220., 420.),
                    )
                }
                .round() as u16;
                ui.ctx().request_repaint();
            }
            save |= hit.drag_stopped();
        }
        if save {
            self.save_panel_layout();
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn roster_drawer(&mut self, ctx: &Context, area: Rect, me: Peer, opacity: f32) {
        let dismiss = !Popup::is_any_open(ctx)
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let close = Area::new(Id::new("members-drawer"))
            .order(Order::Foreground)
            .movable(false)
            .fixed_pos(area.min)
            .constrain(false)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.set_min_size(area.size());
                let drawer = area.with_min_x(area.right() - 264.);
                let shade = area.with_max_x(drawer.left());
                ui.painter()
                    .rect_filled(shade, 0, Color32::from_black_alpha(140));
                let hit = ui.interact(shade, ui.id().with("close"), Sense::click());
                let mut list = ui.new_child(UiBuilder::new().id_salt("members").max_rect(drawer));
                list.multiply_opacity(opacity);
                self.members_panel(&mut list, drawer, me) || hit.clicked()
            })
            .inner;
        if dismiss || close || self.social.open {
            self.members_drawer = false;
            ctx.request_repaint();
        }
    }

    fn visibility(&self) -> &'static str {
        if self.find.public {
            "Veřejná"
        } else if crate::net::protected(&self.ticket) {
            "S heslem"
        } else {
            "Soukromá"
        }
    }
    pub(super) fn room_status(&self, label: &str) -> String {
        format!("{} · {label}", self.visibility())
    }

    pub(super) fn can_offer_invite(&self) -> bool {
        !self.ticket.is_empty()
            && self.room.members.len() < self.room.capacity.0
            && !self.media_locked()
            && !self.alerts.private
            && !self.endpoint.updating()
    }

    // The drawer covers the chat. The video view and attachment tray can also
    // leave too little room to offer the action above the editor.
    pub(super) fn welcome_invite(&self) -> bool {
        swatch().fluent
            && self.chat.is_empty()
            && self.room.members.len() == 1
            && !self.members_drawer
            && self.room.sharing.is_none()
            && !self.media.has_attachment()
            && self.can_offer_invite()
    }

    fn menu_invite(&self, members_visible: bool) -> bool {
        swatch().fluent && !members_visible && !self.welcome_invite() && self.can_offer_invite()
    }

    pub(super) fn copy_room_invite(&mut self, ctx: &Context) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let Ok(code) = session.invitation(&self.ticket) else {
            self.error = "Pozvánku nelze připravit.".into();
            return;
        };
        let no_tcp = self.nodes.discover()
            && self.ticket.starts_with("oz5-")
            && session.public_relays() == 0;
        if !self.endpoint.copy_invite(code) {
            self.error = "Schránka není dostupná. Zkus pozvánku zkopírovat znovu.".into();
            return;
        }
        self.copied = Some((Instant::now(), no_tcp));
        ctx.request_repaint_after(Duration::from_secs(3));
        ctx.request_repaint();
    }

    pub(super) fn invite_button(&mut self, ui: &mut Ui, r: Rect, large: bool) {
        if !self.can_offer_invite() {
            return;
        }
        let copied = self
            .copied
            .filter(|(t, _)| t.elapsed() < Duration::from_secs(3));
        let warned = copied.is_some_and(|(_, no_tcp)| no_tcp);
        let done = copied.is_some();
        let label = if warned {
            "Kopie bez TCP uzlu"
        } else if done {
            "Pozvánka zkopírována"
        } else {
            "Kopírovat pozvánku"
        };
        let short = if done { "Hotovo" } else { "Kopírovat" };
        let glyph = if done { Icon::Check } else { Icon::Copy };
        let (bg, fg) = if warned {
            (AMBER, swatch().ink)
        } else if large {
            (swatch().accent, swatch().ink)
        } else {
            (swatch().selected, swatch().accent)
        };
        let icon_only = !large && r.width() < 80.;
        let response = button_response(
            ui,
            r,
            if icon_only { "" } else if large { label } else { short },
            (icon_only || large || done).then_some(glyph),
            bg,
            fg,
        );
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
        if warned && !large {
            response.show_tooltip_text(label);
        } else {
            response
                .clone()
                .on_hover_text(if !done && crate::net::protected(&self.ticket) {
                    "Kopírovat pozvánku. Heslo předej zvlášť."
                } else {
                    label
                });
        }
        if response.clicked() {
            self.copy_room_invite(ui.ctx());
        }
    }

    pub(super) fn welcome(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        let solo = self.room.members.len() == 1;
        let invite = self.welcome_invite();
        if invite && area.height() < 204. {
            self.invite_button(
                ui,
                Rect::from_center_size(area.center(), vec2(226., 42.)),
                true,
            );
            return;
        }
        let at = area.center() - vec2(0., if invite { 29. } else { 0. });
        let p = ui.painter();
        welcome_wave(ui, at - vec2(0., 31.), self.effects.moving);
        center(
            p,
            at + vec2(0., 15.),
            "Tady začíná váš chat",
            21.,
            swatch().text,
        );
        if area.height() >= 133. {
            let help = if self.room.reconnecting {
                "Obnovuji spojení s místností…"
            } else if !solo {
                "Napiš první zprávu nebo se připoj k hovoru."
            } else if crate::net::protected(&self.ticket) {
                "Pošli přátelům pozvánku. Heslo jim předej zvlášť."
            } else if self.find.public {
                "Místnost je veřejná. Napiš první zprávu nebo pozvi přátele."
            } else {
                "Zatím jsi tu jen ty. Pozvi přátele nebo napiš první zprávu."
            };
            center(p, at + vec2(0., 43.), help, 14., swatch().sub);
        }
        if invite {
            self.invite_button(
                ui,
                Rect::from_center_size(at + vec2(0., 92.), vec2(226., 42.)),
                true,
            );
        }
    }

    pub(super) fn room_title_menu(
        &mut self,
        ui: &mut Ui,
        h: &Header,
        members_visible: bool,
    ) -> bool {
        let heading = self.display_room_title();
        let title = heading.as_str();
        let area = if swatch().fluent {
            h.chevron
        } else {
            h.title.union(h.chevron)
        };
        let hit = ui
            .interact(area, ui.id().with("room-menu"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let hint = format!("{title} · Nabídka místnosti");
        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &hint));
        let p = ui.painter();
        let (fill, edge) = controls::interaction(&hit, Color32::TRANSPARENT, Color32::TRANSPARENT);
        panel(p, area.expand2(vec2(5., 1.)), 7, fill, edge);
        controls::reveal(p, &hit, area);
        if swatch().fluent {
            let font = FontId::new(
                26.,
                ui.style().text_styles[&TextStyle::Heading].family.clone(),
            );
            let g = p.layout_no_wrap(title.to_owned(), font, swatch().text);
            if g.size().x <= h.title.width() {
                p.galley(
                    pos2(h.title.left(), h.title.center().y - g.size().y * 0.5),
                    g,
                    swatch().text,
                );
            } else {
                fit_text(p, h.title, title, 26., swatch().text);
            }
            for dx in [-7., 0., 7.] {
                p.circle_filled(area.center() + vec2(dx, 0.), 1.55, swatch().text);
            }
        } else {
            fit_text(p, h.title, title, 19., swatch().text);
            let name_w = p
                .layout_no_wrap(title.to_owned(), display_font(p, 19.), swatch().text)
                .size()
                .x;
            let at = pos2(
                (h.title.left() + name_w + 15.).min(h.chevron.center().x),
                h.chevron.center().y,
            );
            p.add(Shape::line(
                vec![at - vec2(5., 2.), at + vec2(0., 3.), at + vec2(5., -2.)],
                Stroke::new(
                    1.7_f32,
                    if hit.hovered() || hit.has_focus() {
                        swatch().accent
                    } else {
                        swatch().sub
                    },
                ),
            ));
        }
        let mut exit = None;
        context_menu::surface(ui, Popup::menu(&hit), 244., |ui| {
            let (_, status, tint) = self.connection_status();
            ui.colored_label(tint, self.room_status(status));
            ui.separator();
            if context_menu::item(ui, Icon::Settings, "Nastavení místnosti") {
                ui.close();
                self.open_tab(Tab::Room);
            }
            if self.my_room_key().is_some()
                && context_menu::item(ui, Icon::Members, "O místnosti a profily")
            {
                ui.close();
                self.media.info_open = true;
            }
            if self.menu_invite(members_visible) {
                if context_menu::item(ui, Icon::Copy, "Kopírovat pozvánku") {
                    ui.close();
                    self.copy_room_invite(ui.ctx());
                }
                if crate::net::protected(&self.ticket) {
                    ui.weak("Heslo předej zvlášť.");
                }
            }
            let mut saved_tag = None;
            if let Some(tag) = self.ticket_tag
                && let Some(e) = self.find.history.as_ref().and_then(|h| {
                    h.entries
                        .iter()
                        .find(|e| e.code == self.ticket || e.tag() == Some(tag))
                })
            {
                saved_tag = Some(tag);
                if context_menu::item(ui, Icon::Star, rooms::favorite_label(e.pinned)) {
                    ui.close();
                    let e = e.clone();
                    if let Err(err) = self
                        .find
                        .saved()
                        .preferences(&e.code, e.icon, !e.pinned, e.nickname)
                    {
                        self.error = err.to_string();
                    }
                }
            }
            if !self.find.public
                && !self.ticket.is_empty()
                && context_menu::item(ui, Icon::Shield, "Zabezpečení a přístup")
            {
                ui.close();
                self.open_tab(Tab::Room);
                self.preferences.editor.section = personal::Section::Access;
                self.preferences.access_jump = true;
            }
            if context_menu::item(ui, Icon::Network, "Informace o připojení") {
                ui.close();
                self.open_tab(Tab::Network);
            }
            exit = rooms::exit_rows(ui, Some(&self.current_online()), saved_tag);
        });
        if self.menu_invite(members_visible)
            && let Some((at, no_tcp)) = self.copied
            && at.elapsed() < Duration::from_secs(3)
        {
            hit.show_tooltip_text(if no_tcp {
                "Kopie bez TCP uzlu"
            } else {
                "Pozvánka zkopírována"
            });
        } else {
            hit.on_hover_text(hint);
        }
        if let Some(exit) = exit {
            self.find.rooms.exit = Some(exit);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_invite_action_follows_empty_chat_roster_and_menu() {
        let ctx = Context::default();
        let mut app = BitWave {
            me: Some(1),
            ticket: "sample".into(),
            ..Default::default()
        };
        app.room.join(1, "Eva".into()).unwrap();
        crate::design::preview_palette(Appearance::default(), || {
            let render = |app: &mut BitWave, height| {
                let area = rect(0., 0., 980., 600.);
                let output = ctx.run(
                    RawInput {
                        screen_rect: Some(area),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            let mut list =
                                ui.new_child(UiBuilder::new().max_rect(rect(0., 0., 700., height)));
                            if app.chat.is_empty() {
                                app.welcome(&mut list);
                            }
                            app.members_panel(ui, rect(700., 0., 280., area.height()), 1);
                        });
                    },
                );
                output
                    .shapes
                    .into_iter()
                    .filter_map(|s| match s.shape {
                        Shape::Text(t) if t.galley.text() == "Kopírovat pozvánku" => {
                            Some(t.pos.x >= 700.)
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            for h in [62., 150., 480.] {
                assert_eq!(
                    render(&mut app, h),
                    [false],
                    "only the center action at {h}"
                );
                assert!(!app.menu_invite(false));
            }
            app.members_drawer = true;
            assert_eq!(render(&mut app, 480.), [true]);
            app.members_drawer = false;
            app.add(Some((1, "Eva".into())), "První zpráva".into());
            assert_eq!(render(&mut app, 480.), [true], "only the roster action");
            assert!(!app.menu_invite(true));
            assert!(app.menu_invite(false));
            app.alerts.private = true;
            assert!(!app.menu_invite(false));
            assert!(render(&mut app, 480.).is_empty());
        });
    }
}
