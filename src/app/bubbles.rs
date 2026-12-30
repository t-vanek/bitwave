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

pub(super) fn message_bounds(row: Rect, width: f32, mine: bool, gutter: f32) -> Rect {
    let x = if mine {
        row.right() - gutter - width
    } else {
        row.left() + gutter
    };
    rect(x, row.top(), width, row.height())
}

impl Line {
    pub(super) fn content_top(grouped: bool) -> f32 {
        match (swatch().fluent, grouped) {
            (true, false) => 25.,
            (true, true) => 4.,
            (false, true) => 10.,
            (false, false) => 30.,
        }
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
            let body = p.layout_no_wrap(self.body.clone(), FontId::proportional(13.), swatch().sub);
            let half = body.size().x / 2.;
            let c = r.center();
            if half < r.width() / 2. - 36. {
                for sign in [1., -1.] {
                    let a = c.x + sign * (half + 12.);
                    let b = c.x + sign * (half + 32.);
                    p.hline(
                        a.min(b)..=a.max(b),
                        c.y,
                        Stroke::new(1.0_f32, swatch().border),
                    );
                }
            }
            p.with_clip_rect(r.intersect(ui.clip_rect())).galley(
                c - body.size() / 2.,
                body,
                swatch().sub,
            );
            return;
        };
        let fluent = swatch().fluent;
        let mine = self.meta.as_ref().map_or(me == Some(*id), |m| m.mine);
        let photo = self.meta.as_ref().and_then(|m| m.image.as_ref());
        let historical = self.meta.as_ref().is_some_and(|m| m.historical);
        let details = self.meta.as_ref().map(|m| &m.details);
        let missing = details.filter(|d| d.missing_image);
        let deleted = details.is_some_and(|d| d.deleted);
        let legacy = self.legacy_media();
        let message = legacy
            .as_ref()
            .map_or(self.body.as_str(), |(_, caption)| *caption);
        let file = details
            .filter(|d| !d.deleted)
            .and_then(|d| d.file.as_ref().map(|f| (d.id, f)));
        let menu = me.is_some() && details.is_some() && !deleted;
        let editable = mine && details.is_some_and(|d| d.editable);
        let align_right = fluent && mine;
        // In the narrow viewer chat the avatar belongs to the byline. Keep
        // the whole column below it available to text, files and replies.
        let compact = fluent && w < 400.;
        let gutter = if compact { 10. } else if fluent { 64. } else { 46. };
        let margin = if menu {
            message_actions::margin(w, editable)
        } else {
            0.
        };
        let width = if fluent {
            (w - gutter - 9. - margin).max(86.)
        } else {
            (w * 0.72).min(540.).min(w - gutter - margin).max(86.)
        };
        let inset = if fluent { 0. } else { 15. };
        // On narrow layouts keep the timestamp above the file name and save action.
        let grouped = grouped
            && (width >= 280. || details.is_none_or(|d| d.reply.is_none() && d.revision == 0))
            && legacy.is_none()
            && (file.is_none() || width >= 340.);
        let reply = details.and_then(|d| d.reply).filter(|_| !deleted);
        let edited = details.is_some_and(|d| d.revision > 0) && !deleted;
        let quote_height = if reply.is_some() { 34. } else { 0. };
        let reactions = details.map_or(0, |d| {
            d.counts.iter().filter(|n| **n > 0).count() + d.extra.len()
        });
        let pitch = if fluent { 78. } else { 60. };
        let row_height = if fluent { 36. } else { 32. };
        let per_row = (((width - 24.) / pitch) as usize).max(1);
        let reactions_height = reactions.div_ceil(per_row) as f32 * row_height;
        let name = self.display_name(&media.names);
        let suffix = if mine && edited { "  ·  upraveno" } else { "" };
        let ink = if fluent {
            if mine { swatch().accent } else { swatch().text }
        } else if mine {
            media.look.ink()
        } else {
            color(*id)
        };
        let title = (!grouped).then(|| {
            ui.painter().layout_no_wrap(
                format!("{name}{suffix}"),
                if fluent {
                    FontId::new(
                        15.,
                        ui.style().text_styles[&TextStyle::Heading].family.clone(),
                    )
                } else {
                    FontId::proportional(14.)
                },
                ink,
            )
        });
        let time = if edited && !mine {
            format!("{} · upraveno", self.time)
        } else {
            self.time.clone()
        };
        let footer = fluent && (mine || grouped) && details.is_some();
        let footer_width = if footer {
            media.delivery.width(
                crate::net::receipts::Revision::from_details(self.stamp, details.unwrap()),
                mine && !deleted,
            )
        } else {
            0.
        };
        let tint = if mine && !fluent {
            ink.lerp_to_gamma(swatch().text, 0.45)
        } else {
            swatch().sub
        };
        let clock = ui.painter().layout_no_wrap(
            time,
            FontId::proportional(if fluent { 13. } else { 12. }),
            tint,
        );
        let clock_space = if footer { 0. } else { clock.size().x + 14. };
        let content_width = (width - 2. * inset - if grouped { clock_space } else { 0. }).max(56.);
        let link =
            if menu && file.is_none() && photo.is_none() && missing.is_none() && legacy.is_none() {
                reading::parse_link(message)
            } else {
                None
            };
        let top = Self::content_top(grouped);
        let body = media
            .layouts
            .get(
                ui,
                ui.id()
                    .with(("message-body", details.map(|d| d.id), self.stamp)),
                if deleted {
                    "Zpráva byla smazána"
                } else if link.is_some() {
                    "Přejít na zprávu"
                } else {
                    message
                },
                if deleted { swatch().sub } else { swatch().text },
                if fluent {
                    // The side margin is already reserved, keep an upper bound on line length.
                    content_width
                        .min((w * 0.72).max((w - 102.).min(520.)))
                        .min(41. * swatch().message_size)
                } else {
                    content_width
                },
                media.format,
                !deleted && details.is_some_and(|d| d.markdown),
            )
            .chat(ui);
        let attachment_width = if file.is_some() || legacy.is_some() {
            content_width.min(340.)
        } else if missing.is_some() {
            content_width.min(230.)
        } else if photo.is_some() {
            content_width.min(if fluent { w * 0.75 } else { 340. })
        } else {
            0.
        };
        let show_stop = menu
            && self
                .meta
                .as_ref()
                .and_then(message_actions::stoppable_file)
                .is_some();
        let action_height = if show_stop { 36. } else { 0. };
        let attachment_height = if legacy.is_some() {
            36.
        } else if file.is_some() {
            if attachment_width < 188. { 78. } else { 60. }
        } else if missing.is_some() {
            32.
        } else if fluent && photo.is_some() {
            // Cap the preview height even when the picture is portrait.
            // The same photo must leave space for replies in a short window.
            let ceiling = (ui.clip_rect().height() * 0.30).clamp(128., 260.);
            (attachment_width * 0.35).clamp(128., ceiling)
        } else {
            attachment_width * 0.59
        };
        let limit = vec2(attachment_width, attachment_height);
        let attachment_size = match photo {
            Some(bytes) if file.is_none() && legacy.is_none() && missing.is_none() => {
                media.images.preview_size(bytes, limit)
            }
            _ => limit,
        };
        let attachment_width = attachment_size.x;
        let attachment_height = attachment_size.y + action_height;
        // The clock already includes a leading inset. Preserve inline time on short replies.
        let clock_gap = if w < 360. { 2. } else { 12. };
        let inline = link.is_none()
            && footer
            && attachment_height == 0.
            && reply.is_none()
            && !message.contains('\n')
            && body.size().y <= swatch().message_size * 1.72
            && body.size().x + footer_width + clock_gap <= width;
        let extra = if footer && !inline { 23. } else { 0. };
        let expanded = if footer && mine && !deleted {
            details.map_or(0., |d| {
                media
                    .delivery
                    .height(crate::net::receipts::Revision::from_details(self.stamp, d))
            })
        } else {
            0.
        };
        let beside = if inline { footer_width + clock_gap } else { 0. };
        let content = body.size().x.max(attachment_width).max(if reply.is_some() {
            content_width.min(310.)
        } else {
            0.
        });
        let content = if link.is_some() {
            content_width.min(174.)
        } else {
            (content + beside).max(footer_width)
        };
        let avatar_space = if compact && !grouped { 26. } else { 0. };
        let first = title.as_ref().map_or(content, |g| g.size().x + avatar_space);
        let size = if fluent {
            width
        } else {
            (content.max(first + clock_space) + 30.)
                .max(24. + reactions.min(per_row) as f32 * 60.)
                .min(width)
        };
        let pad = if fluent {
            if reactions > 0 {
                9.
            } else if swatch().chat_style == ChatStyle::Fluent {
                7.
            } else {
                2.
            }
        } else {
            12.
        };
        let body_height = if link.is_some() {
            32.
        } else if message.is_empty() && !deleted {
            attachment_height.max(18.)
        } else {
            body.size().y + attachment_height + if attachment_height > 0. { 8. } else { 0. }
        };
        let (row, response) = ui.allocate_exact_size(
            vec2(
                w,
                (top + quote_height + reactions_height + body_height + pad + extra).max(26.)
                    + expanded,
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
        let row = row.with_max_y(row.bottom() - expanded);
        let mut r = message_bounds(row, size, mine, gutter);
        if media.moving
            && !media.pause_chat
            && let Some(start) = self.entered
            && start.elapsed() < Duration::from_millis(180)
            && motion::visible(ui, r)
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
        let content_left = |width: f32| {
            if align_right {
                r.right() - width
            } else {
                r.left() + inset
            }
        };
        let p = ui.painter();
        let base = media.look.bubble(mine);
        let focused = media.highlight.is_some_and(|(id, since)| {
            details.is_some_and(|d| d.id == id) && since.elapsed() < Duration::from_secs(3)
        });
        if focused {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        let edge = if focused {
            swatch().accent
        } else if mine {
            base.lerp_to_gamma(media.look.ink(), 0.20)
        } else {
            swatch().border
        };
        let tile = if fluent {
            let extent = content
                .max(first + clock_space)
                .max(reactions.min(per_row) as f32 * pitch)
                .min(size);
            rect(
                content_left(extent) - 9.,
                r.top() - 2.,
                extent + 18.,
                r.height() + 1.,
            )
            .intersect(row.expand2(vec2(0., 2.)))
        } else {
            r
        };
        let actions = details.filter(|_| menu).map(|d| reading::Actions {
            target: (self.stamp, d.id),
            editable,
            pinned: d.pin() == Some(true),
            stop: show_stop,
        });
        let tools = actions.and_then(|a| media.hover.track(ui, row, tile, mine, a, media.moving));
        let strength = tools.as_ref().map_or(0., |t| t.amount);
        let s = swatch();
        let radius = if fluent {
            CornerRadius::same(8)
        } else {
            corners
        };
        if !fluent {
            p.rect(
                tile,
                radius,
                base,
                Stroke::new(1.0_f32, edge),
                StrokeKind::Inside,
            );
        } else if s.chat_style == ChatStyle::Fluent {
            let tint = if mine {
                s.bg.lerp_to_gamma(s.accent, 0.092)
            } else {
                s.bg.lerp_to_gamma(s.text, 0.046)
            };
            p.rect_filled(tile, radius, tint);
        }
        // Both pointer feedback and search / reply navigation use the painted shape.
        if focused || strength > 0. {
            let (fill, stroke) = if focused {
                (s.accent.gamma_multiply(0.13), Stroke::new(2_f32, s.accent))
            } else {
                (
                    Color32::from_white_alpha((11. * strength) as u8),
                    Stroke::new(1_f32, s.accent.gamma_multiply(0.50 * strength)),
                )
            };
            p.rect(tile, radius, fill, stroke, StrokeKind::Inside);
        }
        // Own messages keep a stable byline. Their time belongs to each individual row.
        let name_row = if fluent {
            let name_width = (first.min(size - clock_space) - avatar_space).max(8.);
            let x = content_left(name_width) + if mine { -avatar_space } else { avatar_space };
            rect(x, r.top(), name_width, 22.)
        } else {
            rect(r.left() + 15., r.top() + 7., size - 30. - clock_space, 22.)
        };
        let clock_x = if align_right && (grouped || !footer) {
            name_row.left() - 11. - clock.size().x
        } else if fluent {
            name_row.right() + 11.
        } else {
            r.right() - 15. - clock.size().x
        };
        let clock_y = if fluent {
            12.
        } else if grouped {
            20.
        } else {
            17.
        };
        let clock_pos = pos2(clock_x, r.top() + clock_y - clock.size().y * 0.5);
        // The message options target shares its space with the name and timestamp.
        let header_bg =
            (menu && !(footer && grouped)).then(|| (p.add(Shape::Noop), p.add(Shape::Noop)));
        if !footer && (!grouped || !fluent || ui.rect_contains_pointer(tile)) {
            p.galley(clock_pos, clock, tint);
        }
        if !mine
            && !deleted
            && let Some(meta) = &self.meta
        {
            media.delivery.observe(
                ui,
                crate::net::receipts::Revision::from_details(self.stamp, &meta.details),
                meta.key,
                row,
                body.is_folded(),
            );
        }
        let info = if let Some(title) = title {
            let (offset, y, diameter) = if compact {
                (gutter + 10., 11., 20.)
            } else if fluent {
                (
                    26.,
                    22.,
                    if swatch().chat_style == ChatStyle::Compact {
                        swatch().avatar_size.min(32.)
                    } else {
                        swatch().avatar_size
                    },
                )
            } else {
                (19., 18., 34.)
            };
            let x = if mine {
                row.right() - offset
            } else {
                row.left() + offset
            };
            let at = pos2(x, r.top() + y);
            let image = self.meta.as_ref().and_then(|m| media.names.avatar(&m.key));
            if !media.portraits.draw(ui, at, diameter, image) {
                avatar_sized(p, at, name, *id, diameter);
            }
            p.with_clip_rect(name_row.intersect(ui.clip_rect())).galley(
                name_row.left_top() + vec2(0., if fluent { 0. } else { 2. }),
                title,
                ink,
            );
            rect(
                tile.left(),
                r.top(),
                tile.width(),
                if fluent { 24. } else { 28. },
            )
        } else {
            rect(clock_pos.x, clock_pos.y, clock_space, 20.)
        };
        if !(footer && grouped)
            && let Some(meta) = &self.meta
        {
            let mut header = ui.interact(
                info,
                ui.id().with(("message-info", meta.details.id)),
                if menu { Sense::click() } else { Sense::hover() },
            );
            if let Some((background, light)) = header_bg {
                header = header.on_hover_cursor(CursorIcon::PointingHand);
                header.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), "Možnosti zprávy")
                });
                let (fill, border) =
                    controls::interaction(&header, Color32::TRANSPARENT, Color32::TRANSPARENT);
                p.set(
                    background,
                    epaint::RectShape::new(
                        info,
                        6,
                        fill,
                        Stroke::new(1_f32, border),
                        StrokeKind::Inside,
                    ),
                );
                p.set(light, controls::reveal_shape(&header, info));
                if header.clicked()
                    || (header.has_focus()
                        && ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F10)))
                {
                    media.menu = Some(message_actions::Menu::Choose(meta.details.id));
                }
            }
            header.on_hover_ui(|ui| {
                if let Some(day) = self.day {
                    ui.label(format!("{} · {}", day.format("%d. %m. %Y"), self.time));
                }
                if historical {
                    ui.label("Zpráva z historie místnosti");
                }
                if name != signed_name {
                    ui.label(format!("Při odeslání  ·  {signed_name}"));
                    ui.label(format!("Aktuální přezdívka  ·  {name}"));
                }
                ui.label(if meta.details.classical {
                    "Archivní podpis Ed25519"
                } else {
                    "Ověřený podpis · Ed25519 + ML-DSA-65"
                });
                ui.monospace(crate::net::identity::fingerprint(&meta.key));
            });
        }
        if let Some(d) = details {
            let quick = crate::emoji::QUICK
                .chars()
                .enumerate()
                .filter(|(i, _)| d.counts[*i] > 0)
                .map(|(i, g)| (g.to_string(), d.counts[i], d.selected & (1 << i) != 0));
            for (slot, (glyph, n, active)) in quick.chain(d.extra.iter().cloned()).enumerate() {
                let col = slot % per_row;
                let row_items = (reactions - (slot - col)).min(per_row);
                let start = if align_right {
                    r.right() - (row_items as f32 * pitch - 5.)
                } else {
                    r.left() + if fluent { 0. } else { 13. }
                };
                let chip = rect(
                    start + col as f32 * pitch,
                    r.bottom() - if fluent { 5. } else { 10. } - reactions_height
                        + (slot / per_row) as f32 * row_height,
                    pitch - 5.,
                    row_height - 5.,
                );
                let base = match (active, fluent) {
                    (true, true) => s.selected,
                    (true, false) => Color32::from_rgb(25, 84, 79),
                    (false, true) => s.field,
                    (false, false) => s.bg,
                };
                let edge = if active { s.accent } else { s.border };
                let hit = if me.is_some() {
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
                    hit.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            ui.is_enabled(),
                            format!(
                                "Reakce {glyph} · {n}{}",
                                if active { " · tvoje reakce" } else { "" }
                            ),
                        )
                    });
                    if hit.clicked() {
                        media.reaction = Some((d.id, glyph.clone()));
                    }
                    Some(hit)
                } else {
                    None
                };
                let (fill, border) = hit
                    .as_ref()
                    .map_or((base, edge), |hit| controls::interaction(hit, base, edge));
                let mut chip = chip;
                if media.moving
                    && !media.pause_chat
                    && let Some((id, since)) = media.reaction_pulse
                    && id == d.id
                    && since.elapsed() < Duration::from_millis(140)
                    && motion::visible(ui, chip)
                {
                    let t = motion::progress(since, 140.);
                    chip = chip.expand(1.6 * (t * std::f32::consts::PI).sin());
                    ui.ctx().request_repaint();
                }
                p.rect(
                    chip,
                    if fluent { 4 } else { 12 },
                    fill,
                    Stroke::new(1.0_f32, border),
                    StrokeKind::Inside,
                );
                if let Some(hit) = &hit {
                    controls::reveal(p, hit, chip);
                }
                let mut middle = chip.center();
                if fluent && active {
                    let check = chip.right_center() - vec2(12., 0.);
                    p.add(Shape::line(
                        vec![
                            check + vec2(-4., 0.),
                            check + vec2(-1., 3.),
                            check + vec2(4., -3.),
                        ],
                        Stroke::new(1.7_f32, swatch().accent),
                    ));
                    middle.x -= 9.;
                }
                if glyph == crate::net::archive::PIN {
                    icon(p, middle - vec2(10., 0.), Icon::Pin, swatch().accent);
                } else {
                    crate::emoji::paint(
                        p,
                        middle - vec2(10., 0.),
                        &glyph,
                        if fluent { 19. } else { 17. },
                    );
                }
                center(
                    p,
                    middle + vec2(11., 0.),
                    &n.to_string(),
                    14.,
                    if active {
                        swatch().accent
                    } else {
                        swatch().text
                    },
                );
            }
        }
        let mut at = pos2(content_left(attachment_width), r.top() + top);
        if let Some(target) = reply {
            let quote_width = if fluent {
                content_width.min(310.)
            } else {
                (size - inset * 2.).min(content_width)
            };
            let q = rect(content_left(quote_width), at.y, quote_width, 27.);
            p.rect_filled(
                q,
                5,
                if fluent {
                    swatch().card
                } else {
                    swatch().bg.gamma_multiply(0.65)
                },
            );
            p.rect_filled(rect(q.left(), q.top(), 3., q.height()), 2, swatch().accent);
            let excerpt = message_actions::quote(lines, target, &media.names);
            let clip = q.shrink2(vec2(9., 2.)).intersect(ui.clip_rect());
            let preview =
                crate::emoji::ellipsize(p, &format!("↩  {excerpt}"), 13., q.width() - 18.);
            crate::emoji::inline(
                &p.with_clip_rect(clip),
                q.left() + 9.,
                q.center().y,
                &preview,
                13.,
                swatch().sub,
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
        let caption =
            (fluent && attachment_height > 0. && !message.is_empty() && !deleted).then_some(at);
        if caption.is_some() {
            at.y += body.size().y + 8.;
        }
        if attachment_size.x > 0.
            && let Some(a) = actions
        {
            media.attachment_menu(
                ui,
                Rect::from_min_size(at, attachment_size),
                response.id,
                self,
                a,
            );
        }
        if let Some((ref old, _)) = legacy {
            fit_text(
                ui.painter(),
                Rect::from_min_size(at, attachment_size),
                old.label(),
                13.,
                swatch().sub,
            );
            at.y += attachment_height + 8.;
        } else if let Some((id, file)) = file {
            media.file_card(
                ui,
                Rect::from_min_size(at, attachment_size),
                id,
                file,
                me.is_some(),
            );
            if show_stop {
                let stop = Rect::from_min_size(
                    at + vec2(0., attachment_size.y + 6.),
                    vec2(attachment_width, action_height - 6.),
                );
                let hit = ui
                    .interact(stop, response.id.with(("stop-sharing", id)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Ukončit sdílení souboru v celé místnosti");
                hit.widget_info(|| {
                    WidgetInfo::labeled(
                        WidgetType::Button,
                        ui.is_enabled(),
                        "Ukončit sdílení souboru",
                    )
                });
                let (fill, border) = controls::interaction_tinted(&hit, s.field, s.border, ROSE);
                panel(p, stop, 8, fill, border);
                controls::reveal(p, &hit, stop);
                let label = if stop.width() < 132. {
                    "Zastavit"
                } else {
                    "Ukončit sdílení"
                };
                center(p, stop.center(), label, 14., ROSE);
                if hit.clicked() {
                    media.menu = Some(message_actions::Menu::StopSharing(id));
                }
            }
            at.y += attachment_height + 8.;
        } else if let Some(d) = missing {
            let button = Rect::from_min_size(at, attachment_size);
            let hit = ui
                .interact(button, response.id.with("download"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("K obnovení potřebuješ člena s kopií přílohy.");
            let label = if attachment_width < 160. {
                "Stáhnout"
            } else {
                "Znovu stáhnout přílohu"
            };
            hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
            let (fill, border) = controls::interaction(&hit, s.bg, Color32::TRANSPARENT);
            p.rect(
                button,
                7,
                fill,
                Stroke::new(1_f32, border),
                StrokeKind::Inside,
            );
            controls::reveal(p, &hit, button);
            let ink = if hit.hovered() || hit.has_focus() {
                s.text
            } else {
                s.accent
            };
            center(p, button.center(), label, 14., ink);
            if hit.clicked() {
                media.download = Some(d.id);
            }
            at.y += attachment_height + 8.;
        } else if let Some(bytes) = photo {
            media.thumbnail(
                ui,
                details.map_or_else(
                    || response.id.with("photo"),
                    |d| Id::new(("room-photo", d.id)),
                ),
                Rect::from_min_size(at, attachment_size),
                bytes,
                align_right,
            );
            at.y += attachment_height + 8.;
        }
        if !message.is_empty() || deleted {
            let at = pos2(
                content_left(body.size().x + beside),
                caption.unwrap_or(at).y,
            );
            if let Some(target) = link {
                let p = ui.painter();
                let link_area = rect(content_left(content), at.y, content, 32.);
                let hit = ui
                    .interact(link_area, response.id.with("message-ref"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Přejít na zprávu v této místnosti");
                hit.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), "Přejít na zprávu")
                });
                let (fill, edge) = controls::interaction(&hit, s.field, Color32::TRANSPARENT);
                panel(p, link_area, 6, fill, edge);
                controls::reveal(p, &hit, link_area);
                icon(
                    p,
                    link_area.left_center() + vec2(17., 0.),
                    Icon::Link,
                    s.accent,
                );
                fit_text(
                    p,
                    link_area.with_min_x(link_area.left() + 34.),
                    if content < 146. {
                        "Přejít"
                    } else {
                        "Přejít na zprávu"
                    },
                    14.,
                    s.accent,
                );
                if hit.clicked() {
                    media.seek = Some(target);
                    ui.ctx().request_repaint();
                }
            } else if let Some(glyph) = body.render(
                ui,
                at,
                message,
                (!deleted).then_some(&media.roster),
                actions,
            ) && let Some(d) = details
                && menu
            {
                match glyph {
                    reading::Command::Action(glyph) => {
                        message_actions::perform(glyph, self, d.id, editable, media)
                    }
                    reading::Command::React(glyph) => media.reaction = Some((d.id, glyph)),
                }
            }
        }
        if footer && let Some(meta) = &self.meta {
            let end = if mine {
                r.right() + 3.
            } else {
                content_left(content) + content
            };
            let y = if inline {
                r.top() + top + body_height * 0.5
            } else {
                r.top() + top + quote_height + body_height + 12.
            };
            let rev = crate::net::receipts::Revision::from_details(self.stamp, &meta.details);
            let mut profiles = delivery::Profiles {
                names: &media.names,
                cache: &mut media.portraits,
            };
            media.delivery.rows(
                ui,
                rect(r.left(), r.bottom(), r.width(), expanded),
                rev,
                &mut profiles,
            );
            media.delivery.footer(
                ui,
                rect(end - footer_width, y - 11., footer_width, 22.),
                rev,
                mine && !deleted,
                &self.time,
                &mut profiles,
            );
        }
        if fluent && !grouped && body.size().x > first + clock_space + 58. {
            let at = pos2(
                if mine {
                    name_row.left() - 40.
                } else {
                    name_row.right() + clock_space + 18.
                },
                r.top() + 10.,
            );
            body.collapse_top(ui, at);
        }
        if let (Some(tools), Some(actions)) = (tools, actions) {
            tools.paint(ui, tile, self, actions, media);
        }
    }
}
impl BitWave {
    pub(super) fn bubble_list(&mut self, ui: &mut Ui, w: f32) {
        self.media.pause_chat = !self.chat_exposed();
        self.media.look = self.chat_look();
        self.media.format = self.preferences.chat.format;
        self.media.hide_art = self.local.ignore_style;
        self.media.roster = mentions::Roster::new(&self.room, self.me);
        let jump = std::mem::take(&mut self.alerts.jump);
        if jump && let Some((tag, _)) = self.read_room {
            self.media.unread = self.find.saved().reads.first(tag);
        }
        self.media.delivery.begin(
            ui,
            self.receipt_policy(self.find.public),
            self.chat_visible(),
        );
        let scroll = history::show(
            ui,
            w,
            self.me,
            &mut self.media,
            &self.chat,
            jump,
            ui.available_height(),
        );
        if !self.media.delivery.retry(self.session.as_ref()) {
            self.error = "Zprávu se nepodařilo předat k odeslání.".into();
        }
        self.save_file();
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
        let reading = ui.is_enabled() && self.chat_visible();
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
                swatch().accent,
                swatch().ink,
            ) {
                self.alerts.jump = true;
            }
        }
    }
}

#[test]
fn own_messages_anchor_right_and_received_messages_anchor_left() {
    let row = rect(50., 0., 540., 80.);
    for gutter in [0., 46., 64.] {
        let mine = message_bounds(row, 190., true, gutter);
        let theirs = message_bounds(row, 190., false, gutter);
        assert!(theirs.right() < mine.left());
        assert_eq!(theirs.left() - row.left(), gutter);
        assert_eq!(row.right() - mine.right(), gutter);
    }
}
