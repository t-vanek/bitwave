//! A short-lived index of permitted alerts, independent of chat read cursors.
//! No preview, name, invitation, file path or other user content is cached.
use super::*;

pub(super) struct Notice {
    id: u64,
    target: Target,
    kind: Kind,
    summary: &'static str,
    time: chrono::DateTime<chrono::Local>,
    read: bool,
}

impl Alerts {
    pub(super) fn record_notice(&mut self, target: Target, kind: Kind, summary: &'static str) {
        self.notice_serial = self.notice_serial.wrapping_add(1);
        self.inbox.push_front(Notice {
            id: self.notice_serial,
            target,
            kind,
            summary,
            time: chrono::Local::now(),
            read: matches!(target, Target::Room(_)) && kind == Kind::Message && self.reading,
        });
        self.inbox.truncate(64);
    }

    pub(in crate::app) fn center_unread(&self) -> usize {
        self.inbox.iter().filter(|n| !n.read).count()
    }

    pub(in crate::app) fn clear_center(&mut self) {
        self.center_open = false;
        self.inbox.clear();
    }

    pub(super) fn read_latest(&mut self, target: Target, kind: Kind) {
        if let Some(item) = self
            .inbox
            .iter_mut()
            .find(|n| n.target == target && n.kind == kind)
        {
            item.read = true;
        }
    }

    pub(super) fn finish_call_notice(&mut self, target: Target) {
        for notice in &mut self.inbox {
            if notice.target == target && notice.kind == Kind::Call {
                notice.read = true;
            }
        }
    }

    fn mark_all(&mut self) {
        for item in &mut self.inbox {
            item.read = true;
        }
    }
}

impl BitWave {
    pub(super) fn prune_notices(&mut self) {
        self.alerts.inbox.retain(|n| match n.target {
            Target::Room(id) => id == self.tab_id || self.hub.parked().any(|r| r.id == id),
            _ => true,
        });
    }

    pub(super) fn follow_notice(&mut self, target: Target) {
        self.alerts.center_open = false;
        match target {
            Target::Updates => self.open_tab(Tab::Updates),
            Target::Social(destination) => self.alerts.social_jump = Some(destination),
            Target::Room(id) if id != self.tab_id => self.hub.jump(id),
            Target::Room(_) => {
                self.leave_people();
                self.alerts.jump = true;
            }
        }
    }

    fn notice_location(&self, target: Target, masked: bool) -> &str {
        match target {
            Target::Updates => "Centrum aktualizací",
            Target::Social(Request(_)) => "Přátelé",
            Target::Social(Direct(key) | DirectCall(key))
                if !masked && self.alerts.prefs.previews =>
            {
                self.quick_friends()
                    .find_map(|(id, name)| (id == key).then_some(name))
                    .unwrap_or("Soukromé zprávy")
            }
            Target::Social(Direct(_)) => "Soukromé zprávy",
            Target::Social(DirectCall(_)) => "Soukromý hovor",
            Target::Room(_) if masked => "Místnost",
            Target::Room(id) if id == self.tab_id => &self.find.title,
            Target::Room(id) => self
                .hub
                .parked()
                .find(|s| s.id == id)
                .map_or("Místnost", |s| s.title),
        }
    }

