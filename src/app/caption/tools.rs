use super::*;

const AMBER: Color32 = Color32::from_rgb(255, 202, 130);
const STEP: f32 = 34.;

// The hit id includes the source room so a release after a room change
// cannot stop a different stream or transfer a click to a different tool.
#[derive(Clone, Copy, Hash)]
enum Action {
    Travel(bool),
    Call(Option<u64>),
    Video(u64),
    Stop(u64),
    Notices,
    Pin,
    Network,
    Update,
}

impl BitWave {
    pub(in crate::app) fn pin_label(&self) -> &'static str {
        if self.preferences.appearance.always_on_top {
            "Odepnout okno"
        } else {
            "Připnout okno vždy navrchu"
        }
    }

    pub(in crate::app) fn toggle_pin(&mut self) {
        self.preferences.appearance.always_on_top ^= true;
        self.save_panel_layout();
    }

    pub(super) fn apply_window_level(&self, ctx: &Context, private: bool) {
        let pinned = self.preferences.appearance.always_on_top && !private && !self.alerts.hidden;
        let key = Id::new("root-window-pinned");
        let changed = ctx.data_mut(|d| {
            let last = d.get_temp::<bool>(key);
            if last == Some(pinned) {
                return false;
            }
            d.insert_temp(key, pinned);
            last.is_some() || pinned
        });
        if changed {
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if pinned {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            }));
        }
    }

    fn caption_action(&mut self, action: Action) {
        match action {
            Action::Travel(forward) => self.navigate(forward),
            Action::Call(None) => self.open_direct_call(),
            Action::Call(Some(id)) if id == self.tab_id => {
                if self.social.open {
                    self.leave_people();
                } else {
                    self.open_tab(Tab::Voice);
                }
            }
            Action::Call(Some(id)) => self.hub.select(id),
            Action::Video(_) => self.open_tab(Tab::Performance),
            Action::Stop(id) => self.with_owner(|a| {
                if a.tab_id == id
                    && (a.sharing.is_some()
                        || a.requesting
                        || (a.me.is_some() && a.room.sharing == a.me))
                {
                    a.stop_share();
                }
            }),
            Action::Notices => self.alerts.center_open = true,
            Action::Pin => self.toggle_pin(),
            Action::Network => self.open_tab(Tab::Network),
            Action::Update => self.open_tab(Tab::Updates),
        }
    }

    pub(super) fn caption_tools(&mut self, ui: &mut Ui, r: Rect, available: bool, maximized: bool) {
        let paint = swatch();
        let top = r.top() + EDGE;
        let mut left = r.left() + 4.;
        let mut right = r.right() - 5.;
        let mut clicked = None;
        for forward in [false, true] {
            let area = rect(left, top, 32., HEIGHT - EDGE - 2.);
            let hint = if forward {
                "Vpřed  ·  Alt + →"
            } else {
                "Zpět  ·  Alt + ←"
            };
            let action = Action::Travel(forward);
            let enabled = available && self.can_navigate(forward);
            if tool(ui, area, action, hint, enabled, paint.text, "") {
                clicked = Some(action);
            }
            left += STEP;
        }

        let reconnecting = self.room.reconnecting || self.hub.parked().any(|s| s.room.reconnecting);
        let pinned = self.preferences.appearance.always_on_top;
        let unread = self.alerts.center_unread();
        let bell = if unread == 0 {
            "Centrum oznámení".into()
        } else {
            format!("Centrum oznámení · Nepřečteno {unread}")
        };
        for (action, show, hint, color) in [
            (
                Action::Pin,
                true,
                self.pin_label(),
                if pinned { paint.accent } else { paint.sub },
            ),
            (
                Action::Notices,
                true,
                bell.as_str(),
                if unread > 0 { paint.accent } else { paint.sub },
            ),
            (
                Action::Update,
                self.ready,
                "Aktualizace je připravena",
                paint.accent,
            ),
            (
                Action::Network,
                reconnecting,
                "Obnovuji spojení · Nastavení sítě",
                AMBER,
            ),
        ] {
            if !show {
                continue;
            }
            right -= STEP;
            let area = rect(right, top, 32., HEIGHT - EDGE - 2.);
            if matches!(action, Action::Pin) && pinned {
                ui.painter().rect_filled(area, 4, paint.selected);
            }
            if tool(ui, area, action, hint, available, color, "") {
                clicked = Some(action);
            }
            if matches!(action, Action::Notices) && unread != 0 {
                let badge = Rect::from_center_size(
                    area.center() + vec2(9., -7.),
                    vec2(if unread > 9 { 21. } else { 15. }, 15.),
                );
                ui.painter().rect_filled(badge, 7, paint.accent);
                center(
                    ui.painter(),
                    badge.center(),
                    &unread.to_string(),
                    11.,
                    paint.ink,
                );
            }
        }

        // At minimum width keep the stop control and a clear drag surface.
        // Text collapses before hit targets do.
        let mut space = (right - left - 56.).max(0.);
        let other = self
            .hub
            .parked()
            .find(|s| s.calling || s.requesting || s.presenting);
        let (id, name, call, sharing, pending) = if let Some(other) = other {
            (
                other.id,
                other.title,
                other.calling,
                other.presenting,
                other.requesting,
            )
        } else {
            (
                self.tab_id,
                self.find.title.as_str(),
                self.call.is_some(),
                self.sharing.is_some() || (self.me.is_some() && self.room.sharing == self.me),
                self.requesting,
            )
        };
        let direct = self.dm_calling();
        let video = sharing || pending;
        let calling = call || direct;
        let reserve = if calling { STEP } else { 0. };
        let (screen, stop) = match space - reserve {
            w if w >= 302. => (156., 146.),
            w if w >= 190. => (156., STEP),
            w if w >= 180. => (STEP, 146.),
            _ => (STEP, STEP),
        };
        if video {
            space -= stop + screen;
        }
        if calling {
            let target = (!direct).then_some(id);
            let hint = match target {
                None => "Otevřít soukromý hovor",
                Some(tab) if tab == self.tab_id && !self.social.open => "Nastavení zvuku hovoru",
                Some(_) => "Vrátit se do místnosti s hovorem",
            };
            let width = if space >= 86. { space.min(206.) } else { STEP };
            let label = if width < 86. {
                String::new()
            } else if direct && width >= 150. {
                "Soukromý hovor".into()
            } else if direct || name.is_empty() || width < 118. || self.sharing_display() {
                "Hovor".into()
            } else {
                format!("Hovor · {name}")
            };
            let action = Action::Call(target);
            if tool(
                ui,
                rect(left, top, width - 3., HEIGHT - EDGE - 2.),
                action,
                hint,
                available,
                paint.accent,
                &label,
            ) {
                clicked = Some(action);
            }
            left += width;
        }
        if video {
            let label = if screen == STEP {
                ""
            } else if !sharing {
                "Čekám na sdílení"
            } else {
                "Sdílíš obrazovku"
            };
            for (action, width, hint, color, label) in [
                (
                    Action::Video(id),
                    screen,
                    "Výkon a statistiky sdílení obrazovky",
                    AMBER,
                    label,
                ),
                (
                    Action::Stop(id),
                    stop,
                    if sharing { "Ukončit sdílení" } else { "Zrušit žádost" },
                    paint.danger,
                    if stop == STEP { "" } else if sharing { "Ukončit sdílení" } else { "Zrušit žádost" },
                ),
            ] {
                if tool(
                    ui,
                    rect(left, top, width - 3., HEIGHT - EDGE - 2.),
                    action,
                    hint,
                    available
                        || (matches!(action, Action::Stop(_))
                            && !self.room_dialog_open()
                            && self.find.offline.is_none()
                            && !Popup::is_any_open(ui.ctx())),
                    color,
                    label,
                ) {
                    clicked = Some(action);
                }
                left += width;
            }
        }
        drag_region(
            ui,
            r.with_min_y(if maximized { r.top() } else { top })
                .with_min_x(left)
                .with_max_x(right),
            maximized,
        );
        if let Some(action) = clicked {
            self.caption_action(action);
            self.apply_window_level(ui.ctx(), false);
            ui.ctx().request_repaint();
        }
    }
}

