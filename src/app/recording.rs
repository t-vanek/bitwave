//! Recording controls shared by the room, detached video and parked tabs.
use super::*;
use crate::av1::recording::Recording;

pub(super) fn active(room: &Room, me: Option<Peer>) -> bool {
    room.recording
        .as_ref()
        .is_some_and(|g| g.0.active() || g.0.requesting())
        || room
            .recording_info
            .recorder
            .is_some_and(|id| Some(id) != me)
        || !room.recording_pending.is_empty()
}

pub(super) fn status(ui: &mut Ui, room: &Room, me: Option<Peer>, area: Rect, overlay: bool) {
    let c = swatch();
    let ink = if overlay { Color32::WHITE } else { c.text };
    let rec = room.recording.as_ref().filter(|g| g.0.allowed());
    if !room.recording_pending.is_empty() {
        let label = format!(
            "Zastavuji nahrávání… Zbývá potvrdit {}",
            room.recording_pending.len()
        );
        fit_text(ui.painter(), area, &label, 13., AMBER);
        ui.allocate_rect(area, Sense::hover())
            .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &label));
        return;
    }
    let info = &room.recording_info;
    let (label, waiting) = if let Some(g) = rec.filter(|g| g.0.requesting() || g.0.active()) {
        (format!("Ty · {}", g.0.status().1), !g.0.writing())
    } else if let Some(id) = info.recorder.filter(|id| Some(*id) != me) {
        let name = room
            .members
            .get(&id)
            .map_or("neznámý účastník", |m| m.name.as_str());
        if info.waiting {
            (format!("{name} čeká na obraz"), true)
        } else {
            (format!("Nahrává {name}"), false)
        }
    } else {
        let label = if rec.is_none() {
            "Nahrávání zakázáno"
        } else if rec.is_some_and(|g| g.0.occupied()) {
            "Uvolňuji nahrávání…"
        } else {
            "Nikdo nenahrává"
        };
        fit_text(
            ui.painter(),
            area,
            label,
            13.,
            if overlay { Color32::LIGHT_GRAY } else { c.sub },
        );
        ui.allocate_rect(area, Sense::hover())
            .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, label));
        return;
    };
    let hit = ui
        .allocate_rect(area, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if hit.hovered() || hit.has_focus() {
        p.rect_stroke(area, 4, Stroke::new(1_f32, c.accent), StrokeKind::Inside);
    }
    p.circle_filled(
        area.left_center() + vec2(7., 0.),
        4.,
        if waiting { AMBER } else { c.danger },
    );
    let text_area = area.with_min_x(area.left() + 17.);
    fit_text(p, text_area, &label, 13., ink);
    let detail = format!("{label}\nV místnosti může nahrávat vždy jen jeden účastník.");
    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &detail));
    let hit = if Popup::is_id_open(ui.ctx(), Popup::default_response_id(&hit)) {
        hit
    } else {
        hit.on_hover_text(detail)
    };
    context_menu::surface(ui, Popup::from_toggle_button_response(&hit), 264., |ui| {
        ui.strong(label);
        ui.label("V místnosti může nahrávat vždy jen jeden účastník.");
    });
}

impl BitWave {
    pub(super) fn start_recording(&self, rec: &Recording, mp4: bool, title: &str) {
        if let Some(receipt) = rec.start(mp4) {
            self.hub
                .receipts
                .borrow_mut()
                .push_back((title.to_owned(), receipt));
        }
    }

    pub(super) fn recording_status(&self, ui: &mut Ui, area: Rect, overlay: bool) {
        status(ui, &self.room, self.me, area, overlay);
    }

    pub(super) fn recording_badge(&self, ui: &mut Ui, video: Rect) {
        if active(&self.room, self.me) {
            let area = rect(
                video.left() + 10.,
                video.top() + 10.,
                (video.width() - 145.).clamp(110., 258.),
                28.,
            );
            ui.painter()
                .rect_filled(area, 6, Color32::from_black_alpha(220));
            self.recording_status(ui, area.shrink2(vec2(5., 0.)), true);
        }
    }

