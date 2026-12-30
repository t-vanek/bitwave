//! Window shared between the online chat and the read-only local viewer.
use super::*;
use crate::net::archive::{Cursor, Direction as Dir, Hash, PAGE, PAGE_BYTES, Page};

pub(super) fn cursor(l: &Line) -> Option<Cursor> {
    l.meta.as_ref().map(|m| (l.stamp, m.details.id))
}
fn size(l: &Line) -> usize {
    l.meta
        .as_ref()
        .and_then(|m| m.image.as_ref())
        .map_or(0, |b| b.len())
}

#[derive(Default)]
pub(super) struct Window {
    pub newer: bool,
    pub older: bool,
    pending: Option<Instant>,
    anchor: Option<(Hash, f32)>,
    visible: Option<(Hash, f32)>,
    previous: f32,
    position: chat_render::Position,
    error: String,
    latest: bool,
}
impl Window {
    pub fn trim(&mut self, lines: &mut VecDeque<Line>, back: bool) {
        let mut bytes = lines.iter().map(size).sum::<usize>();
        while lines.len() > 3 * PAGE || bytes > 3 * PAGE_BYTES {
            let item = if back {
                lines.pop_back()
            } else {
                lines.pop_front()
            }
            .unwrap();
            bytes -= size(&item);
            if item.meta.is_some() {
                if back {
                    self.newer = true;
                } else {
                    self.older = true;
                }
            }
        }
    }
    pub fn apply(&mut self, lines: &mut VecDeque<Line>, page: Result<Page, String>) {
        self.pending = None;
        let page = match page {
            Ok(p) => p,
            Err(e) => {
                self.error = e;
                return;
            }
        };
        self.error.clear();
        let backward = matches!(page.direction, Dir::Older(_));
        if matches!(page.direction, Dir::Latest | Dir::At(_)) {
            self.anchor = None;
            self.visible = None;
            self.newer = page.newer;
            self.older = page.older;
            self.latest = page.direction == Dir::Latest;
            // Preserve edits and deletions delivered while the target page was read.
            lines.retain(|line| {
                line.meta.as_ref().is_some_and(|m| {
                    page.posts.iter().any(|post| {
                        post.details.id == m.details.id
                            && (m.details.deleted || m.details.revision > post.details.revision)
                    })
                })
            });
        } else {
            self.anchor = self.visible;
            if backward {
                self.older = page.older;
            } else {
                self.newer = page.newer;
            }
        }
        // Keep live edits/tombstones that arrived while the worker was reading.
        for post in page.posts {
            let id = post.details.id;
            if lines
                .iter()
                .any(|l| cursor(l).is_some_and(|(_, h)| h == id))
            {
                continue;
            }
            let key = (post.stamp, id);
            let line = Line::from(post);
            let at = lines
                .iter()
                .position(|l| cursor(l).is_some_and(|c| c > key))
                .unwrap_or(lines.len());
            lines.insert(at, line);
        }
        self.trim(lines, backward);
    }
}
fn day_label(day: chrono::NaiveDate, today: chrono::NaiveDate) -> String {
    if day == today {
        "Dnes".into()
    } else if Some(day) == today.pred_opt() {
        "Včera".into()
    } else {
        day.format("%-d. %-m. %Y").to_string()
    }
}

fn divider(ui: &mut Ui, width: f32, unread: bool, label: impl FnOnce() -> String) {
    let (r, _) = ui.allocate_exact_size(vec2(width, 32.), Sense::hover());
    if !ui.is_rect_visible(r) {
        return;
    }
    let p = ui.painter();
    let color = if unread {
        swatch().accent
    } else {
        swatch().sub
    };
    let label = p.layout_no_wrap(
        label(),
        FontId::proportional(if swatch().fluent { 14. } else { 13. }),
        color,
    );
    let half = label.size().x * 0.5 + 14.;
    let c = r.center();
    if half < width * 0.5 {
        let stroke = Stroke::new(
            1_f32,
            if unread {
                swatch().accent.gamma_multiply(0.6)
            } else {
                swatch().border
            },
        );
        p.hline(r.left()..=c.x - half, c.y, stroke);
        p.hline(c.x + half..=r.right(), c.y, stroke);
    }
    p.galley(c - label.size() * 0.5, label, color);
}

