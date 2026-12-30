//! Root-window chrome. Secondary video viewports keep their own controls.
use super::*;
mod history;
mod tools;
pub(super) use history::Navigation;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

pub(super) const HEIGHT: f32 = 36.;
pub(super) fn reserved(ctx: &Context) -> f32 {
    if ctx
        .data_mut(|d| d.get_temp::<bool>(Id::new("root-caption-style")))
        .unwrap_or_default()
        && !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
    {
        HEIGHT
    } else {
        0.
    }
}
const EDGE: f32 = 5.;
const BUTTON: f32 = 46.;

impl BitWave {
    pub(super) fn caption(&mut self, ctx: &Context, frame: &eframe::Frame) {
        if !self.draw_caption(ctx) {
            return;
        }

        // eframe's ViewportCommand::Close bypasses the Windows WM_CLOSE handler
        // which owns both hiding to tray and the lock-on-hide policy.
        if let Ok(handle) = frame.window_handle()
            && let RawWindowHandle::Win32(win) = handle.as_raw()
        {
            // SAFETY: this is the current frame's HWND, with no pointer payload.
            if unsafe { PostMessageW(win.hwnd.get() as _, WM_CLOSE, 0, 0) } != 0 {
                return;
            }
        }
        if self.alerts.attached {
            self.error = "Okno se nepodařilo skrýt. Zkus Alt + F4.".into();
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    #[cfg(test)]
    pub(super) fn test_caption(&mut self, ctx: &Context) {
        self.draw_caption(ctx);
    }

    fn draw_caption(&mut self, ctx: &Context) -> bool {
        if ctx.viewport_id() != ViewportId::ROOT {
            return false;
        }
        let custom = self.preferences.appearance.custom_title;
        let changed = ctx.data_mut(|d| {
            let key = Id::new("root-caption-style");
            if d.get_temp::<bool>(key) == Some(custom) {
                false
            } else {
                d.insert_temp(key, custom);
                true
            }
        });
        if changed {
            ctx.send_viewport_cmd(ViewportCommand::Decorations(!custom));
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(vec2(
                860.,
                590. + if custom { HEIGHT } else { 0. },
            )));
        }
        let private = self.alerts.private || self.media_locked() || self.endpoint.updating();
        self.apply_window_level(ctx, private);
        if self.alerts.hidden
            || ctx.input(|i| {
                i.viewport().fullscreen.unwrap_or(false) || i.viewport().minimized.unwrap_or(false)
            })
        {
            return false;
        }

        let available = !private && self.caption_navigation(ctx);
        if !custom {
            return false;
        }
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let border = if maximized { 0. } else { EDGE };
        if !maximized {
            resize_edges(ctx);
        }
        TopBottomPanel::top("desktop-caption")
            .exact_height(HEIGHT)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(swatch().input))
            .show(ctx, |ui| {
                ui.set_min_height(HEIGHT);
                let r = ui.max_rect();
                let p = ui.painter().clone();
                p.hline(
                    r.x_range(),
                    r.bottom() - 0.5,
                    Stroke::new(1_f32, swatch().border),
                );
                let fluent_surface =
                    swatch().fluent && !private && (self.social.open || !self.focused_video());
                let fluent_room = fluent_surface
                    && !self.social.open
                    && self
                        .me
                        .is_some_and(|id| self.room.members.contains_key(&id));
                let nav_right = if fluent_room {
                    self.room_layout(r).rail.right()
                } else {
                    r.left() + rooms::lobby_width(r.width())
                };
                if fluent_surface {
                    p.rect_filled(
                        r.with_min_x(nav_right).with_max_y(r.bottom() - 1.),
                        0,
                        swatch().bg,
                    );
                    self.room_surface(ui, r.with_max_x(nav_right), fluent::Strip::Caption);
                }
                let at = r.left_center()
                    + vec2(
                        if fluent_surface { 30. } else { 23. },
                        if fluent_surface { 4. } else { 0. },
                    );
                if fluent_surface {
                    if fluent_room && !self.room_dialog_open() && !self.members_drawer {
                        let logo = r
                            .with_max_x(r.left() + 60.)
                            .with_min_x(r.left() + border)
                            .with_min_y(r.top() + border);
                        let hit = ui
                            .interact(logo, ui.id().with("sections"), Sense::click())
                            .on_hover_cursor(CursorIcon::PointingHand);
                        let title = if self.hub.sidebar.sections_expanded {
                            "Skrýt názvy sekcí"
                        } else {
                            "Zobrazit názvy sekcí"
                        };
                        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, title));
                        let (fill, edge) =
                            controls::interaction(&hit, Color32::TRANSPARENT, Color32::TRANSPARENT);
                        panel(&p, logo, 0, fill, edge);
                        controls::reveal(&p, &hit, logo);
                        if hit.on_hover_text(title).clicked() {
                            self.hub.sidebar.drawer = false;
                            self.hub.sidebar.sections_expanded ^= true;
                        }
                    }
                    text(&p, r.left() + 74., at.y, "BitWave", 16., swatch().text);
                } else {
                    text(
                        &p,
                        at.x + 18.,
                        at.y,
                        if private {
                            "BitWave"
                        } else {
                            concat!("v", env!("CARGO_PKG_VERSION"))
                        },
                        13.,
                        swatch().sub,
                    );
                }
                let time = hover_phase(
                    ui,
                    "title-wave",
                    Rect::from_center_size(at, vec2(30., 28.)),
                    self.effects.moving && !private,
                );
                for (i, h) in [5., 12., 18., 10., 6.].into_iter().enumerate() {
                    let wave = (time + i as f32 * 1.7).sin() * 3. * (time * 0.5).sin();
                    p.rect_filled(
                        Rect::from_center_size(
                            at + vec2((i as f32 - 2.) * 4., 0.),
                            vec2(2.5, h + wave),
                        ),
                        2,
                        swatch().accent,
                    );
                }
                let buttons = r.right() - 3. * BUTTON;
                let drag = r
                    .shrink2(vec2(border, 0.))
                    .with_min_y(r.top() + border)
                    .with_min_x(r.left() + if fluent_room { 60. } else { border })
                    .with_max_x(buttons);
                if private {
                    drag_region(ui, drag, maximized);
                } else {
                    let start = if fluent_surface {
                        nav_right.max(r.left() + 150.)
                    } else {
                        r.left() + 110.
                    };
                    drag_region(ui, drag.with_max_x(start), maximized);
                    self.caption_tools(
                        ui,
                        r.with_min_x(start).with_max_x(buttons),
                        available,
                        maximized,
                    );
                }
                for (i, glyph) in [
                    Control::Minimize,
                    if maximized {
                        Control::Restore
                    } else {
                        Control::Maximize
                    },
                    Control::Close,
                ]
                .into_iter()
                .enumerate()
                {
                    let area = rect(buttons + i as f32 * BUTTON, r.top(), BUTTON, HEIGHT);
                    let core = area.intersect(
                        r.with_min_y(r.top() + border)
                            .with_max_x(r.right() - border),
                    );
                    if control(ui, glyph, area, core, self.alerts.attached) {
                        match glyph {
                            Control::Minimize => {
                                ctx.send_viewport_cmd(ViewportCommand::Minimized(true))
                            }
                            Control::Restore | Control::Maximize => {
                                ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized))
                            }
                            Control::Close => return true,
                        }
                    }
                }
                false
            })
            .inner
    }
}