    pub(super) fn recording_notifications(&mut self, ctx: &Context, background: bool) {
        if self.media_locked()
            || self.alerts.private
            || self.alerts.hidden
            || self.endpoint.updating()
        {
            return;
        }
        let mut rooms: Vec<_> = self
            .hub
            .recording_rooms()
            .filter(|(_, _, room, me)| active(room, *me))
            .collect();
        let floating_here = self.hub.floating
            && self.can_float()
            && !self.remote_media()
            && !self.room_dialog_open()
            && !self.view.fullscreen;
        if (self.social.open || (background && !floating_here)) && active(&self.room, self.me) {
            rooms.push((self.tab_id, &self.find.title, &self.room, self.me));
        }
        // Keep the user's own stop action visible even if a different tab
        // has somebody else recording.
        rooms.sort_by_key(|(_, _, room, _)| {
            !room
                .recording
                .as_ref()
                .is_some_and(|g| g.0.active() || g.0.requesting())
        });
        let mut select = None;
        if !rooms.is_empty() {
            // Keep a single strip even with several simultaneous recordings.
            let mut rows = |ui: &mut Ui| {
                let mut r = ui.max_rect().shrink2(vec2(8., 4.));
                if background || self.view.fullscreen {
                    let drag = r.with_max_x(r.left() + 26.);
                    icon(ui.painter(), drag.center(), Icon::Wave, swatch().accent);
                    if ui.allocate_rect(drag, Sense::drag()).drag_started() {
                        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
                    }
                    r.min.x += 32.;
                }
                let (_, _, room, me) = rooms[0];
                let end = if let Some(g) = room
                    .recording
                    .as_ref()
                    .filter(|g| g.0.active() || g.0.requesting())
                {
                    if button(
                        ui,
                        r.with_min_x(r.right() - 132.),
                        if g.0.requesting() {
                            "Zrušit žádost"
                        } else {
                            "Zastavit záznam"
                        },
                        None,
                        swatch().danger,
                        swatch().ink,
                    ) {
                        g.0.stop();
                    }
                    r.right() - 140.
                } else {
                    r.right()
                };
                let title = r.with_max_x(r.left() + (r.width() * 0.32).min(245.));
                let label = if rooms.len() > 1 {
                    format!("{} · +{}", rooms[0].1, rooms.len() - 1)
                } else {
                    rooms[0].1.to_string()
                };
                let hit = ui
                    .allocate_rect(title, Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                hit.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, "Záznamy v místnostech")
                });
                ui.painter().rect_filled(title, 5, swatch().field);
                fit_text(ui.painter(), title.shrink(5.), &label, 14., swatch().text);
                if rooms.len() == 1 {
                    if hit.clicked() {
                        select = Some(rooms[0].0);
                    }
                } else {
                    context_menu::surface(
                        ui,
                        Popup::from_toggle_button_response(&hit),
                        320.,
                        |ui| {
                            for &(id, name, room, me) in &rooms {
                                ui.push_id(id, |ui| {
                                    if ui.button(name).clicked() {
                                        select = Some(id);
                                    }
                                    let (r, _) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 26.),
                                        Sense::hover(),
                                    );
                                    status(ui, room, me, r, false);
                                    if let Some(g) = room
                                        .recording
                                        .as_ref()
                                        .filter(|g| g.0.active() || g.0.requesting())
                                        && ui
                                            .button(if g.0.requesting() {
                                                "Zrušit žádost"
                                            } else {
                                                "Zastavit záznam"
                                            })
                                            .clicked()
                                    {
                                        g.0.stop();
                                    }
                                });
                            }
                        },
                    );
                }
                status(
                    ui,
                    room,
                    me,
                    r.with_min_x(title.right() + 8.).with_max_x(end),
                    false,
                );
            };
            if background || self.view.fullscreen {
                ctx.show_viewport_immediate(
                    ViewportId::from_hash_of("parked-recording"),
                    ViewportBuilder::default()
                        .with_title("BitWave · Záznamy")
                        .with_inner_size([520., 42.])
                        .with_active(false)
                        .with_always_on_top()
                        .with_decorations(false)
                        .with_taskbar(false)
                        .with_resizable(false),
                    |child, _| {
                        CentralPanel::default()
                            .frame(Frame::NONE.fill(swatch().panel))
                            .show(child, &mut rows);
                    },
                );
            } else {
                TopBottomPanel::top("parked-recording")
                    .exact_height(42.)
                    .resizable(false)
                    .frame(Frame::NONE.fill(swatch().panel))
                    .show(ctx, &mut rows);
            }
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        if let Some(id) = select {
            self.hub.select(id);
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        if background || self.view.fullscreen {
            return;
        }
        let receipts = self.hub.receipts.get_mut();
        if receipts.is_empty() {
            return;
        }
        let Some((index, title, result)) = receipts
            .iter()
            .enumerate()
            .find_map(|(i, (name, r))| r.result().map(|message| (i, name.clone(), message)))
        else {
            ctx.request_repaint_after(Duration::from_millis(250));
            return;
        };
        TopBottomPanel::bottom("recording-result")
            .resizable(false)
            .frame(Frame::NONE.fill(swatch().panel).inner_margin(8.))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Zavřít").clicked() {
                        receipts.remove(index);
                    }
                    ui.label(format!("{title} · {result}"));
                });
            });
    }
}