pub(super) struct View {
    pub inner: Rect,
    pub unread_visible: bool,
    pub read_until: Option<Cursor>,
    pub end: bool,
    pub request: Option<Dir>,
}
pub(super) fn show(
    ui: &mut Ui,
    width: f32,
    me: Option<Peer>,
    media: &mut media::Panel,
    lines: &VecDeque<Line>,
    jump: bool,
    max: f32,
) -> View {
    let start = Instant::now();
    media.layouts.begin(ui);
    let mut window = std::mem::take(&mut media.history);
    if window
        .pending
        .is_some_and(|t| t.elapsed() > Duration::from_secs(30))
    {
        window.pending = None;
        window.error = "Přenos trvá příliš dlouho. Zkus to znovu.".into();
    }
    let idle = window.pending.is_none();
    let mut request = None;
    let first = lines.iter().find_map(cursor);
    let last = lines.iter().rev().find_map(cursor);
    let mut shift = None;
    let mut visible: Option<(Hash, f32)> = None;
    let mut next_pos = None;
    let anchor = window.anchor.take();
    let latest = std::mem::take(&mut window.latest);
    let mut jump = jump || latest;
    if jump
        && !latest
        && let Some(target) = media.unread
    {
        media.seek = Some(target);
        jump = false;
    }
    if idle && let Some(target) = media.seek.take() {
        if lines.iter().any(|l| cursor(l) == Some(target)) {
            media.jump = Some(target.1);
        } else {
            request = Some(Dir::At(target));
        }
    }
    let locating = media.jump.is_some() || request.is_some();
    let mut unread_visible = false;
    let mut read_until = None;
    let area = ui.available_rect_before_wrap();
    media.look.paint(
        ui.painter(),
        area.with_max_y(area.top() + max.min(area.height())),
    );
    if !media.hide_art
        && let Some(crate::net::custom::Value::Wall(art)) =
            media.board.get(crate::net::custom::Slot::Wall)
    {
        media.art.draw(
            ui,
            area.with_max_y(area.top() + max.min(area.height())),
            art,
            true,
            media.moving,
            68,
        );
    }
    let mut scroll = ScrollArea::vertical()
        .id_salt(if me.is_some() { "chat" } else { "saved-chat" })
        .max_height(max)
        .stick_to_bottom(
            !window.newer
                && anchor.is_none()
                && !locating
                && (media.unread.is_none() || media.read_at.is_some()),
        )
        .auto_shrink([false, false])
        .show(ui, |ui| {
            window.position.begin(ui);
            let w = (width - 14.).min(ui.available_width());
            ui.set_width(w);
            if !window.error.is_empty() {
                ui.colored_label(ROSE, &window.error);
            }
            if window.older && first.is_some() {
                ui.vertical_centered(|ui| {
                    if ui
                        .add_enabled(
                            idle,
                            controls::secondary(if idle {
                                "Starší zprávy"
                            } else {
                                "Načítám historii…"
                            }),
                        )
                        .clicked()
                    {
                        request = first.map(Dir::Older);
                    }
                });
            }
            ui.spacing_mut().item_spacing.y = 0.;
            let today = chrono::Local::now().date_naive();
            let mut last_day = None;
            let mut previous = None;
            for l in lines {
                if l.author.is_some()
                    && let Some(day) = l.day
                    && last_day != Some(day)
                {
                    divider(ui, w, false, || day_label(day, today));
                    last_day = Some(day);
                }
                if media.unread.is_some() && cursor(l) == media.unread {
                    unread_visible =
                        ui.is_rect_visible(rect(ui.cursor().left(), ui.cursor().top(), w, 32.));
                    divider(ui, w, true, || "Nepřečtené zprávy".into());
                    previous = None;
                }
                let grouped = previous.is_some_and(|prev| l.continues(prev));
                ui.add_space(
                    swatch().density
                        * match (
                            media.look.compact || swatch().chat_style == ChatStyle::Compact,
                            grouped,
                        ) {
                            (true, true) => 1.,
                            (true, false) => 5.,
                            (false, false) if swatch().fluent && previous.is_none() => 4.,
                            (false, false) if swatch().fluent => 16.,
                            (false, true) => 4.,
                            (false, false) => 12.,
                        },
                );
                let y = ui.cursor().min.y;
                l.draw(ui, w, me, media, lines, grouped);
                previous = Some(l);
                if let Some(key @ (_, id)) = cursor(l) {
                    let bottom = ui.cursor().min.y;
                    if bottom > ui.clip_rect().top() && bottom <= ui.clip_rect().bottom() + 1. {
                        read_until = Some(key);
                    }
                    // Prepending a page can turn the first row into a continuation.
                    // Anchor the message content, which stays even when its header disappears.
                    let pos = y + Line::content_top(grouped) - ui.clip_rect().top();
                    if reading::preserve(ui) {
                        window.anchor = Some((id, pos.max(0.)));
                    }
                    let stationary = window
                        .visible
                        .is_some_and(|(key, old)| key == id && (pos - old).abs() < 1.);
                    if (stationary
                        || visible.is_none()
                        || (visible.is_some_and(|(_, y)| y < 0.) && pos >= 0.))
                        && ui.cursor().min.y >= ui.clip_rect().top()
                        && y <= ui.clip_rect().bottom()
                    {
                        visible = Some((id, pos));
                        next_pos = Some(window.position.position(y + Line::content_top(grouped)));
                    }
                    if let Some((target, old)) = anchor
                        && target == id
                    {
                        shift = Some(pos - old);
                    } else if anchor.is_none()
                        && !jump
                        && !locating
                        && window.visible.is_some_and(|(previous, _)| previous == id)
                    {
                        shift = window.position.delta(y + Line::content_top(grouped));
                    }
                }
            }
            ui.add_space(6.);
            if window.newer {
                ui.vertical_centered(|ui| {
                    if ui
                        .add_enabled(idle, controls::secondary("Novější zprávy"))
                        .clicked()
                    {
                        request = last.map(Dir::Newer);
                    }
                });
            }
            if jump && !window.newer {
                ui.scroll_to_cursor(Some(Align::BOTTOM));
            }
        });
    let y = scroll.state.offset.y;
    let distance = scroll.content_size.y - y - scroll.inner_rect.height();
    let wheel = if scroll
        .inner_rect
        .contains(ui.input(|i| i.pointer.hover_pos().unwrap_or(Pos2::ZERO)))
    {
        ui.input(|i| i.raw_scroll_delta.y)
    } else {
        0.
    };
    let correction = chat_render::correction(ui, y, distance, shift, anchor.is_some());
    if let Some(next) = correction {
        scroll.state.offset.y = next;
        scroll.state.store(ui.ctx(), scroll.id);
        ui.ctx()
            .request_discard("Keep the visible message in place as pages change");
        ui.ctx().request_repaint();
    } else if idle && !jump && !locating && window.error.is_empty() {
        if window.older && y <= 96. && (wheel > 0. || y < window.previous - 0.1) {
            request = first.map(Dir::Older);
        } else if window.newer && distance <= 96. && (wheel < 0. || y > window.previous + 0.1) {
            request = last.map(Dir::Newer);
        }
    }
    if !window.newer && distance > 70. && !locating && idle && !jump {
        let r = scroll.inner_rect;
        let hit = ui
            .interact(
                rect(r.right() - 39., r.bottom() - 42., 34., 34.),
                scroll.id.with("down"),
                Sense::click(),
            )
            .on_hover_text("K nejnovějším zprávám")
            .on_hover_cursor(CursorIcon::PointingHand);
        let at = hit.rect.center();
        let (fill, edge) = controls::interaction(&hit, swatch().action, Color32::TRANSPARENT);
        ui.painter().circle_filled(at, 17., fill);
        controls::reveal_circle(ui.painter(), &hit, at, 17.);
        ui.painter()
            .circle_stroke(at, 16.5, Stroke::new(1_f32, edge));
        ui.painter().add(Shape::line(
            vec![at + vec2(-6., -2.), at + vec2(0., 4.), at + vec2(6., -2.)],
            Stroke::new(1.7_f32, swatch().accent),
        ));
        hit.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), "K nejnovějším zprávám")
        });
        if hit.clicked() {
            window.latest = true;
            ui.ctx().request_repaint();
        }
    }
    if window.newer
        && !locating
        && idle
        && (jump
            || button(
                ui,
                rect(
                    scroll.inner_rect.right() - 146.,
                    scroll.inner_rect.bottom() - 38.,
                    132.,
                    30.,
                ),
                "K nejnovějším",
                None,
                swatch().field,
                swatch().accent,
            ))
    {
        request = Some(Dir::Latest);
    }
    if request.is_some() {
        window.pending = Some(Instant::now());
        window.error.clear();
    }
    if window.pending.is_some() {
        ui.ctx().request_repaint_after(Duration::from_millis(60));
    }
    window.previous = scroll.state.offset.y;
    // A compact row may now fit above the anchor. Keep the same reference
    // through the discarded layout pass and re-evaluate it after scrolling.
    let end = distance + y - scroll.state.offset.y <= 4. && !window.newer;
    window.position.observe(
        ui,
        scroll.inner_rect,
        idle && correction.is_none() && !jump && !locating && anchor.is_none() && !media.pause_chat,
        window.visible,
        visible,
    );
    window.visible = if correction.is_some() {
        anchor.or(window.visible)
    } else {
        visible
    };
    window
        .position
        .finish(if correction.is_none() { next_pos } else { None }, end);
    // Scroll targets are applied after layout. Never acknowledge the old
    // viewport, a pending page or a discarded anchor pass.
    if locating
        || jump
        || correction.is_some()
        || anchor.is_some()
        || window.pending.is_some()
        || media.seek.is_some()
        || max < 40.
    {
        read_until = None;
        if locating || jump {
            ui.ctx().request_repaint();
        }
    }
    media.layouts.finish(ui, start);
    media.history = window;
    View {
        inner: scroll.inner_rect,
        unread_visible,
        read_until,
        end,
        request,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::archive::{Details, Post};
    use eframe::egui::Event as E;
    fn page(start: u64, direction: Dir) -> Page {
        Page {
            direction,
            older: start > 0,
            newer: direction != Dir::Latest,
            posts: (start..start + PAGE as u64)
                .map(|i| Post {
                    details: Details {
                        id: [i as u8; 32],
                        ..Default::default()
                    },
                    key: [3; 32],
                    name: "Eva".into(),
                    stamp: i,
                    body: format!("řádek {i}"),
                    image: None,
                    mine: false,
                    historical: true,
                })
                .collect(),
        }
    }
    #[test]
    fn local_day_labels_across_year_boundary() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let yesterday = today.pred_opt().unwrap();
        assert_eq!(day_label(today, today), "Dnes");
        assert_eq!(day_label(yesterday, today), "Včera");
        assert_eq!(
            day_label(yesterday.pred_opt().unwrap(), today),
            "30. 12. 2025"
        );
        assert_eq!(bubbles::local_time(u64::MAX).0, None);
    }

    #[test]
    fn grouping_requires_same_identity_day_and_short_gap() {
        let mut posts = page(1, Dir::Latest).posts.into_iter();
        let mut first = posts.next().unwrap();
        let mut second = posts.next().unwrap();
        let midnight = chrono::NaiveDate::from_ymd_opt(2026, 1, 1)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_local_timezone(chrono::Local)
            .unwrap()
            .timestamp_millis() as u64;
        first.stamp = midnight - 1;
        second.stamp = midnight;
        let mut prev = Line::from(first);
        let mut line = Line::from(second);
        assert!(!line.continues(&prev));
        prev.day = line.day;
        prev.stamp = midnight;
        line.stamp += 300_000;
        line.author = Some((99, "Jiná přezdívka".into()));
        assert!(line.continues(&prev));
        assert!(!prev.continues(&line));
        line.stamp += 1;
        assert!(!line.continues(&prev));
        line.stamp -= 1;
        line.author = prev.author.clone();
        line.meta.as_mut().unwrap().key[31] ^= 1;
        assert!(!line.continues(&prev));
        line.meta.as_mut().unwrap().key[31] ^= 1;
        line.meta.as_mut().unwrap().details.deleted = true;
        assert!(!line.continues(&prev));
        line.meta = None;
        assert!(!line.continues(&prev));
        prev.meta = None;
        assert!(line.continues(&prev));
        prev.author = None;
        assert!(!line.continues(&prev));
    }

    #[test]
    fn fluent_threads_keep_each_author_text_and_clock_on_the_same_side() {
        check_fluent_thread(276., false);
        check_fluent_thread(520., false);
        check_fluent_thread(520., true);
        check_fluent_thread(880., true);
    }

    fn check_fluent_thread(width: f32, paragraph: bool) {
        crate::design::activate(Appearance {
            scheme: Scheme::Fluent,
            ..Default::default()
        });
        let ctx = Context::default();
        let mut panel = media::Panel::default();
        let mut lines = VecDeque::new();
        for (i, mut post) in page(1, Dir::Latest).posts.into_iter().take(2).enumerate() {
            post.name = if i == 0 { "Tomáš" } else { "Klára" }.into();
            post.mine = i == 0;
            if post.mine && paragraph {
                post.body = "Takto se zobrazuje víceřádková zpráva napravo. Její jednotlivé řádky musí pořád začínat u stejného levého okraje.".into();
            }
            post.historical = false;
            post.details.editable = true;
            lines.push_back(Line::from(post));
        }
        let output = ctx.run(
            RawInput {
                screen_rect: Some(rect(0., 0., width, 380.)),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    for line in &lines {
                        line.draw(ui, width, Some(1), &mut panel, &lines, false);
                    }
                });
            },
        );
        crate::design::activate(Appearance {
            scheme: Scheme::Emerald,
            ..Default::default()
        });
        let labels = output
            .shapes
            .iter()
            .filter_map(|s| {
                if let Shape::Text(t) = &s.shape {
                    Some((t.galley.text(), Rect::from_min_size(t.pos, t.galley.size())))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        for (i, name) in ["Tomáš", "Klára"].into_iter().enumerate() {
            let (_, r) = labels
                .iter()
                .find(|(t, _)| *t == name)
                .expect("author header");
            let mine = i == 0;
            // In compact chat the avatar moves into the byline. The text
            // and footer still use the full column below it.
            let avatar = if width < 400. { 26. } else { 0. };
            let gutter = if width < 400. { 10. } else { 64. };
            let edge = |bounds: &Rect| {
                if !mine {
                    bounds.left()
                } else {
                    width - bounds.right()
                }
            };
            let (_, body) = labels
                .iter()
                .find(|(t, _)| *t == lines[i].body)
                .expect("message body");
            assert!((edge(r) - gutter - avatar).abs() < 1.);
            if !mine {
                assert!((r.left() - avatar - body.left()).abs() < 1.);
            } else {
                let (_, time) = labels
                    .iter()
                    .find(|(t, _)| *t == lines[i].time)
                    .expect("outgoing time");
                assert!(time.center().y > r.bottom());
                assert!(time.right() <= r.right() + avatar - 19.);
                if paragraph {
                    assert!(time.top() >= body.bottom() - 1.);
                } else {
                    assert!(time.left() > body.right());
                }
            }
            if !mine || paragraph {
                assert!((edge(body) - gutter).abs() < 1.);
            }
            if width < 725. && mine && paragraph {
                // The compact rail and its 6 pt bridge remain outside the wrapped paragraph.
                assert!(body.width() > width * 0.66 && body.width() <= width - 147.);
            } else {
                assert!(body.width() <= width * 0.72 + 1.);
            }
            if mine && paragraph {
                let text = output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Text(t) if t.galley.text() == lines[i].body => Some(&t.galley),
                        _ => None,
                    })
                    .unwrap();
                assert!(text.rows.len() > 1);
                assert!(text.rows.iter().all(|row| row.pos.x.abs() < 1.));
            }
            if !mine {
                assert!(labels.iter().any(|(t, time)| {
                    let gap = time.left() - r.right();
                    *t == lines[i].time
                        && (time.center().y - r.center().y).abs() < 6.
                        && (7.0..15.).contains(&gap)
                }));
            }
        }
    }

    #[test]
    fn hover_actions_target_the_individual_grouped_message() {
        check_grouped_actions(Scheme::Emerald);
    }

    #[test]
    fn fluent_actions_work_on_both_sides_of_the_chat() {
        check_grouped_actions(Scheme::Fluent);
    }

    fn check_grouped_actions(scheme: Scheme) {
        use message_actions::Menu;
        let previous = Appearance {
            scheme: Scheme::Emerald,
            ..Default::default()
        };
        crate::design::activate(Appearance { scheme, ..previous });
        // Exercise grouped rows with a quote and a stable scroll height.
        let ctx = Context::default();
        let mut panel = media::Panel::default();
        let mut lines = VecDeque::new();
        for mut post in page(1, Dir::Latest).posts.into_iter().take(2) {
            post.mine = true;
            post.details.editable = true;
            post.details.reply = Some([7; 32]);
            lines.push_back(Line::from(post));
        }
        let mut height = None;
        let mut frame = |panel: &mut media::Panel, lines: &VecDeque<Line>, me, pos, press| {
            let mut events = vec![E::PointerMoved(pos)];
            if let Some((button, pressed)) = press {
                events.push(E::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 640., 380.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        lines[1].draw(ui, 640., me, panel, lines, true);
                        let h = ui.cursor().min.y;
                        assert_eq!(*height.get_or_insert(h), h);
                    });
                },
            );
        };
        let mut click = |panel: &mut media::Panel, lines: &VecDeque<Line>, me, x, button| {
            for x in [320., x] {
                frame(panel, lines, me, pos2(x, 22.), None);
            }
            for pressed in [true, false] {
                frame(panel, lines, me, pos2(x, 22.), Some((button, pressed)));
            }
        };
        let id = [2; 32];
        let primary = PointerButton::Primary;
        // The 310 pt quote determines the actual tile, even in a grouped row.
        let incoming = 64. + 310. + 9. + 6.;
        let own = 640. - incoming - 132.;
        click(&mut panel, &lines, Some(1), own + 18., primary);
        assert!(matches!(panel.menu.take(),Some(Menu::React(h)) if h==id));
        click(&mut panel, &lines, Some(1), own + 50., primary);
        assert_eq!(panel.reply.take(), Some(id));
        assert!(panel.focus);
        click(&mut panel, &lines, Some(1), own + 82., primary);
        assert!(matches!(panel.menu.take(),Some(Menu::Edit(h,text)) if h==id&&text==lines[1].body));
        click(&mut panel, &lines, Some(1), 360., PointerButton::Secondary);
        assert!(matches!(panel.menu.take(),Some(Menu::Choose(h)) if h==id));
        click(&mut panel, &lines, None, 360., PointerButton::Secondary);
        assert!(panel.menu.is_none());
        lines[1].meta.as_mut().unwrap().mine = false;
        click(&mut panel, &lines, Some(1), incoming + 18., primary);
        assert!(matches!(panel.menu.take(),Some(Menu::React(h)) if h==id));
        click(&mut panel, &lines, Some(1), incoming + 50., primary);
        assert_eq!(panel.reply.take(), Some(id));
        assert!(panel.menu.is_none());
        crate::design::activate(previous);
    }

    #[test]
    fn read_only_visible_progress_in_focused_chat() {
        let ctx = Context::default();
        let tag = [1; 16];
        let mut app = BitWave {
            me: Some(1),
            ..Default::default()
        };
        app.chat = page(1, Dir::Latest)
            .posts
            .into_iter()
            .map(Line::from)
            .collect();
        let draw = |app: &mut BitWave, wheel: f32| {
            let mut events = vec![E::PointerMoved(pos2(300., 150.))];
            if wheel != 0. {
                events.push(E::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0., wheel),
                    modifiers: Default::default(),
                });
            }
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 640., 340.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| app.bubble_list(ui, 620.));
                },
            );
        };
        // Reuse a scroll area which was at the end of another room.
        for _ in 0..5 {
            draw(&mut app, 0.);
        }
        let reads = &mut app.find.saved().reads;
        reads.begin(tag, (0, [0; 32]));
        for i in 1..=PAGE {
            reads.receive(tag, (i as u64, [i as u8; 32]), false);
        }
        app.resume_reading(tag);
        app.alerts.focused = true;
        app.alerts.hidden = true;
        draw(&mut app, 0.);
        app.alerts.hidden = false;
        app.media.search.begin(false);
        draw(&mut app, 0.);
        assert_eq!(app.alerts.unread, PAGE as u32);
        app.media.search = Default::default();
        app.hub.sidebar.drawer = true;
        for _ in 0..5 {
            draw(&mut app, 0.);
        }
        assert_eq!(app.alerts.unread, PAGE as u32);
        assert_eq!(app.find.saved().reads.count(tag), PAGE as u32);
        app.hub.sidebar.drawer = false;
        for _ in 0..40 {
            draw(&mut app, 0.);
        }
        assert!(
            (1..PAGE as u32).contains(&app.alerts.unread),
            "{}",
            app.alerts.unread
        );
        assert_eq!(app.alerts.unread, app.find.saved().reads.count(tag));
        app.alerts.focused = false;
        let before = app.alerts.unread;
        for _ in 0..40 {
            draw(&mut app, -300.);
        }
        assert_eq!(app.alerts.unread, before);
        app.alerts.focused = true;
        for _ in 0..3 {
            draw(&mut app, 0.);
        }
        assert_eq!(app.alerts.unread, 0);
        assert_eq!(app.find.saved().reads.first(tag), None);
    }

    #[test]
    fn temporary_chat_waits_for_drawer_to_close_before_reading() {
        let ctx = Context::default();
        let mut app = BitWave::default();
        app.find.ephemeral = true;
        app.alerts.focused = true;
        app.media.at_end = true;
        app.hub.sidebar.drawer = true;
        let post = page(1, Dir::Latest).posts.into_iter().next().unwrap();
        let key = (post.stamp, post.details.id);
        app.track_unread(key);
        app.chat.push_back(Line::from(post));
        app.alerts.set_unread(1);
        for covered in [true, false] {
            app.hub.sidebar.drawer = covered;
            for _ in 0..3 {
                let _ = ctx.run(RawInput::default(), |ctx| {
                    CentralPanel::default().show(ctx, |ui| app.bubble_list(ui, 620.));
                });
            }
            assert!(app.media.at_end);
            assert_eq!(app.reading_chat(), !covered);
            assert_eq!(app.alerts.unread, u32::from(covered));
        }
    }

    #[test]
    fn jump_to_first_unread_outside_loaded_page() {
        let ctx = Context::default();
        let mut media = media::Panel::default();
        let mut lines = VecDeque::new();
        media.apply(&mut lines, Ok(page(96, Dir::Latest)));
        let target = (52, [52; 32]);
        let frame = |media: &mut media::Panel, lines: &VecDeque<Line>, jump| {
            let mut request = None;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 640., 380.)),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let v = show(ui, 620., Some(1), media, lines, jump, 350.);
                        request = request.or(v.request);
                    });
                },
            );
            request
        };
        frame(&mut media, &lines, false);
        media.unread = Some(target);
        assert_eq!(frame(&mut media, &lines, true), Some(Dir::At(target)));
        media.apply(&mut lines, Ok(page(40, Dir::At(target))));
        assert!(media.history.older && media.history.newer);
        frame(&mut media, &lines, false);
        assert_eq!(media.highlight.map(|h| h.0), Some(target.1));
        assert!(media.jump.is_none());
    }

    #[test]
    fn editing_above_the_viewport_and_a_banner_keep_the_reading_position() {
        let mut panel = media::Panel::default();
        let mut lines = VecDeque::new();
        panel.apply(&mut lines, Ok(page(0, Dir::Latest)));
        let ctx = Context::default();
        let draw = |panel: &mut media::Panel, lines: &VecDeque<Line>, banner: f32, wheel: f32| {
            let mut input = RawInput {
                screen_rect: Some(rect(0., 0., 760., 420.)),
                ..Default::default()
            };
            input.events.push(E::PointerMoved(pos2(300., 200.)));
            if wheel != 0. {
                input.events.push(E::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0., wheel),
                    modifiers: Default::default(),
                });
            }
            ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.add_space(banner);
                    let v = show(ui, 720., Some(1), panel, lines, false, 390. - banner);
                    panel.at_end = v.end;
                });
            })
        };
        for _ in 0..6 {
            draw(&mut panel, &lines, 0., 0.);
        }
        draw(&mut panel, &lines, 0., 180.);
        for _ in 0..60 {
            draw(&mut panel, &lines, 0., 0.);
        }
        assert!(!panel.at_end && panel.history.previous > 0.);
        let y = |output: FullOutput| {
            output
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    Shape::Text(t)
                        if t.galley.text().starts_with("řádek")
                            && (110.0..300.0).contains(&t.pos.y) =>
                    {
                        Some((t.galley.text().to_owned(), t.pos.y))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let before = y(draw(&mut panel, &lines, 0., 0.));
        assert!(!before.is_empty());
        lines[0].body = "řádek 0\n".repeat(5);
        for banner in [0., 44., 0.] {
            assert_eq!(y(draw(&mut panel, &lines, banner, 0.)), before);
            assert_eq!(y(draw(&mut panel, &lines, banner, 0.)), before);
        }
        let (_, _, shifts, fixed) = chat_render::sample(&ctx);
        assert!(shifts >= 3 && fixed >= 3);
    }

    #[test]
    fn history_scroll_loads_once_and_preserves_anchor() {
        let mut panel = media::Panel::default();
        let mut lines = VecDeque::new();
        panel.apply(&mut lines, Ok(page(96, Dir::Latest)));
        let ctx = Context::default();
        let paint = |panel: &mut media::Panel, lines: &VecDeque<Line>, wheel: bool| {
            let mut request = None;
            let mut events = vec![E::PointerMoved(pos2(300., 200.))];
            if wheel {
                events.push(E::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0., 700.),
                    modifiers: Default::default(),
                });
            }
            let input = RawInput {
                screen_rect: Some(rect(0., 0., 640., 380.)),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let v = show(ui, 620., Some(1), panel, lines, false, 350.);
                    request = request.or(v.request);
                });
            });
            request
        };
        for _ in 0..5 {
            assert_eq!(paint(&mut panel, &lines, false), None);
        }
        assert!(panel.history.previous > 100.);
        let request = (0..35)
            .find_map(|_| paint(&mut panel, &lines, true))
            .expect("scroll triggered page");
        assert_eq!(request, Dir::Older((96, [96; 32])));
        for _ in 0..100 {
            assert_eq!(paint(&mut panel, &lines, false), None);
        }
        let before = panel.history.visible.unwrap();
        panel.apply(&mut lines, Ok(page(72, request)));
        for _ in 0..3 {
            assert_eq!(paint(&mut panel, &lines, false), None);
        }
        let after = panel.history.visible.unwrap();
        assert_eq!(before.0, after.0);
        assert!((before.1 - after.1).abs() < 2.);
        for n in [48, 24, 0] {
            let at = cursor(lines.front().unwrap()).unwrap();
            panel.apply(&mut lines, Ok(page(n, Dir::Older(at))));
            assert!(lines.len() <= 3 * PAGE);
        }
        assert!(!panel.history.older && panel.history.newer);
        let at = cursor(lines.back().unwrap()).unwrap();
        panel.apply(&mut lines, Ok(page(72, Dir::Newer(at))));
        assert_eq!(
            lines.iter().map(|l| l.stamp).collect::<Vec<_>>(),
            (24..96).collect::<Vec<_>>()
        );
    }
}