fn drag_region(ui: &Ui, area: Rect, maximized: bool) {
    if !area.is_positive() {
        return;
    }
    let drag = ui.interact(
        area,
        ui.id().with(("caption-drag", area.left().to_bits())),
        Sense::click_and_drag(),
    );
    if drag.double_clicked() {
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if drag.drag_started_by(PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Control {
    Minimize,
    Maximize,
    Restore,
    Close,
}

fn control(ui: &Ui, glyph: Control, r: Rect, hit: Rect, tray: bool) -> bool {
    let label = match glyph {
        Control::Minimize => "Minimalizovat",
        Control::Maximize => "Maximalizovat",
        Control::Restore => "Obnovit velikost",
        Control::Close if tray => "Skrýt do oznamovací oblasti",
        Control::Close => "Zavřít BitWave",
    };
    let response = ui.interact(
        hit,
        ui.id().with(("window-button", glyph as u8)),
        Sense::click(),
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    let p = ui.painter();
    let hot = response.hovered() || response.has_focus();
    if hot {
        p.rect_filled(
            r,
            0,
            if glyph == Control::Close {
                ROSE
            } else {
                swatch().action
            },
        );
    }
    let at = r.center();
    let stroke = Stroke::new(
        1.2_f32,
        if hot && glyph == Control::Close {
            swatch().ink
        } else {
            swatch().text
        },
    );
    match glyph {
        Control::Minimize => {
            p.hline(at.x - 5. ..=at.x + 5., at.y, stroke);
        }
        Control::Maximize => {
            p.rect_stroke(
                Rect::from_center_size(at, vec2(11., 11.)),
                2,
                stroke,
                StrokeKind::Inside,
            );
        }
        Control::Restore => {
            let front = Rect::from_center_size(at + vec2(-1., 1.), vec2(9., 9.));
            p.rect_stroke(
                front.translate(vec2(3., -3.)),
                2,
                stroke,
                StrokeKind::Inside,
            );
            p.rect(
                front,
                2,
                if hot { swatch().action } else { swatch().input },
                stroke,
                StrokeKind::Inside,
            );
        }
        Control::Close => {
            for dy in [-5., 5.] {
                let v = vec2(5., dy);
                p.line_segment([at - v, at + v], stroke);
            }
        }
    }
    response.on_hover_text(label).clicked()
}

fn direction(window: Rect, at: Pos2) -> Option<(ResizeDirection, CursorIcon)> {
    if !window.contains(at) {
        return None;
    }
    let left = at.x - window.left() < EDGE;
    let right = window.right() - at.x < EDGE;
    let top = at.y - window.top() < EDGE;
    let bottom = window.bottom() - at.y < EDGE;
    use ResizeDirection as D;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some((D::NorthWest, CursorIcon::ResizeNwSe)),
        (true, _, _, true) => Some((D::SouthWest, CursorIcon::ResizeNeSw)),
        (_, true, true, _) => Some((D::NorthEast, CursorIcon::ResizeNeSw)),
        (_, true, _, true) => Some((D::SouthEast, CursorIcon::ResizeNwSe)),
        (true, _, _, _) => Some((D::West, CursorIcon::ResizeHorizontal)),
        (_, true, _, _) => Some((D::East, CursorIcon::ResizeHorizontal)),
        (_, _, true, _) => Some((D::North, CursorIcon::ResizeVertical)),
        (_, _, _, true) => Some((D::South, CursorIcon::ResizeVertical)),
        _ => None,
    }
}

fn resize_edges(ctx: &Context) {
    if ctx.memory(|m| m.top_modal_layer().is_some()) {
        return;
    }
    let (pointer, pressed) = ctx.input(|i| (i.pointer.interact_pos(), i.pointer.primary_pressed()));
    if let Some((dir, cursor)) = pointer.and_then(|at| direction(ctx.content_rect(), at)) {
        ctx.set_cursor_icon(cursor);
        if pressed {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Event as UiEvent;

    fn render(ctx: &Context, app: &mut BitWave, events: Vec<UiEvent>) -> (FullOutput, f32) {
        let mut top = -1.;
        let out = ctx.run(
            RawInput {
                screen_rect: Some(rect(0., 0., 860., 626.)),
                events,
                ..Default::default()
            },
            |ctx| {
                app.test_caption(ctx);
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    top = ui.max_rect().top();
                });
            },
        );
        (out, top)
    }

    fn click(ctx: &Context, app: &mut BitWave, at: Pos2) -> FullOutput {
        let events = |pressed| {
            vec![
                UiEvent::PointerMoved(at),
                UiEvent::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        render(ctx, app, events(true));
        render(ctx, app, events(false)).0
    }

    #[test]
    fn caption_center_is_window_chrome_and_native_mode_reserves_no_space() {
        let ctx = Context::default();
        let mut app = BitWave::default();
        app.preferences.appearance.custom_title = true;
        let point = pos2(430., 18.);
        let (out, top) = render(&ctx, &mut app, vec![]);
        assert_eq!(top, HEIGHT);
        assert!(!out.shapes.iter().any(|entry| matches!(&entry.shape,
            Shape::Text(t) if t.galley.text()=="Ctrl + K")));
        click(&ctx, &mut app, point);
        assert!(!app.quick.open);
        let result = click(&ctx, &mut app, point);
        assert!(
            result.viewport_output[&ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::Maximized(true))
        );
        assert!(!app.quick.open);
        app.preferences.appearance.custom_title = false;
        let (out, top) = render(&ctx, &mut app, vec![]);
        assert_eq!(top, 0.);
        assert!(
            out.viewport_output[&ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::Decorations(true))
        );
    }

    #[test]
    fn pin_is_root_only_and_suspended_while_private() {
        let ctx = Context::default();
        let mut a = BitWave::default();
        let at = pos2(700., 19.);
        render(&ctx, &mut a, vec![]);
        let level = |out: FullOutput, want| {
            out.viewport_output[&ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::WindowLevel(want))
        };
        assert!(level(click(&ctx, &mut a, at), WindowLevel::AlwaysOnTop));
        assert!(a.preferences.appearance.always_on_top);
        a.alerts.private = true;
        assert!(level(render(&ctx, &mut a, vec![]).0, WindowLevel::Normal));
        a.alerts.private = false;
        assert!(level(
            render(&ctx, &mut a, vec![]).0,
            WindowLevel::AlwaysOnTop
        ));
        assert!(level(click(&ctx, &mut a, at), WindowLevel::Normal));
        assert!(!a.preferences.appearance.always_on_top);
    }

    #[test]
    fn bell_is_separate_from_chat_and_respects_blocking_dialogs() {
        let ctx = Context::default();
        let mut a = BitWave::default();
        a.alerts.notify(alerts::Kind::Message, "Eva", "Skryté");
        let at = pos2(665., 19.);
        render(&ctx, &mut a, vec![]);
        click(&ctx, &mut a, at);
        assert!(a.alerts.center_open && a.room_dialog_open());
        assert_eq!(a.alerts.center_unread(), 1);
        assert_eq!(a.alerts.unread, 1);
        a.alerts.center_open = false;
        a.quick.open = true;
        render(&ctx, &mut a, vec![]);
        click(&ctx, &mut a, at);
        assert!(!a.alerts.center_open && a.quick.open);
    }

    #[test]
    fn caption_does_not_offer_to_stop_another_presenter() {
        let ctx = Context::default();
        let mut a = BitWave {
            me: Some(1),
            ..Default::default()
        };
        a.room.sharing = Some(2);
        let labels = |app: &mut BitWave| {
            render(&ctx, app, vec![])
                .0
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let viewer = labels(&mut a);
        assert!(
            !viewer
                .iter()
                .any(|t| t == "Sdílíš obrazovku" || t == "Ukončit sdílení")
        );
        a.room.sharing = Some(1);
        assert!(labels(&mut a).iter().any(|t| t == "Sdílíš obrazovku"));
        a.alerts.private = true;
        assert!(
            !labels(&mut a)
                .iter()
                .any(|t| t == "Sdílíš obrazovku" || t == "Ukončit sdílení")
        );
    }

    #[test]
    fn caption_controls_and_resize_zones_use_logical_points() {
        let window = rect(12., 10., 860., 626.);
        assert_eq!(
            direction(window, window.left_top()).unwrap().0,
            ResizeDirection::NorthWest
        );
        assert_eq!(
            direction(window, window.right_bottom()).unwrap().0,
            ResizeDirection::SouthEast
        );
        assert_eq!(
            direction(window, window.center_bottom()).unwrap().0,
            ResizeDirection::South
        );
        assert_eq!(
            direction(window, window.left_center()).unwrap().0,
            ResizeDirection::West
        );
        assert_eq!(direction(window, window.center()), None);
        assert_eq!(direction(window, pos2(0., 0.)), None);
        let ctx = Context::default();
        let mut app = BitWave::default();
        app.preferences.appearance.custom_title = true;
        render(&ctx, &mut app, vec![]);
        let output = click(&ctx, &mut app, pos2(860. - 1.5 * BUTTON, HEIGHT / 2.));
        assert!(
            output.viewport_output[&ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::Maximized(true))
        );
        let output = click(&ctx, &mut app, pos2(860. - 2.5 * BUTTON, HEIGHT / 2.));
        assert!(
            output.viewport_output[&ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::Minimized(true))
        );
        assert!(!app.quick.open);
    }
}
