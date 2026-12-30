//! The local archive supplies one verified page at a time. Dropping the receiver
//! on a query change also discards any outstanding result from the old scan.
use super::*;
use crate::net::archive::{Cursor, PAGE, Page, Scan, names::Names};
use quick_find::fold;
use std::sync::mpsc;

#[derive(Default)]
pub(super) struct Search {
    pub open: bool,
    pins: bool,
    query: String,
    focus: bool,
    start: Option<Instant>,
    before: Option<Cursor>,
    waiting: Option<mpsc::Receiver<Result<Page, String>>>,
    rows: Vec<Line>,
    error: String,
    more: bool,
    top: bool,
}

impl Search {
    #[cfg(test)]
    pub fn result_count(&self) -> usize {
        self.rows.len()
    }
    pub fn begin(&mut self, pins: bool) {
        *self = Self {
            open: true,
            pins,
            focus: true,
            ..Default::default()
        };
        self.restart(Duration::ZERO);
    }
    pub(super) fn start_query(&mut self, query: String) {
        *self = Self {
            open: true,
            query,
            focus: true,
            ..Default::default()
        };
        self.restart(Duration::ZERO);
    }
    fn restart(&mut self, delay: Duration) {
        self.waiting = None;
        self.before = None;
        self.more = false;
        self.top = true;
        self.rows.clear();
        self.error.clear();
        self.start = (self.pins || !self.query.trim().is_empty()).then(|| Instant::now() + delay);
    }
    pub fn changed(&mut self, post: &crate::net::archive::Post) {
        if self.open
            && (self.rows.iter().any(|r| {
                r.meta
                    .as_ref()
                    .is_some_and(|m| m.details.id == post.details.id)
            }) || self.pins && post.details.pin().is_some()
                || !post.historical)
        {
            self.restart(Duration::from_millis(180));
        }
    }

    fn accept(&mut self, page: Page, names: &Names) {
        let q = fold(self.query.trim());
        let mut posts = page.posts.into_iter().rev().peekable();
        while let Some(p) = posts.next() {
            self.before = Some((p.stamp, p.details.id));
            if p.details.deleted || self.pins && p.details.pin().is_none() {
                continue;
            }
            let line = Line::from(p);
            if matches(&line, names, &q) {
                self.rows.push(line);
                if self.rows.len() == PAGE {
                    self.more = page.older || posts.peek().is_some();
                    return;
                }
            }
        }
        if page.older && self.before.is_some() {
            self.start = Some(Instant::now());
        }
    }