fn tool(
    ui: &Ui,
    r: Rect,
    action: Action,
    hint: &str,
    enabled: bool,
    color: Color32,
    label: &str,
) -> bool {
    let hit = ui.interact(
        r,
        ui.id().with(("caption-tool", action)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, hint));
    let p = ui.painter();
    let active = matches!(action, Action::Call(_) | Action::Video(_) | Action::Stop(_));
    let tint = if enabled {
        color
    } else {
        color.gamma_multiply(0.38)
    };
    let base = if active {
        tint.gamma_multiply(0.12)
    } else {
        Color32::TRANSPARENT
    };
    let accent = match action {
        Action::Stop(_) | Action::Video(_) | Action::Network => color,
        _ => swatch().accent,
    };
    let (fill, edge) = if enabled {
        controls::interaction_tinted(&hit, base, Color32::TRANSPARENT, accent)
    } else {
        (base, Color32::TRANSPARENT)
    };
    p.rect(r, 4, fill, Stroke::new(1_f32, edge), StrokeKind::Inside);
    if enabled {
        controls::reveal(p, &hit, r);
    }
    let at = if label.is_empty() {
        r.center()
    } else {
        r.left_center() + vec2(16., 0.)
    };
    match action {
        Action::Travel(forward) => {
            let sign = if forward { 1. } else { -1. };
            let stroke = Stroke::new(1.5_f32, tint);
            p.hline(at.x - 7. ..=at.x + 7., at.y, stroke);
            for y in [-5., 5.] {
                p.line_segment([at + vec2(sign * 2., y), at + vec2(sign * 7., 0.)], stroke);
            }
        }
        Action::Call(_) => {
            for (i, h) in [5., 11., 16., 9., 5.].into_iter().enumerate() {
                p.rect_filled(
                    Rect::from_center_size(at + vec2(3.5 * (i as f32 - 2.), 0.), vec2(1.8, h)),
                    1,
                    tint,
                );
            }
        }
        Action::Stop(_) => {
            p.rect_filled(Rect::from_center_size(at, vec2(10., 10.)), 1, tint);
        }
        Action::Video(_) => icon(p, at, Icon::Display, tint),
        Action::Notices => icon(p, at, Icon::Bell, tint),
        Action::Pin => icon(p, at, Icon::WindowTop, tint),
        Action::Network => icon(p, at, Icon::Network, tint),
        Action::Update => icon(p, at, Icon::Update, tint),
    }
    if !label.is_empty() {
        let arrow = !matches!(action, Action::Stop(_));
        let end = r.right() - if arrow { 22. } else { 4. };
        fit_text(
            p,
            r.with_min_x(r.left() + 30.).with_max_x(end),
            label,
            13.,
            tint,
        );
        if arrow {
            let tip = r.right_center() - vec2(10., 0.);
            p.add(Shape::line(
                vec![tip - vec2(4., 4.), tip, tip + vec2(-4., 4.)],
                Stroke::new(1.3_f32, tint),
            ));
        }
    }
    enabled
        && hit
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(hint)
            .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caption_returns_from_people_without_opening_audio_settings() {
        let mut app = BitWave::default();
        app.social.open = true;
        app.draft = "Rozepsaná zpráva".into();
        let room = app.tab_id;
        app.caption_action(Action::Call(Some(room)));
        assert!(!app.social.open);
        assert_eq!(app.tab_id, room);
        assert!(app.preferences.tab.is_none());
        assert_eq!(app.draft, "Rozepsaná zpráva");
    }
}
