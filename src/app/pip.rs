//! One optional, receive-only picture-in-picture window for the entire desktop.
//! The active room shares its existing GPU texture. While another tab is in
//! front, only the pinned room keeps its decoder and the parked texture alive.
use super::*;

pub(super) struct Pinned {
    pub tab: u64,
    pub presenter: Peer,
    pub parked: Option<crate::av1::Texture>,
}

impl BitWave {
    pub(super) fn pip_here(&self) -> bool {
        self.hub
            .pip
            .as_ref()
            .is_some_and(|pin| pin.tab == self.tab_id)
    }

    pub(super) fn toggle_pip(&mut self, presenter: Peer) {
        let closing = self.pip_here();
        self.close_pip();
        if !closing
            && self.room.sharing == Some(presenter)
            && self.me != Some(presenter)
            && self.texture.is_some()
            && !self.media_locked()
            && !self.sharing_display()
            && !self.room.reconnecting
        {
            self.view.fullscreen = false;
            self.hub.pip = Some(Pinned {
                tab: self.tab_id,
                presenter,
                parked: None,
            });
        }
    }

    pub(super) fn pip_button(&mut self, ui: &mut Ui, r: Rect, presenter: Peer) {
        let pinned = self.pip_here();
        let label = if pinned {
            "Zavřít okno"
        } else {
            "Obraz v obraze"
        };
        let sharing = self.sharing_display();
        let available = pinned || (!sharing && !self.room.reconnecting && self.texture.is_some());
        let hint = if pinned {
            "Zavřít plovoucí okno"
        } else if sharing {
            "Při sdílení monitoru je plovoucí okno skryté"
        } else if !available {
            "Čekám na sdílený obraz"
        } else {
            "Obraz v obraze · sledovat nad ostatními okny"
        };
        let response = ui
            .allocate_rect(
                r,
                if available {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            )
            .on_hover_cursor(if available {
                CursorIcon::PointingHand
            } else {
                CursorIcon::Default
            })
            .on_hover_text(hint);
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, available && response.enabled(), label)
        });
        let theme = swatch();
        let (bg, edge) = if available {
            controls::interaction(
                &response,
                if pinned { theme.selected } else { theme.field },
                if pinned { theme.accent } else { theme.field },
            )
        } else {
            (theme.field, theme.field)
        };
        let fg = if pinned {
            theme.accent
        } else if available {
            theme.text
        } else {
            theme.sub
        };
        let painter = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        panel(&painter, r, 10, bg, edge);
        if available {
            controls::reveal(&painter, &response, r);
        }
        let wide = r.width() > 100.;
        let c = if wide {
            r.left_center() + vec2(21., 0.)
        } else {
            r.center()
        };
        painter.rect_stroke(
            Rect::from_center_size(c, vec2(19., 14.)),
            radius(3),
            Stroke::new(1.6_f32, fg),
            StrokeKind::Middle,
        );
        painter.rect_filled(rect(c.x - 1., c.y - 1., 8., 6.), 1, fg);
        if wide {
            text(&painter, r.left() + 40., c.y, label, 14., fg);
        }
        if response.clicked() {
            self.toggle_pip(presenter);
        }
    }

    pub(super) fn show_pip(&mut self, ctx: &Context) {
        let Some(pin) = &self.hub.pip else { return };
        // Do not leak a different room into local display capture or leave it
        // visible after an explicit hide-to-tray, lock or fullscreen switch.
        if self.alerts.hidden
            || self.view.fullscreen
            || self.media_locked()
            || self.sharing_display()
        {
            self.close_pip();
            return;
        }
        let here = pin.tab == self.tab_id;
        let texture = if here {
            self.texture.as_ref()
        } else {
            pin.parked.as_ref()
        };
        let Some(texture) = texture else {
            self.close_pip();
            return;
        };
        let stream = if here {
            Some((self.tab_id, self.find.title.as_str(), &self.room, self.me))
        } else {
            self.hub.recording_rooms().find(|(id, ..)| *id == pin.tab)
        };
        let mut close = false;
        let mut back = false;
        let viewport = ViewportId::from_hash_of("bitwave-pip");
        ctx.show_viewport_immediate(
            viewport,
            ViewportBuilder::default()
                .with_title(if texture.color == crate::video::Color::Hdr10 {
                    "BitWave · Obraz v obraze · HDR v SDR"
                } else {
                    "BitWave · Obraz v obraze"
                })
                .with_always_on_top()
                .with_active(false)
                .with_resizable(true)
                .with_minimize_button(false)
                .with_taskbar(false)
                .with_inner_size([448., 252.])
                .with_min_inner_size([224., 126.]),
            |child, _| {
                close =
                    child.input(|i| i.viewport().close_requested() || i.key_pressed(Key::Escape));
                CentralPanel::default()
                    .frame(Frame::NONE.fill(Color32::BLACK))
                    .show(child, |ui| {
                        let r = ui.max_rect();
                        monitor::draw_frame(ui.painter(), r, texture);
                        let surface =
                            ui.interact(r, ui.id().with("pip-drag"), Sense::click_and_drag());
                        if surface.drag_started() {
                            child.send_viewport_cmd(ViewportCommand::StartDrag);
                        }
                        back = surface.double_clicked();
                        let show = child.input(|i| i.pointer.hover_pos().is_some() || i.key_pressed(Key::Tab))
                            || child.memory(|m| m.focused().is_some()) || Popup::is_any_open(child);
                        if let Some((_, name, room, me)) = stream
                            && let Some(grant) = &room.recording
                            && grant.0.allowed() && (show || recording::active(room, me))
                        {
                            let bar = rect(r.left() + 4., r.top() + 4., r.width() - 8., 38.);
                            ui.painter().rect_filled(bar, 5, Color32::from_black_alpha(220));
                            let status = if (show || grant.0.active() || grant.0.requesting())
                                && self.recording_action(ui, bar.with_min_x(bar.right() - 74.), &grant.0, name)
                            {
                                bar.with_max_x(bar.right() - 78.)
                            } else { bar };
                            recording::status(ui, room, me, status, true);
                        }
                        if show {
                            let action = rect(r.center().x - 85., r.bottom() - 48., 170., 36.);
                            let c = swatch();
                            if c.fluent {
                                // Keep the action legible against light and dark video alike.
                                panel(ui.painter(), action.expand(1.), 2, c.panel, c.border);
                            }
                            back |= button(
                                ui,
                                action,
                                "Zpět do místnosti",
                                Some(Icon::Chat),
                                if c.fluent { c.panel } else { c.field },
                                if c.fluent { c.accent } else { c.text },
                            );
                        }
                    });
            },
        );
        if close {
            self.close_pip();
        } else if back {
            self.return_from_pip();
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        if close || back {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watching() -> BitWave {
        let mut app = BitWave {
            me: Some(1),
            ..Default::default()
        };
        app.room.join(1, "Alice".into()).unwrap();
        app.room.join(2, "Bob".into()).unwrap();
        app.room.sharing = Some(2);
        app.texture = Some(crate::av1::Texture::stub());
        app
    }

    #[test]
    fn pip_reuses_texture_and_closes_on_stream_end_or_lock() {
        let mut a = watching();
        a.toggle_pip(2);
        assert!(a.pip_here() && a.texture.is_some());
        a.toggle_pip(2);
        assert!(!a.pip_here() && a.texture.is_some());
        a.toggle_pip(2);
        let mut next = a.room.clone();
        next.sharing = None;
        a.state(next);
        assert!(a.hub.pip.is_none() && a.texture.is_none());
        let mut a = watching();
        a.toggle_pip(2);
        a.lock_media();
        assert!(a.hub.pip.is_none() && a.texture.is_none());
    }

    #[test]
    fn pip_button_works_at_both_widths_and_explicit_hide_closes_it() {
        for width in [42., 153.] {
            let ctx = Context::default();
            let mut a = watching();
            let hit = rect(10., 10., width, 36.);
            for pressed in [None, Some(true), Some(false)] {
                let mut input = RawInput::default();
                input
                    .events
                    .push(eframe::egui::Event::PointerMoved(hit.center()));
                if let Some(pressed) = pressed {
                    input.events.push(eframe::egui::Event::PointerButton {
                        pos: hit.center(),
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    });
                }
                let _ = ctx.run(input, |ctx| {
                    CentralPanel::default().show(ctx, |ui| a.pip_button(ui, hit, 2));
                });
            }
            assert!(a.pip_here());
            a.alerts.hidden = true;
            a.show_pip(&ctx);
            assert!(!a.pip_here());
            a.alerts.hidden = false;
            a.requesting = true;
            a.toggle_pip(2);
            assert!(!a.pip_here());
        }
    }

    #[test]
    fn pip_wont_pin_local_or_missing_video() {
        let mut a = watching();
        a.room.sharing = Some(1);
        a.toggle_pip(1);
        assert!(!a.pip_here());
        a.room.sharing = Some(2);
        a.texture = None;
        a.toggle_pip(2);
        assert!(!a.pip_here());
    }
}