    fn poll(&mut self, ctx: &Context, names: &Names, send: impl FnOnce(Scan) -> bool) {
        if let Some(rx) = &self.waiting {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(60));
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err("Čtení historie bylo přerušeno.".into())
                }
            };
            self.waiting = None;
            match result {
                Ok(page) => self.accept(page, names),
                Err(message) => self.error = message,
            }
        }
        if let Some(start) = self.start {
            if start > Instant::now() {
                ctx.request_repaint_after(start.saturating_duration_since(Instant::now()));
                return;
            }
            self.start = None;
            let (reply, rx) = mpsc::channel();
            if send(Scan {
                before: self.before,
                reply,
            }) {
                self.waiting = Some(rx);
                ctx.request_repaint_after(Duration::from_millis(60));
            } else {
                self.error = "Historii teď nelze prohledat.".into();
            }
        }
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        names: &Names,
        send: impl FnOnce(Scan) -> bool,
    ) -> Option<Cursor> {
        if !self.open {
            return None;
        }
        let mut selected = None;
        let mut close = false;
        let modal = BitWave::dialog("search-messages").show(ctx, |ui| {
            BitWave::dialog_style(ui);
            let width = (ctx.content_rect().width() - 96.).min(540.);
            ui.set_width(width);
            let (head, _) = ui.allocate_exact_size(vec2(width, 38.), Sense::hover());
            for (i, (label, glyph)) in [("Hledat", Icon::Search), ("Připnuté", Icon::Pin)]
                .into_iter()
                .enumerate()
            {
                let active = self.pins == (i == 1);
                if button(
                    ui,
                    rect(head.left() + i as f32 * 138., head.top(), 130., 38.),
                    label,
                    Some(glyph),
                    if active {
                        swatch().selected
                    } else {
                        swatch().field
                    },
                    if active {
                        swatch().accent
                    } else {
                        swatch().sub
                    },
                ) && !active
                {
                    self.begin(i == 1);
                }
            }
            close = button(
                ui,
                rect(head.right() - 38., head.top(), 38., 38.),
                "×",
                None,
                swatch().field,
                swatch().sub,
            );
            ui.add_space(4.);
            let (r, _) = ui.allocate_exact_size(vec2(width, 42.), Sense::hover());
            let edit = search_field(
                ui,
                r,
                &mut self.query,
                if self.pins {
                    "Filtrovat připnuté zprávy…"
                } else {
                    "Text zprávy, jméno nebo odkaz na zprávu…"
                },
                128,
                None,
            );
            if std::mem::take(&mut self.focus) {
                edit.request_focus();
            }
            if edit.changed() {
                self.restart(Duration::from_millis(220));
            }
            if !self.pins
                && let Some(target) = reading::parse_link(&self.query)
            {
                settings_ui::hint(ui, "Odkaz se hledá pouze v historii této místnosti.");
                if ui.action_button("Přejít na zprávu").clicked()
                    || (edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                {
                    selected = Some(target);
                }
                return;
            }
            self.poll(ctx, names, send);
            let busy = self.waiting.is_some() || self.start.is_some();
            let status = if busy {
                "Prohledávám místní historii…"
            } else if self.rows.is_empty() {
                if self.pins && self.query.trim().is_empty() {
                    "Zatím tu nikdo nepřipnul žádnou zprávu."
                } else if self.query.trim().is_empty() {
                    "Hledání je soukromé a prochází historii uloženou na tomto zařízení."
                } else {
                    "V místní historii není žádná shoda."
                }
            } else if self.pins {
                "Připnutí vidí všichni v místnosti."
            } else {
                "Výsledky z místní historie od nejnovějších"
            };
            if self.error.is_empty() {
                settings_ui::hint(ui, status);
            } else {
                ui.colored_label(ROSE, &self.error);
                if ui.action_button("Zkusit znovu").clicked() {
                    self.restart(Duration::ZERO);
                }
            }
            let mut list = ScrollArea::vertical()
                .id_salt("message-results")
                .max_height((ctx.content_rect().height() * 0.49).min(410.))
                .auto_shrink([false, true]);
            if std::mem::take(&mut self.top) {
                list = list.vertical_scroll_offset(0.);
            }
            list.show(ui, |ui| {
                ui.set_min_height(138.);
                for line in &self.rows {
                    let Some(meta) = &line.meta else {
                        continue;
                    };
                    let (r, hit) = ui
                        .allocate_exact_size(vec2(ui.available_width() - 10., 64.), Sense::click());
                    let hit = hit
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text("Zobrazit v chatu");
                    if hit.gained_focus() {
                        hit.scroll_to_me(None);
                    }
                    let p = ui.painter();
                    let (fill, edge) = controls::interaction(&hit, swatch().card, swatch().border);
                    panel(p, r, 10, fill, edge);
                    controls::reveal(p, &hit, r);
                    let x = r.left() + 14.;
                    let y = r.top() + 19.;
                    let pinned = meta.details.pin().is_some();
                    if pinned {
                        icon(p, pos2(x + 8., y), Icon::Pin, swatch().accent);
                    }
                    let offset = if pinned { 25. } else { 0. };
                    let name = line.display_name(names);
                    fit_text(
                        p,
                        rect(x + offset, y - 10., r.width() - 175. - offset, 20.),
                        name,
                        14.,
                        swatch().accent,
                    );
                    let date = line
                        .day
                        .map(|d| d.format("%-d. %-m. %Y").to_string())
                        .unwrap_or_default();
                    p.text(
                        pos2(r.right() - 14., y),
                        Align2::RIGHT_CENTER,
                        format!("{date}  ·  {}", line.time),
                        FontId::proportional(12.),
                        swatch().sub,
                    );
                    let text = line
                        .meta
                        .as_ref()
                        .and_then(|m| m.details.file.as_ref())
                        .map(|f| format!("📎 {}  {}", f.name, line.body));
                    let snippet = preview(text.as_deref().unwrap_or(&line.body), self.query.trim());
                    hit.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            ui.is_enabled(),
                            format!(
                                "Zobrazit v chatu · {name} · {date} · {} · {snippet}",
                                line.time
                            ),
                        )
                    });
                    crate::emoji::inline(
                        &p.with_clip_rect(r.shrink(8.).intersect(ui.clip_rect())),
                        x,
                        r.top() + 43.,
                        &snippet,
                        15.,
                        swatch().text,
                    );
                    if hit.clicked() {
                        selected = Some((line.stamp, meta.details.id));
                    }
                }
                if self.more && ui.action_button("Další výsledky").clicked() {
                    self.rows.clear();
                    self.more = false;
                    self.top = true;
                    self.start = Some(Instant::now());
                    ui.ctx().request_repaint();
                }
            });
            if !self.rows.is_empty() {
                ui.add_space(3.);
                settings_ui::hint(ui, "Kliknutím na výsledek přejdeš ke zprávě v chatu.");
            }
        });
        if close || selected.is_some() || modal.should_close() {
            *self = Self::default();
        }
        selected
    }
}

