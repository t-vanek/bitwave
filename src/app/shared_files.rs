//! The dialog owns its cursors, results and answer channels. Closing it or
//! changing rooms drops the outstanding work without touching the chat window.
use super::*;
use crate::{
    files::{self, Probe, Sources, Validity},
    net::archive::{self, Change, Cursor, FilePage, FileScan, Hash, PAGE, Post, names::Names},
};
use std::sync::mpsc::{self, Receiver, TryRecvError};

const REFRESH: Duration = Duration::from_secs(15);
const INTERVAL: Duration = Duration::from_millis(350);

#[derive(Default)]
pub(super) struct Overview {
    pub open: bool,
    query: String,
    mine: bool,
    queue: bool,
    previous: Vec<Option<Cursor>>,
    before: Option<Cursor>,
    waiting: Option<Receiver<Result<FilePage, String>>>,
    scan_at: Option<Instant>,
    rows: Vec<Row>,
    top: bool,
    error: String,
    action_error: String,
    confirm: Option<Hash>,
    stopping: Option<(Hash, Instant)>,
    notice: String,
    next_probe: Option<Instant>,
}

struct Row {
    cursor: Cursor,
    key: Hash,
    name: String,
    file: Box<files::Meta>,
    sent: String,
    mine: bool,
    may_stop: bool,
    stats: Option<Result<Sources, String>>,
    checked_at: Option<Instant>,
    pending: Option<(Instant, Receiver<Result<Sources, String>>)>,
}

fn remaining(validity: Validity, now: u64) -> String {
    match validity {
        Validity::Original => "Do přesunutí".into(),
        Validity::Legacy => "Bez limitu".into(),
        Validity::Until(end) => {
            let sec = end.saturating_sub(now).div_ceil(1000);
            match sec {
                0 => "Vypršela".into(),
                1..60 => format!("{sec} s"),
                60..3600 => format!("{} min {} s", sec / 60, sec % 60),
                3600..86400 => format!("{} h {} min", sec / 3600, sec / 60 % 60),
                _ => format!("{} d {} h", sec / 86400, sec / 3600 % 24),
            }
        }
    }
}

