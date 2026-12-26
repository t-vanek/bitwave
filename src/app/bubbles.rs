use super::*;

pub(super) fn local_time(stamp: u64) -> (Option<chrono::NaiveDate>, String) {
    let Some(t) = i64::try_from(stamp)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
    else {
        return (None, String::new());
    };
    let local = t.with_timezone(&chrono::Local);
    (Some(local.date_naive()), local.format("%H:%M").to_string())
}

fn bubble_bounds(row: Rect, width: f32, mine: bool) -> Rect {
    let x = if mine {
        row.right() - width - 46.
    } else {
        row.left() + 46.
    };
    rect(x, row.top(), width, row.height())
}

impl Line {
    pub(super) fn content_top(grouped: bool) -> f32 {
        if grouped { 10. } else { 30. }
    }

    pub(super) fn continues(&self, prev: &Self) -> bool {
        let (Some((id, _)), Some((prev_id, _))) = (&self.author, &prev.author) else {
            return false;
        };
        if self.day.is_none()
            || self.day != prev.day
            || !matches!(self.stamp.checked_sub(prev.stamp), Some(0..=300_000))
        {
            return false;
        }
        match (&self.meta, &prev.meta) {
            (Some(a), Some(b)) => {
                a.key == b.key
                    && a.mine == b.mine
                    && a.historical == b.historical
                    && a.details.classical == b.details.classical
                    && !a.details.deleted
                    && !b.details.deleted
            }
            (None, None) => id == prev_id,
            _ => false,
        }
    }