pub(super) fn matches(line: &Line, names: &Names, query: &str) -> bool {
    line.meta.as_ref().is_some_and(|meta| {
        !meta.details.deleted
            && (query.is_empty()
                || fold(&line.body).contains(query)
                || meta
                    .details
                    .file
                    .as_ref()
                    .is_some_and(|f| fold(&f.name).contains(query))
                || fold(line.display_name(names)).contains(query))
    })
}

pub(super) fn preview(text: &str, query: &str) -> String {
    if text.is_empty() {
        return "Obrázek nebo GIF".into();
    }
    let lower = fold(text);
    let at = lower
        .find(&fold(query))
        .map_or(0, |i| lower[..i].chars().count());
    let skip = at.saturating_sub(18);
    let excerpt: String = text
        .chars()
        .skip(skip)
        .take(112)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if skip > 0 {
        format!("…{excerpt}")
    } else {
        excerpt
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::archive::{Details, Direction, PIN, Post};
    fn post(n: u8, text: &str) -> Post {
        Post {
            key: [1; 32],
            name: "Žaneta".into(),
            stamp: n as u64,
            body: text.into(),
            mine: false,
            historical: true,
            image: None,
            details: Details {
                id: [n; 32],
                ..Default::default()
            },
        }
    }
    fn batch(posts: Vec<Post>, older: bool) -> Page {
        Page {
            direction: Direction::Latest,
            posts,
            older,
            newer: false,
        }
    }
    #[test]
    fn search_pages_filters_and_cancels_stale_results() {
        let ctx = Context::default();
        let names = Names::default();
        let mut s = Search::default();
        s.begin(true);
        let mut obsolete = None;
        s.poll(&ctx, &names, |scan| {
            obsolete = Some(scan.reply);
            true
        });
        s.begin(false);
        assert!(obsolete.unwrap().send(Ok(batch(vec![], false))).is_err());
        s.query = "  PŘÍLOHA ".into();
        s.accept(batch(vec![post(4, "Bez shody")], true), &names);
        let mut old = post(3, "Příloha odstraněná");
        old.details.deleted = true;
        s.poll(&ctx, &names, |scan| {
            assert_eq!(scan.before, Some((4, [4; 32])));
            scan.reply
                .send(Ok(batch(
                    vec![post(1, "Příloha k zápisu"), post(2, "Ahoj"), old],
                    false,
                )))
                .unwrap();
            true
        });
        s.poll(&ctx, &names, |_| panic!());
        assert_eq!(s.rows.len(), 1);
        assert_eq!(s.rows[0].stamp, 1);
        s.begin(false);
        s.query = "žaneta".into();
        s.accept(
            batch((0..30).map(|i| post(i, "Text")).collect(), true),
            &names,
        );
        assert_eq!(s.rows.len(), PAGE);
        assert!(s.more);
        assert_eq!(s.before, Some((6, [6; 32])));
        assert!(preview(&format!("{}začátek", "ř".repeat(90)), "začátek").ends_with("začátek"));
    }

    #[test]
    fn palette_search_keeps_the_query_and_seeks_the_verified_archive() {
        let mut s = Search::default();
        s.start_query("Vylet".into());
        assert!(s.open && s.focus && s.start.is_some());
        let mut removed = post(4, "Výlet");
        removed.details.deleted = true;
        s.accept(
            batch(vec![post(1, "Nepodstatné"), removed], true),
            &Names::default(),
        );
        assert!(s.rows.is_empty() && s.start.is_some());
        s.accept(
            batch(vec![post(2, "Vy\u{301}let na hory")], false),
            &Names::default(),
        );
        assert_eq!(s.rows.len(), 1);
        assert_eq!(history::cursor(&s.rows[0]), Some((2, [2; 32])));
    }
    #[test]
    fn pins_exclude_deleted_messages_and_update_when_removed() {
        let mut s = Search::default();
        s.begin(true);
        let mut pinned = post(2, "Ahoj");
        pinned.details.extra.push((PIN.into(), 1, false));
        let mut deleted = post(3, "Tajný text");
        deleted.details.extra.push((PIN.into(), 1, true));
        deleted.details.deleted = true;
        s.accept(
            batch(vec![post(1, "Bez připnutí"), pinned, deleted], false),
            &Names::default(),
        );
        assert_eq!(s.rows.len(), 1);
        assert_eq!(s.rows[0].stamp, 2);
        s.changed(&post(2, "Ahoj"));
        assert!(s.rows.is_empty());
    }
}