impl Overview {
    pub fn begin(&mut self) {
        *self = Self {
            open: true,
            ..Default::default()
        };
        self.reload(Duration::ZERO);
    }
    fn reload(&mut self, delay: Duration) {
        self.rows.clear();
        self.before = self.previous.last().copied().flatten();
        self.waiting = None;
        self.scan_at = Some(Instant::now() + delay);
        self.error.clear();
        self.action_error.clear();
        self.confirm = None;
        self.top = true;
    }
    pub fn changed(&mut self, post: &Post) {
        if !self.open {
            return;
        }
        let id = post.details.id;
        let removed = post.details.deleted || post.details.file.is_none();
        if removed && self.stopping.is_some_and(|(key, _)| key == id) {
            self.stopping = None;
            self.notice = "Sdílení bylo ukončeno.".into();
        }
        if removed && self.confirm == Some(id) {
            self.confirm = None;
        }
        if let Some(i) = self.rows.iter().position(|row| row.cursor.1 == id) {
            if removed {
                self.rows.remove(i);
            } else if post.details.file.as_deref() != Some(&*self.rows[i].file) {
                self.reload(Duration::ZERO);
            }
        } else if (post.details.file.is_some() && self.previous.is_empty())
            || self.waiting.is_some() && (post.details.deleted || post.details.revision != 0)
        {
            // Drop a snapshot that could still contain the previous offer.
            self.reload(Duration::from_millis(150));
        }
    }
    pub fn download_error(&mut self, message: String) {
        self.action_error = message;
    }
    pub fn change_error(&mut self, message: &str) {
        if self.stopping.take().is_some() {
            self.action_error = message.to_owned();
        }
    }
    fn accept(&mut self, page: FilePage, names: &Names) {
        let q = self.query.trim().to_lowercase();
        for post in page.posts {
            if post.details.deleted || self.mine && !post.mine {
                continue;
            }
            let may_stop = post.details.stoppable_file(post.mine).is_some();
            let Some(file) = post.details.file else {
                continue;
            };
            if !q.is_empty()
                && !file.name.to_lowercase().contains(&q)
                && !names
                    .get(&post.key)
                    .unwrap_or(&post.name)
                    .to_lowercase()
                    .contains(&q)
            {
                continue;
            }
            self.rows.push(Row {
                cursor: (post.stamp, post.details.id),
                sent: message_actions::file_time(post.stamp),
                key: post.key,
                name: post.name,
                mine: post.mine,
                file,
                may_stop,
                stats: None,
                checked_at: None,
                pending: None,
            });
        }
        self.before = page.next;
        if self.before.is_some() && self.rows.len() < PAGE {
            self.scan_at = Some(Instant::now());
        }
    }
    fn poll(&mut self, ctx: &Context, names: &Names, session: Option<&Session>) {
        if let Some((_, sent)) = self.stopping {
            if sent.elapsed() >= Duration::from_secs(10) {
                self.change_error("Změnu se nepodařilo potvrdit. Obnov přehled.");
            } else {
                ctx.request_repaint_after(Duration::from_millis(150));
            }
        }
        if let Some(rx) = &self.waiting {
            let reply = rx.try_recv();
            if !matches!(reply, Err(TryRecvError::Empty)) {
                self.waiting = None;
                match reply {
                    Ok(Ok(page)) => self.accept(page, names),
                    Ok(Err(message)) => self.error = message,
                    Err(_) => self.error = "Čtení historie bylo přerušeno.".into(),
                }
            }
        }
        if let Some(at) = self.scan_at {
            if at <= Instant::now() {
                self.scan_at = None;
                let (reply, rx) = mpsc::channel();
                let scan = FileScan {
                    before: self.before,
                    reply,
                };
                if session.is_some_and(|s| s.tx.try_send(Input::FileScan(scan)).is_ok()) {
                    self.waiting = Some(rx);
                } else {
                    self.error = "Historii teď nelze načíst. Obnov přehled.".into();
                }
            } else {
                ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
            }
        }
        if self.waiting.is_some() {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        for row in &mut self.rows {
            if let Some((started, rx)) = &row.pending {
                row.stats = Some(match rx.try_recv() {
                    Ok(result) => result,
                    Err(TryRecvError::Empty) if started.elapsed() < Duration::from_secs(8) => {
                        ctx.request_repaint_after(Duration::from_millis(150));
                        continue;
                    }
                    Err(_) => Err("Zjišťování dostupnosti bylo přerušeno.".into()),
                });
                row.pending = None;
                row.checked_at = Some(Instant::now());
            }
        }
    }

    fn probe(&mut self, ctx: &Context, session: Option<&Session>, visible: &[usize]) {
        let Some(session) = session else { return };
        if visible.is_empty() || self.rows.iter().filter(|r| r.pending.is_some()).count() >= 2 {
            return;
        }
        let now = Instant::now();
        if let Some(at) = self.next_probe
            && at > now
        {
            ctx.request_repaint_after(at - now);
            return;
        }
        // Check the least recently refreshed visible offer first. Never send
        // a request per animation frame or for offscreen results.
        let Some(i) = visible
            .iter()
            .copied()
            .filter(|&i| self.rows[i].pending.is_none())
            .min_by_key(|&i| self.rows[i].checked_at)
        else {
            return;
        };
        let row = &mut self.rows[i];
        if let Some(at) = row.checked_at
            && at + REFRESH > now
        {
            ctx.request_repaint_after(at + REFRESH - now);
            return;
        }
        let (reply, rx) = mpsc::channel();
        let request = Probe {
            id: row.cursor.1,
            stamp: row.cursor.0,
            token: row.file.token,
            reply,
        };
        if session.tx.try_send(Input::FileSources(request)).is_ok() {
            row.pending = Some((now, rx));
        } else {
            row.stats = Some(Err("Místnost teď neodpovídá.".into()));
            row.checked_at = Some(now);
        }
        self.next_probe = Some(now + INTERVAL);
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        names: &Names,
        title: &str,
        session: Option<&Session>,
        downloads: &mut files::Downloads,
        can_download: bool,
    ) -> Option<Selection> {
        self.poll(ctx, names, session);
        let mut selected = None;
        let mut close = false;
        let confirming = self.confirm.is_some();
        let modal = BitWave::dialog("shared-files").show(ctx, |ui| {
            BitWave::dialog_style(ui);
            if let Some(id) = self.confirm {
                let Some(row) = self
                    .rows
                    .iter()
                    .find(|r| r.cursor.1 == id && r.may_stop && !r.file.expired())
                else {
                    self.confirm = None;
                    ctx.request_repaint();
                    return;
                };
                row.file.repaint_at_expiry(ctx);
                ui.set_width(420.);
                if let Some(confirmed) =
                    message_actions::stop_confirmation(ui, &row.file, row.cursor.0)
                {
                    self.confirm = None;
                    if confirmed {
                        if session.is_some_and(|s| {
                            s.tx.try_send(Input::Change(Change::StopSharing(id)))
                                .is_ok()
                        }) {
                            self.stopping = Some((id, Instant::now()));
                            self.notice.clear();
                            self.action_error.clear();
                        } else {
                            self.action_error = "Ukončení sdílení se nepodařilo odeslat.".into();
                        }
                    }
                    ctx.request_repaint();
                }
                return;
            }

            let width = (ctx.content_rect().width() - 88.).min(860.);
            ui.set_width(width);
            if downloads.is_empty() {
                self.queue = false;
            }
            close = self.controls(ui, width, title, downloads);
            if self.queue {
                downloads.list(ui, width);
                return;
            }
            let busy = self.scan_at.is_some() || self.waiting.is_some();
            if !downloads.is_empty() {
                downloads.preview(ui, width);
            }
            selected = self.list(ui, width, names, session, downloads, can_download);
            self.footer(ui, width, busy);
        });
        if confirming && modal.should_close() {
            self.confirm = None;
            ctx.request_repaint();
        } else if close || matches!(selected, Some(Selection::Jump(_))) || modal.should_close() {
            *self = Self::default();
        }
        selected
    }
    fn controls(
        &mut self,
        ui: &mut Ui,
        width: f32,
        title: &str,
        downloads: &mut files::Downloads,
    ) -> bool {
        let (head, _) = ui.allocate_exact_size(vec2(width, 44.), Sense::hover());
        let p = ui.painter();
        p.rect_filled(
            rect(head.left(), head.top() + 1., 42., 42.),
            radius(12),
            swatch().selected,
        );
        icon(
            p,
            head.left_center() + vec2(21., 0.),
            Icon::Folder,
            swatch().accent,
        );
        fit_text(
            p,
            rect(head.left() + 55., head.top(), width - 364., 24.),
            if self.queue {
                "Fronta stahování"
            } else {
                "Sdílené soubory"
            },
            20.,
            swatch().text,
        );
        fit_text(
            p,
            rect(head.left() + 55., head.top() + 25., width - 364., 19.),
            if title.is_empty() {
                "Společný chat"
            } else {
                title
            },
            13.,
            swatch().sub,
        );
        if !downloads.is_empty() {
            let label = if self.queue {
                "K souborům".to_owned()
            } else {
                format!("Fronta · {}", downloads.len())
            };
            if button_response(
                ui,
                rect(head.right() - 292., head.top() + 3., 129., 38.),
                &label,
                None,
                swatch().selected,
                swatch().accent,
            )
            .on_hover_text(downloads.summary())
            .clicked()
            {
                self.queue = !self.queue;
                ui.ctx().request_repaint();
            }
        }
        if button(
            ui,
            rect(head.right() - 155., head.top() + 3., 108., 38.),
            "Obnovit",
            None,
            swatch().field,
            swatch().text,
        ) {
            if self.queue {
                downloads.retry_waiting();
            } else {
                self.notice.clear();
                self.reload(Duration::ZERO);
            }
            ui.ctx().request_repaint();
        }
        let close = icon_button(
            ui,
            rect(head.right() - 38., head.top() + 3., 38., 38.),
            Icon::Close,
            "Zavřít",
            swatch().field,
            swatch().sub,
        );
        if self.queue {
            return close;
        }
        ui.add_space(6.);
        let (bar, _) = ui.allocate_exact_size(vec2(width, 38.), Sense::hover());
        let changed = search_field(
            ui,
            bar.with_max_x(bar.right() - 242.),
            &mut self.query,
            "Název souboru nebo jméno autora…",
            128,
            None,
        )
        .changed();
        let mut toggle = false;
        for (mine, label, x) in [(false, "Všechny", 234.), (true, "Moje", 113.)] {
            let active = self.mine == mine;
            if button(
                ui,
                rect(bar.right() - x, bar.top(), 113., 38.),
                label,
                None,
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
                self.mine = mine;
                toggle = true;
            }
        }
        if toggle || changed {
            self.previous.clear();
            self.reload(if toggle {
                Duration::ZERO
            } else {
                Duration::from_millis(200)
            });
            ui.ctx().request_repaint();
        }

        close
    }
    fn list(
        &mut self,
        ui: &mut Ui,
        width: f32,
        names: &Names,
        session: Option<&Session>,
        downloads: &files::Downloads,
        can_download: bool,
    ) -> Option<Selection> {
        let busy = self.scan_at.is_some() || self.waiting.is_some();
        let ctx = ui.ctx().clone();
        let mut selected = None;
        let (labels, _) = ui.allocate_exact_size(vec2(width - 16., 22.), Sense::hover());
        for (area, text) in
            columns(labels)
                .into_iter()
                .zip(["Soubor a autor", "Velikost", "Zbývá", "Zdroje"])
        {
            fit_text(ui.painter(), area, text, 13., swatch().sub);
        }
        let mut visible = Vec::new();
        let mut list = ScrollArea::vertical()
            .id_salt("offer-list")
            .max_height(
                (ctx.content_rect().height() - if downloads.is_empty() { 306. } else { 399. })
                    .clamp(135., 464.),
            )
            .auto_shrink([false, true]);
        if std::mem::take(&mut self.top) {
            list = list.vertical_scroll_offset(0.);
        }
        list.show(ui, |ui| {
            ui.set_min_height(132.);
            if self.rows.is_empty() {
                let msg = if busy {
                    "Načítám místní historii…"
                } else if !self.error.is_empty() {
                    "Přehled není dostupný."
                } else if self.mine || !self.query.is_empty() {
                    "Žádné soubory neodpovídají výběru."
                } else {
                    "V místní historii nejsou žádné nabídky souborů."
                };
                center(
                    ui.painter(),
                    pos2(ui.max_rect().center().x, ui.min_rect().center().y),
                    msg,
                    15.,
                    swatch().sub,
                );
            }
            for (i, row) in self.rows.iter().enumerate() {
                let (tile, _) = ui.allocate_exact_size(vec2(width - 16., 72.), Sense::hover());
                if !ui.is_rect_visible(tile) {
                    continue;
                }
                if !row.file.expired() {
                    visible.push(i);
                }
                match row.draw(
                    ui,
                    tile,
                    names,
                    self.stopping.map(|(id, _)| id),
                    can_download,
                    downloads.has(row.cursor.1),
                ) {
                    Some(Action::Jump) => selected = Some(Selection::Jump(row.cursor)),
                    Some(Action::Download) => {
                        self.notice.clear();
                        self.action_error.clear();
                        selected = Some(Selection::Download(row.cursor.1, row.file.clone()));
                    }
                    Some(Action::Stop) => {
                        self.confirm = Some(row.cursor.1);
                        ctx.request_repaint();
                    }
                    None => {}
                }
            }
        });
        self.probe(&ctx, session, &visible);

        selected
    }
    fn footer(&mut self, ui: &mut Ui, width: f32, busy: bool) {
        let (foot, _) = ui.allocate_exact_size(vec2(width, 34.), Sense::hover());
        let (status, color) = if !self.error.is_empty() {
            (&*self.error, ROSE)
        } else if !self.action_error.is_empty() {
            (&*self.action_error, ROSE)
        } else if self.stopping.is_some() {
            ("Ukončuji sdílení…", swatch().sub)
        } else if busy {
            ("Načítám místní historii…", swatch().sub)
        } else if !self.notice.is_empty() {
            (&*self.notice, swatch().accent)
        } else {
            (
                "Kliknutím na název souboru přejdeš ke zprávě v chatu.",
                swatch().sub,
            )
        };
        let status_box = foot.with_max_x(foot.right() - 228.);
        fit_text(ui.painter(), status_box, status, 13., color);
        ui.interact(status_box, ui.id().with("file-status"), Sense::hover())
            .on_hover_text(status);
        if !self.previous.is_empty()
            && button(
                ui,
                rect(foot.right() - 218., foot.top(), 104., 34.),
                "Novější",
                None,
                swatch().field,
                swatch().text,
            )
        {
            self.previous.pop();
            self.reload(Duration::ZERO);
            ui.ctx().request_repaint();
        }
        if !busy
            && self.error.is_empty()
            && self.before.is_some()
            && button(
                ui,
                rect(foot.right() - 106., foot.top(), 106., 34.),
                "Starší",
                None,
                swatch().field,
                swatch().accent,
            )
        {
            self.previous.push(self.before);
            self.reload(Duration::ZERO);
            ui.ctx().request_repaint();
        }
        settings_ui::hint(
            ui,
            "Zdroje zahrnují i dostupné části a tvoji kopii, pokud ji sdílíš. Počty se průběžně ověřují.",
        );
    }
}

pub(super) enum Selection {
    Jump(Cursor),
    Download(Hash, Box<files::Meta>),
}

enum Action {
    Jump,
    Download,
    Stop,
}

// Keep the table aligned as the scroll bar appears and disappears.
fn columns(r: Rect) -> [Rect; 4] {
    let edge = r.right() - 148.;
    let col = |x, w| rect(x, r.top(), w, r.height());
    [
        col(r.left() + 13., r.width() - 492.),
        col(edge - 317., 87.),
        col(edge - 222., 110.),
        col(edge - 104., 103.),
    ]
}

impl Row {
    fn draw(
        &self,
        ui: &mut Ui,
        tile: Rect,
        names: &Names,
        stopping: Option<Hash>,
        can_download: bool,
        queued: bool,
    ) -> Option<Action> {
        let [title, size, ttl, sources] = columns(tile);
        let id = ui.id().with(("offer", self.cursor));
        let click = ui
            .interact(tile.with_max_x(size.right()), id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{}\n{} B  ·  {}\nZobrazit zprávu v chatu",
                self.file.name, self.file.size, self.sent
            ));
        click.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                click.enabled(),
                format!("Zobrazit zprávu v chatu · {}", self.file.name),
            )
        });
        let p = ui.painter();
        let c = swatch();
        panel(p, tile, 10, c.card, c.border);
        let (fill, edge) = controls::interaction(&click, c.card, Color32::TRANSPARENT);
        if fill != c.card || edge != Color32::TRANSPARENT {
            panel(p, click.rect, 10, fill, edge);
        }
        controls::reveal(p, &click, click.rect);
        let upper = |r: Rect| r.with_min_y(r.top() + 13.).with_max_y(r.top() + 36.);
        let lower = |r: Rect| r.with_min_y(r.top() + 37.).with_max_y(r.bottom() - 12.);
        let author = names.get(&self.key).unwrap_or(&self.name);
        let by = format!(
            "{author}{}  ·  {}",
            if self.mine { " · Ty" } else { "" },
            self.sent
        );
        fit_text(p, upper(title), &self.file.name, 15., swatch().text);
        fit_text(
            p,
            lower(title),
            &by,
            13.,
            if self.mine {
                swatch().accent
            } else {
                swatch().sub
            },
        );
        fit_text(p, size, &files::size(self.file.size), 14., swatch().text);
        let now = archive::now();
        let expired = self.file.expired();
        if matches!(self.file.validity, Validity::Until(_)) && !expired {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        let left = remaining(self.file.validity, now);
        fit_text(
            p,
            ttl,
            &left,
            14.,
            if expired { AMBER } else { swatch().text },
        );
        let detail = match self.file.validity {
            Validity::Original => {
                "Ke stažení musí být odesílatel připojený a soubor na původním místě.".into()
            }
            Validity::Legacy => "Starší nabídka bez časového omezení.".into(),
            Validity::Until(_) => self.file.validity_label(),
        };
        ui.interact(ttl, id.with("ttl"), Sense::hover())
            .on_hover_text(detail);
        if expired {
            fit_text(p, sources, "0", 14., swatch().sub);
        } else {
            let (summary, extra, tip, color) = match &self.stats {
                Some(Ok(s)) => {
                    let total = s.full + s.partial;
                    let count = if s.unanswered == 0 {
                        total.to_string()
                    } else if total == 0 {
                        "?".into()
                    } else {
                        format!("≥ {total}")
                    };
                    let extra = if s.unanswered > 0 {
                        "Neúplný údaj".to_owned()
                    } else if s.partial > 0 {
                        format!("Částečné · {}", s.partial)
                    } else if s.local {
                        "Včetně tebe".to_owned()
                    } else {
                        String::new()
                    };
                    let mut tip =
                        format!("Úplné kopie · {}\nČástečné kopie · {}", s.full, s.partial);
                    if s.local {
                        tip.push_str("\nTvoje zařízení je mezi zdroji.");
                    }
                    if s.unanswered > 0 {
                        tip.push_str(&format!("\nBez ověřené odpovědi · {}", s.unanswered));
                    }
                    if s.full == 0 && s.partial > 0 {
                        tip.push_str("\nChybí zdroj s celým souborem.");
                    }
                    (
                        count,
                        extra,
                        tip,
                        if s.full > 0 { swatch().accent } else { AMBER },
                    )
                }
                Some(Err(e)) => ("Nezjištěno".into(), String::new(), e.clone(), AMBER),
                None => (
                    "Ověřuji…".into(),
                    String::new(),
                    "Zjišťuji dostupnost u členů místnosti.".into(),
                    swatch().sub,
                ),
            };
            fit_text(
                p,
                if extra.is_empty() {
                    sources
                } else {
                    upper(sources)
                },
                &summary,
                14.,
                color,
            );
            if !extra.is_empty() {
                fit_text(p, lower(sources), &extra, 12., swatch().sub);
            }
            ui.interact(sources, id.with("sources"), Sense::hover())
                .on_hover_text(tip);
        }
        if !expired {
            let mine = self.may_stop;
            let x = tile.right() - 143.;
            let current = stopping == Some(self.cursor.1);
            let download = rect(
                x,
                tile.top() + if mine { 5. } else { 18. },
                133.,
                if mine { 29. } else { 36. },
            );
            if current {
                center(
                    p,
                    tile.right_center() - vec2(76., 0.),
                    "Ukončuji…",
                    13.,
                    swatch().sub,
                );
            } else {
                if queued {
                    center(
                        ui.painter(),
                        download.center(),
                        "Ve frontě",
                        14.,
                        swatch().accent,
                    );
                    ui.interact(download, id.with("queued"), Sense::hover())
                        .on_hover_text("Přenos můžeš ovládat ve frontě stahování.");
                } else if can_download {
                    if button_response(
                        ui,
                        download,
                        "Stáhnout",
                        None,
                        swatch().selected,
                        swatch().accent,
                    )
                    .on_hover_text(media::download_notice(
                        files::sharing(),
                        self.file.original_only(),
                    ))
                    .clicked()
                    {
                        return Some(Action::Download);
                    }
                } else {
                    center(
                        ui.painter(),
                        download.center(),
                        "Stáhnout",
                        14.,
                        swatch().sub,
                    );
                    ui.interact(download, id.with("busy"), Sense::hover())
                        .on_hover_text("Před stažením zavři náhled a zkontroluj připojení.");
                }
                if mine
                    && stopping.is_none()
                    && button(
                        ui,
                        rect(x, tile.top() + 38., 133., 29.),
                        "Ukončit sdílení",
                        None,
                        swatch().field,
                        ROSE,
                    )
                {
                    return Some(Action::Stop);
                }
            }
        }
        click.clicked().then_some(Action::Jump)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_overview_filters_older_pages_and_discards_obsolete_results() {
        let post = |n: u8, mine: bool| Post {
            key: [n; 32],
            name: if mine { "Petr" } else { "Žaneta" }.into(),
            stamp: n as u64,
            body: String::new(),
            mine,
            historical: true,
            image: None,
            details: archive::Details {
                id: [n; 32],
                editable: mine,
                file: Some(Box::new(files::Meta {
                    validity: Validity::Original,
                    name: "Plán.zip".into(),
                    size: 12,
                    token: [n; 32],
                    hash: [4; 32],
                    root: [5; 32],
                })),
                ..Default::default()
            },
        };
        let names = Names::default();
        let mut files = Overview::default();
        files.begin();
        files.query = "  ŽANETA ".into();
        let next = Some((3, [3; 32]));
        files.accept(
            FilePage {
                posts: vec![post(3, true)],
                next,
            },
            &names,
        );
        assert!(files.rows.is_empty() && files.scan_at.is_some());
        assert_eq!(files.before, next);
        files.accept(
            FilePage {
                posts: vec![post(2, false)],
                next: None,
            },
            &names,
        );
        assert_eq!(files.rows.len(), 1);
        assert!(!files.rows[0].may_stop);
        let (reply, rx) = mpsc::channel();
        files.rows[0].pending = Some((Instant::now(), rx));
        files.query = "plán".into();
        files.mine = true;
        files.reload(Duration::ZERO);
        assert!(reply.send(Ok(Sources::default())).is_err());
        files.accept(
            FilePage {
                posts: vec![post(3, true), post(2, false)],
                next: None,
            },
            &names,
        );
        assert_eq!(files.rows.len(), 1);
        assert!(files.rows[0].may_stop);
        let mut ended = post(3, true);
        ended.details.file = None;
        ended.details.revision = 1;
        files.changed(&ended);
        assert!(files.rows.is_empty());
    }
    #[test]
    fn file_overview_countdown_uses_the_absolute_expiry() {
        let now = 1234;
        let in_ms = |ms| remaining(Validity::Until(now + ms), now);
        assert_eq!(in_ms(0), "Vypršela");
        assert_eq!(in_ms(1), "1 s");
        assert_eq!(in_ms(120_000), "2 min 0 s");
        assert_eq!(in_ms(4_800_000), "1 h 20 min");
        assert_eq!(in_ms(7 * 86_400_000), "7 d 0 h");
        assert_eq!(remaining(Validity::Legacy, now), "Bez limitu");
        assert_eq!(remaining(Validity::Original, now), "Do přesunutí");
    }
}