    pub(super) fn draw(
        &self,
        ui: &mut Ui,
        w: f32,
        me: Option<Peer>,
        media: &mut media::Panel,
        lines: &VecDeque<Line>,
        grouped: bool,
    ) {
        let Some((id, signed_name)) = &self.author else {
            let (r, _) = ui.allocate_exact_size(vec2(w, 27.), Sense::hover());
            let p = ui.painter();
            let body = p.layout_no_wrap(self.body.clone(), FontId::proportional(13.), SUB);
            let half = body.size().x / 2.;
            let c = r.center();
            if half < r.width() / 2. - 36. {
                for sign in [1., -1.] {
                    let a = c.x + sign * (half + 12.);
                    let b = c.x + sign * (half + 32.);
                    p.hline(a.min(b)..=a.max(b), c.y, Stroke::new(1.0_f32, BORDER));
                }
            }
            p.with_clip_rect(r.intersect(ui.clip_rect()))
                .galley(c - body.size() / 2., body, SUB);
            return;
        };
        let mine = self.meta.as_ref().map_or(me == Some(*id), |m| m.mine);
        let photo = self.meta.as_ref().and_then(|m| m.image.as_ref());
        let historical = self.meta.as_ref().is_some_and(|m| m.historical);
        let details = self.meta.as_ref().map(|m| &m.details);
        let missing = details.filter(|d| d.missing_image);
        let deleted = details.is_some_and(|d| d.deleted);
        let menu = me.is_some() && details.is_some() && !deleted;
        let editable = mine && details.is_some_and(|d| d.editable);
        let actions = if menu {
            message_actions::toolbar_width(editable) + 8.
        } else {
            0.
        };
        let width = (w * 0.72).min(540.).min(w - 46. - actions).max(128.);
        let reply = details.and_then(|d| d.reply).filter(|_| !deleted);
        let edited = details.is_some_and(|d| d.revision > 0) && !deleted;
        let quote_height = if reply.is_some() { 34. } else { 0. };
        let reactions = details.map_or(0, |d| {
            d.counts.iter().filter(|n| **n > 0).count() + d.extra.len()
        });
        let per_row = (((width - 24.) / 60.) as usize).max(1);
        let reactions_height = reactions.div_ceil(per_row) as f32 * 32.;
        let name = self.display_name(&media.names);
        let suffix = match (mine, details.is_some_and(|d| d.classical)) {
            (true, true) => "  ·  Ty  ·  archiv Ed25519",
            (false, true) => "  ·  archiv Ed25519",
            (true, false) => "",
            _ => "",
        };
        let ink = if mine { media.look.ink() } else { color(*id) };
        let title = (!grouped).then(|| {
            ui.painter().layout_no_wrap(
                format!(
                    "{name}{suffix}{}",
                    if historical { "  ·  historie" } else { "" }
                ),
                FontId::proportional(14.),
                ink,
            )
        });
        let time = if edited {
            format!("upraveno  ·  {}", self.time)
        } else {
            self.time.clone()
        };
        let tint = if mine {
            Color32::from_rgb(155, 205, 196)
        } else {
            SUB
        };
        let clock = ui
            .painter()
            .layout_no_wrap(time, FontId::proportional(12.), tint);
        let clock_space = clock.size().x + 14.;
        let content_width = width - 30. - if grouped { clock_space } else { 0. };
        let top = Self::content_top(grouped);
        let body = crate::emoji::layout(
            ui.painter(),
            if deleted {
                "Zpráva byla smazána"
            } else {
                &self.body
            },
            16.,
            if deleted { SUB } else { TEXT },
            content_width,
        );
        let image_width = if missing.is_some() {
            content_width.min(230.)
        } else if photo.is_some() {
            content_width.min(340.)
        } else {
            0.
        };
        let image_height = if missing.is_some() {
            32.
        } else {
            image_width * 0.59
        };
        let content = body
            .size()
            .x
            .max(image_width)
            .max(if reply.is_some() { 310. } else { 0. });
        let first = title.as_ref().map_or(content, |g| g.size().x);
        let size = (content.max(first + clock_space) + 30.)
            .max(24. + reactions.min(per_row) as f32 * 60.)
            .min(width);
        let (row, response) = ui.allocate_exact_size(
            vec2(
                w,
                top + quote_height
                    + reactions_height
                    + if self.body.is_empty() && !deleted {
                        image_height.max(18.) + 12.
                    } else {
                        body.size().y
                            + 12.
                            + image_height
                            + if photo.is_some() || missing.is_some() {
                                8.
                            } else {
                                0.
                            }
                    },
            ),
            Sense::hover(),
        );
        if let Some(d) = details
            && media.jump == Some(d.id)
        {
            ui.scroll_to_rect(row, Some(Align::Center));
            media.jump = None;
            media.highlight = Some((d.id, Instant::now()));
        }
        if !ui.is_rect_visible(row) {
            return;
        }
        let mut r = bubble_bounds(row, size, mine);
        if media.moving
            && let Some(start) = self.entered
            && start.elapsed() < Duration::from_millis(180)
        {
            r = r.translate(vec2(0., 6. * (1. - motion::progress(start, 180.))));
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        let mut corners = CornerRadius::same(14);
        if mine {
            corners.ne = 4;
        } else {
            corners.nw = 4;
        }
        let p = ui.painter();
        let base = media.look.bubble(mine);
        let focused = media.highlight.is_some_and(|(id, since)| {
            details.is_some_and(|d| d.id == id) && since.elapsed() < Duration::from_secs(3)
        });
        if focused {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        let edge = if focused {
            MINT
        } else if mine {
            base.lerp_to_gamma(media.look.ink(), 0.20)
        } else {
            BORDER
        };
        p.rect(
            r,
            corners,
            base,
            Stroke::new(1.0_f32, edge),
            StrokeKind::Inside,
        );
        let clock_pos = pos2(
            r.right() - 15. - clock.size().x,
            r.top() + if grouped { 20. } else { 17. } - clock.size().y * 0.5,
        );
        p.galley(clock_pos, clock, tint);
        let info = if let Some(title) = title {
            let at = pos2(
                if mine {
                    row.right() - 19.
                } else {
                    row.left() + 19.
                },
                r.top() + 18.,
            );
            let image = self.meta.as_ref().and_then(|m| media.names.avatar(&m.key));
            if !media.portraits.draw(ui, at, 34., image) {
                avatar(p, at, name, *id);
            }
            let name_row = rect(r.left() + 15., r.top() + 7., size - 30. - clock_space, 22.);
            p.with_clip_rect(name_row.intersect(ui.clip_rect())).galley(
                name_row.left_top() + vec2(0., 2.),
                title,
                ink,
            );
            rect(r.left(), r.top(), size, 28.)
        } else {
            rect(clock_pos.x, clock_pos.y, clock_space, 20.)
        };
        if let Some(meta) = &self.meta {
            let mut header = ui.interact(
                info,
                ui.id().with(("message-info", meta.details.id)),
                if menu { Sense::click() } else { Sense::hover() },
            );
            if menu {
                header = header.on_hover_cursor(CursorIcon::PointingHand);
                header.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), "Možnosti zprávy")
                });
                if header.has_focus() {
                    p.rect_stroke(info, 6, Stroke::new(1_f32, IRIS), StrokeKind::Inside);
                }
                if header.clicked() {
                    media.menu = Some(message_actions::Menu::Choose(meta.details.id));
                }
            }
            header.on_hover_ui(|ui| {
                if let Some(day) = self.day {
                    ui.label(format!("{} · {}", day.format("%d. %m. %Y"), self.time));
                }
                if name != signed_name {
                    ui.label(format!("Při odeslání  ·  {signed_name}"));
                    ui.label(format!("Aktuální přezdívka  ·  {name}"));
                }
                ui.label("Podepsáno klíčem autora. Přezdívka není ověřená totožnost.");
                ui.monospace(
                    meta.key
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect::<String>(),
                );
            });
        }
        if let Some(d) = details {
            if menu {
                message_actions::toolbar(ui, r, self, d.id, mine, editable, media);
            }
            let quick = crate::emoji::QUICK
                .chars()
                .enumerate()
                .filter(|(i, _)| d.counts[*i] > 0)
                .map(|(i, g)| (g.to_string(), d.counts[i], d.selected & (1 << i) != 0));
            for (slot, (glyph, n, active)) in quick.chain(d.extra.iter().cloned()).enumerate() {
                let chip = rect(
                    r.left() + 13. + (slot % per_row) as f32 * 60.,
                    r.bottom() - 10. - reactions_height + (slot / per_row) as f32 * 32.,
                    55.,
                    27.,
                );
                let mut hovered = false;
                if me.is_some() {
                    let hit = ui
                        .interact(chip, response.id.with(("reaction", &glyph)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(if glyph == crate::net::archive::PIN {
                            if active {
                                "Odebrat moje připnutí"
                            } else {
                                "Také připnout v místnosti"
                            }
                        } else if active {
                            "Odebrat moji reakci"
                        } else {
                            "Přidat tuto reakci"
                        });
                    hovered = hit.hovered();
                    if hit.clicked() {
                        media.reaction = Some((d.id, glyph.clone()));
                    }
                }
                p.rect(
                    chip,
                    12,
                    if active {
                        Color32::from_rgb(25, 84, 79)
                    } else {
                        BG
                    },
                    Stroke::new(1.0_f32, if active || hovered { MINT } else { BORDER }),
                    StrokeKind::Inside,
                );
                if glyph == crate::net::archive::PIN {
                    icon(p, chip.center() - vec2(10., 0.), Icon::Pin, MINT);
                } else {
                    crate::emoji::paint(p, chip.center() - vec2(10., 0.), &glyph, 17.);
                }
                center(
                    p,
                    chip.center() + vec2(11., 0.),
                    &n.to_string(),
                    14.,
                    if active { MINT } else { TEXT },
                );
            }
        }
        let mut at = r.min + vec2(15., top);
        if let Some(target) = reply {
            let q = Rect::from_min_size(at, vec2((size - 30.).min(content_width), 27.));
            p.rect_filled(q, 5, BG.gamma_multiply(0.65));
            p.rect_filled(rect(q.left(), q.top(), 3., q.height()), 2, MINT);
            let excerpt = message_actions::quote(lines, target, &media.names);
            crate::emoji::inline(
                &p.with_clip_rect(q.shrink(4.).intersect(ui.clip_rect())),
                q.left() + 9.,
                q.center().y,
                &format!("↩  {excerpt}"),
                13.,
                SUB,
            );
            if message_actions::find(lines, target).is_some()
                && ui
                    .interact(q, response.id.with("quote"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(excerpt)
                    .clicked()
            {
                media.jump = Some(target);
            }
            at.y += quote_height;
        }
        if let Some(d) = missing {
            let button = Rect::from_min_size(at, vec2(image_width, image_height));
            let hit = ui
                .interact(button, response.id.with("download"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("K obnovení potřebuješ člena s kopií přílohy.");
            p.rect_filled(button, 7, BG);
            center(
                p,
                button.center(),
                if image_width < 160. {
                    "Stáhnout"
                } else {
                    "Znovu stáhnout přílohu"
                },
                14.,
                if hit.hovered() { TEXT } else { MINT },
            );
            if hit.clicked() {
                media.download = Some(d.id);
            }
            at.y += image_height + 8.;
        }
        if let Some(bytes) = photo {
            media.thumbnail(
                ui,
                response.id.with("photo"),
                Rect::from_min_size(at, vec2(image_width, image_height)),
                bytes,
            );
            at.y += image_height + 8.;
        }
        if !self.body.is_empty() || deleted {
            if !deleted {
                media.roster.highlight(ui.painter(), at, &body);
            }
            ui.place(
                Rect::from_min_size(at, body.size()),
                Label::new(body.clone()).selectable(true),
            );
            crate::emoji::overlay(ui.painter(), at, &body, 16.);
        }
    }
}
impl BitWave {
    pub(super) fn bubble_list(&mut self, ui: &mut Ui, w: f32) {
        self.media.look = self.preferences.look.resolve(self.local);
        self.media.roster = mentions::Roster::new(&self.room, self.me);
        let jump = std::mem::take(&mut self.alerts.jump);
        if jump && let Some((tag, _)) = self.read_room {
            self.media.unread = self.find.saved().reads.first(tag);
        }
        let scroll = history::show(
            ui,
            w,
            self.me,
            &mut self.media,
            &self.chat,
            jump,
            ui.available_height(),
        );
        if let Some(id) = self.media.download.take()
            && self
                .session
                .as_ref()
                .is_none_or(|s| s.tx.try_send(Input::Attachment(id)).is_err())
        {
            self.error = "Stažení přílohy nelze spustit.".into();
        }
        if let Some(dir) = scroll.request
            && self
                .session
                .as_ref()
                .is_none_or(|s| s.tx.try_send(Input::Browse(dir)).is_err())
        {
            self.media
                .apply(&mut self.chat, Err("Historii teď nelze načíst.".into()));
        }
        let at_end = scroll.end;
        self.media.at_end = at_end;
        let reading = self.alerts.focused
            && !self.media.preview_open()
            && !self.view.fullscreen
            && !self.confirm
            && self.preferences.tab.is_none()
            && !self.media.search.open
            && self.media.menu.is_none()
            && !self.alerts.hidden
            && self.find.rooms.next.is_none();
        if reading
            && let Some((tag, _)) = self.read_room
            && let Some(last) = scroll.read_until
        {
            let reads = &mut self.find.saved().reads;
            reads.read_until(tag, last);
            self.alerts.set_unread(reads.count(tag));
        }
        if reading && at_end && (self.read_room.is_none() || self.alerts.unread == 0) {
            self.alerts.clear();
            if self.media.unread.is_some() {
                let read = self.media.read_at.get_or_insert_with(Instant::now);
                let remaining = Duration::from_secs(4).saturating_sub(read.elapsed());
                if remaining.is_zero() {
                    self.media.unread = None;
                    self.media.read_at = None;
                    ui.ctx().request_repaint();
                } else {
                    ui.ctx().request_repaint_after(remaining);
                }
            }
        } else if self.media.read_at.take().is_some() {
            self.media.unread = None;
        }
        if self.alerts.unread > 0
            && !at_end
            && !scroll.unread_visible
            && (!self.media.history.newer || scroll.inner.width() > 495.)
        {
            let r = scroll.inner;
            let bottom = rect(r.center().x - 84., r.bottom() - 38., 168., 32.);
            if button(
                ui,
                bottom,
                &format!("Nové zprávy ({})", self.alerts.unread),
                None,
                MINT,
                INK,
            ) {
                self.alerts.jump = true;
            }
        }
    }
}

#[test]
fn bubbles_have_opposite_edges() {
    let row = rect(50., 0., 500., 80.);
    let mine = bubble_bounds(row, 190., true);
    let theirs = bubble_bounds(row, 190., false);
    assert!(theirs.right() < mine.left());
    assert_eq!(theirs.left() - row.left(), row.right() - mine.right());
}