    pub(super) fn notice_center(&mut self, ctx: &Context) {
        self.alerts.center_open = false;
        if self.alerts.private
            || self.alerts.hidden
            || self.media_locked()
            || self.endpoint.updating()
            || self.room_dialog_open()
            || self.find.offline.is_some()
            || ctx.input(|i| i.viewport().minimized.unwrap_or(false))
        {
            return;
        }
        let masked = self.alerts.sharing_display || self.sharing_display();
        let mut close = false;
        let mut picked = None;
        let modal = Self::dialog("notification-center").show(ctx, |ui| {
            Self::dialog_style(ui);
            let width = (ctx.content_rect().width() - 96.).min(480.);
            ui.set_width(width);
            let (header, _) = ui.allocate_exact_size(vec2(width, 34.), Sense::hover());
            let paint = swatch();
            icon(
                ui.painter(),
                header.left_center() + vec2(12., 0.),
                Icon::Bell,
                paint.accent,
            );
            text(
                ui.painter(),
                header.left() + 34.,
                header.center().y,
                "Centrum oznámení",
                20.,
                paint.text,
            );
            close = icon_button(
                ui,
                header.with_min_x(header.right() - 34.),
                Icon::Close,
                "Zavřít",
                paint.field,
                paint.sub,
            );
            ui.separator();
            if self.alerts.inbox.is_empty() {
                ui.add_space(24.);
                ui.vertical_centered(|ui| {
                    ui.label("Zatím žádná oznámení");
                });
                ui.add_space(24.);
            } else {
                let count = self.alerts.center_unread();
                ui.horizontal(|ui| {
                    ui.colored_label(paint.sub, format!("Nepřečteno {count}"));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .action_button("Vymazat seznam")
                            .on_hover_text("Zprávy v chatech zůstanou beze změny")
                            .clicked()
                        {
                            self.alerts.inbox.clear();
                        }
                        if ui
                            .add_enabled(
                                count > 0,
                                controls::secondary("Označit vše jako přečtené"),
                            )
                            .clicked()
                        {
                            self.alerts.mark_all();
                        }
                    });
                });
                ScrollArea::vertical()
                    .id_salt("notices")
                    .max_height((ctx.content_rect().height() - 244.).min(390.))
                    .show(ui, |ui| {
                        for (i, n) in self.alerts.inbox.iter().enumerate() {
                            let location = self.notice_location(n.target, masked);
                            let (r, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 54.),
                                Sense::hover(),
                            );
                            let hit = ui
                                .interact(r, ui.id().with(("notice", n.id)), Sense::click())
                                .on_hover_cursor(CursorIcon::PointingHand);
                            hit.widget_info(|| {
                                WidgetInfo::labeled(
                                    WidgetType::Button,
                                    true,
                                    format!("{} · {location}", n.summary),
                                )
                            });
                            let p = ui.painter();
                            let base = if n.read {
                                Color32::TRANSPARENT
                            } else {
                                paint.field
                            };
                            let (fill, edge) =
                                controls::interaction(&hit, base, Color32::TRANSPARENT);
                            p.rect(r, 5, fill, Stroke::new(1_f32, edge), StrokeKind::Inside);
                            controls::reveal(p, &hit, r);
                            let glyph = match (n.target, n.kind) {
                                (Target::Updates, _) => Icon::Update,
                                (_, Kind::Call) => Icon::Phone,
                                (Target::Social(Request(_)), _) => Icon::Members,
                                (_, Kind::Viewer) => Icon::Display,
                                (_, Kind::Message) => Icon::Chat,
                                _ => Icon::Members,
                            };
                            icon(
                                p,
                                r.left_center() + vec2(22., 0.),
                                glyph,
                                if n.read { paint.sub } else { paint.accent },
                            );
                            if !n.read {
                                p.circle_filled(
                                    r.right_center() - vec2(13., 0.),
                                    3.5,
                                    paint.accent,
                                );
                            }
                            text(p, r.left() + 45., r.top() + 17., n.summary, 15., paint.text);
                            fit_text(
                                p,
                                r.with_min_x(r.left() + 45.)
                                    .with_max_x(r.right() - 34.)
                                    .with_min_y(r.top() + 23.),
                                location,
                                13.,
                                paint.sub,
                            );
                            text(
                                p,
                                r.right() - 108.,
                                r.top() + 17.,
                                &n.time.format("%d.%m. %H:%M").to_string(),
                                12.,
                                paint.sub,
                            );
                            if hit.clicked() {
                                picked = Some(i);
                            }
                        }
                    });
            }
            ui.separator();
            settings_ui::hint(
                ui,
                if masked {
                    "Při sdílení plochy jsou jména i názvy místností skryté."
                } else {
                    "Posledních 64 oznámení jen do uzamčení nebo ukončení aplikace."
                },
            );
        });
        if !close && !modal.should_close() {
            if let Some(item) = picked.and_then(|i| self.alerts.inbox.get_mut(i)) {
                item.read = true;
                let target = item.target;
                self.follow_notice(target);
                ctx.request_repaint();
            } else {
                self.alerts.center_open = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permitted_notices_have_independent_read_state_and_expire_on_lock() {
        let mut a = Alerts {
            quiet: true,
            ..Default::default()
        };
        a.notify(Kind::Message, "Eva", "Skryté");
        a.quiet = false;
        a.room.visuals = Some(false);
        a.notify(Kind::Message, "Eva", "Skryté");
        assert_eq!(a.center_unread(), 0);
        a.room.visuals = None;
        a.reading = true;
        a.notify(Kind::Message, "Eva", "Čtu");
        assert_eq!(a.center_unread(), 0);
        a.reading = false;
        for _ in 0..70 {
            a.notify(Kind::Message, "Eva", "Skryté");
        }
        assert_eq!(a.center_unread(), 64);
        a.mark_all();
        assert_eq!((a.unread, a.center_unread()), (73, 0));
        a.direct_notice([3; 32], false);
        a.update_notice("Test");
        assert_eq!(a.center_unread(), 2);
        a.read_latest(Target::Social(Direct([3; 32])), Kind::Message);
        assert_eq!(a.center_unread(), 1);
        a.center_open = true;
        a.protect_notices(true);
        assert!(a.inbox.is_empty() && !a.center_open);
        a.notify(Kind::Message, "Eva", "Tajné");
        assert_eq!(a.center_unread(), 0);
    }

    #[test]
    fn direct_notices_keep_the_destination_when_previews_are_hidden() {
        let mut a = BitWave::direct_fixture();
        a.alerts.protect_notices(false);
        a.alerts.focused = true;
        a.alerts.prefs.previews = false;
        let (peer, name) = a.quick_friends().next().unwrap();
        let name = name.to_owned();
        a.open_friends(false);
        a.alerts.direct_notice(peer, false);
        let toast = a.alerts.toast.as_ref().unwrap();
        let target = toast.target;
        assert_eq!(target, Target::Social(Direct(peer)));
        assert!(!toast.title.contains(&name) && !toast.text.contains(&name));
        assert_eq!(a.notice_location(target, false), "Soukromé zprávy");
        a.follow_notice(target);
        a.poll_social_notice();
        assert!(a.social.open && a.social.conversations);
        a.alerts.prefs.previews = true;
        assert_eq!(a.notice_location(target, false), name);
        assert_eq!(a.notice_location(target, true), "Soukromé zprávy");
    }

    #[test]
    fn ringing_and_messages_from_the_same_peer_keep_separate_read_state() {
        let mut a = BitWave::default();
        a.alerts.focused = true;
        let peer = [4; 32];
        a.alerts.direct_notice(peer, true);
        a.alerts.direct_notice(peer, false);
        a.alerts.direct_notice([5; 32], false);
        assert_eq!(a.alerts.center_unread(), 3);
        a.desktop_notice_click();
        assert_eq!(a.alerts.social_jump, Some(DirectCall(peer)));
        assert!(a.alerts.inbox[2].read);
        assert!(!a.alerts.inbox[1].read && !a.alerts.inbox[0].read);
        a.alerts.stop_direct_ring();
        assert!(a.alerts.ringing.is_none() && a.alerts.toast.is_none());
        assert_eq!(a.alerts.center_unread(), 2);
        a.follow_notice(a.alerts.inbox[0].target);
        assert_eq!(a.alerts.social_jump, Some(Direct([5; 32])));
    }

    #[test]
    fn center_redacts_room_titles_and_never_renders_preview_content() {
        let ctx = Context::default();
        let mut a = BitWave::default();
        a.find.title = "Soukromá místnost".into();
        a.alerts.prefs.previews = true;
        a.alerts.notify(Kind::Message, "Vojta", "Heslo");
        a.alerts.center_open = true;
        let labels = |a: &mut BitWave| {
            let mut out = FullOutput::default();
            for _ in 0..4 {
                out = ctx.run(
                    RawInput {
                        screen_rect: Some(rect(0., 0., 860., 626.)),
                        ..Default::default()
                    },
                    |ctx| a.notices(ctx),
                );
            }
            out.shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        let open = labels(&mut a);
        assert!(
            open.contains("Soukromá místnost") && open.contains("Nová zpráva"),
            "{open}"
        );
        assert!(!open.contains("Vojta") && !open.contains("Heslo"));
        a.alerts.set_display_sharing(true);
        assert!(!labels(&mut a).contains("Soukromá místnost"));
        a.alerts.direct_notice([3; 32], false);
        a.tab_id = 7;
        a.prune_notices();
        assert_eq!(a.alerts.inbox.len(), 1);
        assert_eq!(a.alerts.inbox[0].target, Target::Social(Direct([3; 32])));
    }
}
