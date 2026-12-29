use super::*;
mod attachments;
mod clipboard;
pub(super) use clipboard::{private_files, take_shortcut};
mod klipy_store;
mod online;
use crate::{
    files,
    net::archive::{Cursor, Direction as HistoryDirection, Page, Post, Scan},
    picture::{self, Picture},
};
use attachments::Selected;
pub(super) use attachments::download_notice;
use std::{
    io::Read,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    sync::{Arc, mpsc},
};
type Bytes = Arc<Vec<u8>>;

pub(super) struct Meta {
    pub details: crate::net::archive::Details,
    pub key: [u8; 32],
    pub mine: bool,
    pub historical: bool,
    pub image: Option<Bytes>,
}
#[derive(Default)]
pub(super) struct Panel {
    pub(super) art: studio::Cache,
    pub(super) hide_art: bool,
    pub(super) greeted: bool,
    pub(super) welcome_pending: bool,
    pub(super) info_open: bool,
    pub(super) sticker: Option<(String, Vec<u8>)>,
    pub(super) board: Arc<crate::net::custom::Board>,
    pub moving: bool,
    pub(super) delivery: super::delivery::Delivery,
    pub(super) reaction_pulse: Option<(crate::net::archive::Hash, Instant)>,
    pub look: personal::Look,
    pub(super) format: rich::Options,
    pub(super) mentions: mentions::Picker,
    pub(super) roster: mentions::Roster,
    pub(super) names: crate::net::archive::names::Names,
    pub(super) portraits: portraits::Cache,
    pub(super) history: history::Window,
    pub(super) saved_text: Option<(crate::net::archive::Hash, Id, Id, Instant)>,
    pub(super) search: search::Search,
    pub(super) files: shared_files::Overview,
    pub(super) seek: Option<Cursor>,
    pub(super) highlight: Option<(crate::net::archive::Hash, Instant)>,
    pub(super) unread: Option<Cursor>,
    pub(super) read_at: Option<Instant>,
    pub(super) at_end: bool,
    pub(super) emoji: bool,
    emoji_index: Option<usize>,
    online: online::Online,
    pub(super) reply: Option<crate::net::archive::Hash>,
    pub(super) focus: bool,
    pub(super) system: bool,
    pub(super) jump: Option<crate::net::archive::Hash>,
    pub(super) hover: message_actions::Hover,
    pub(super) menu: Option<message_actions::Menu>,
    pub(super) download: Option<crate::net::archive::Hash>,
    pub(super) reaction: Option<(crate::net::archive::Hash, String)>,
    pending: VecDeque<Selected>,
    page: usize,
    outbox: VecDeque<Selected>,
    image_result: Option<mpsc::Receiver<Result<(), String>>>,
    pub(super) room_icons: room_icon::Cache,
    pub(super) downloads: files::Downloads,
    upload_job: Option<files::Job>,
    file_caption: Option<(String, Option<crate::net::archive::Hash>)>,
    saving: Option<crate::net::archive::Hash>,
    #[cfg(test)]
    pub(super) test_destination: Option<(PathBuf, u64)>,
    zoom: Option<Bytes>,
    opening: Option<mpsc::Receiver<anyhow::Result<Vec<Selected>>>>,
    decoding: Option<mpsc::Receiver<Rendered>>,
    cache: VecDeque<Rendered>,
}
struct Rendered {
    bytes: Bytes,
    pic: Option<Picture>,
    texture: Option<TextureHandle>,
    frame: usize,
    next: Instant,
}
impl Rendered {
    fn new(bytes: Bytes, pic: Option<Picture>) -> Self {
        Self {
            bytes,
            pic,
            texture: None,
            frame: 0,
            next: Instant::now(),
        }
    }
    // Keep total GIF playback time when lowering the preview frame rate.
    fn reduce_frames(&mut self) {
        if let Some(p) = &mut self.pic
            && p.frames.len() > 1
        {
            let mut frames = std::mem::take(&mut p.frames).into_iter();
            while let Some(mut f) = frames.next() {
                if let Some(other) = frames.next() {
                    f.delay += other.delay;
                }
                p.frames.push(f);
            }
            self.frame = 0;
            self.next = Instant::now();
        }
    }
    fn memory(&self) -> usize {
        self.bytes.len()
            + self.pic.as_ref().map_or(0, |p| {
                p.frames.iter().map(|f| f.pixels.len()).sum::<usize>()
            })
    }
    fn paint(&mut self, ui: &Ui, r: Rect) -> Rect {
        self.paint_playing(ui, r, true)
    }
    fn paint_playing(&mut self, ui: &Ui, r: Rect, playing: bool) -> Rect {
        let Some(pic) = &mut self.pic else {
            center(
                ui.painter(),
                r.center(),
                "Obrázek nelze zobrazit",
                14.,
                swatch().sub,
            );
            return r;
        };
        let now = Instant::now();
        if self.texture.is_none() || (playing && pic.frames.len() > 1 && now >= self.next) {
            if self.texture.is_some() {
                self.frame = (self.frame + 1) % pic.frames.len();
            }
            let slide = &pic.frames[self.frame];
            self.next = now + Duration::from_millis(slide.delay);
            let image = ColorImage::from_rgba_unmultiplied(pic.size, &slide.pixels);
            if let Some(texture) = &mut self.texture {
                texture.set(image, TextureOptions::LINEAR);
            } else {
                self.texture = Some(ui.ctx().load_texture(
                    "attachment",
                    image,
                    TextureOptions::LINEAR,
                ));
            }
        }
        if pic.frames.len() == 1 {
            pic.frames[0].pixels = Vec::new();
        }
        if playing && pic.frames.len() > 1 {
            ui.ctx()
                .request_repaint_after(self.next.saturating_duration_since(now));
        }
        let tex = self.texture.as_ref().unwrap();
        let size = tex.size_vec2();
        let dest = Rect::from_center_size(
            r.center(),
            size * (r.width() / size.x).min(r.height() / size.y),
        );
        ui.painter().image(
            tex.id(),
            dest,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        dest
    }
}
// Compact each image before decoding the next. A failed selection never
// replaces earlier drafts or silently sends just part of the selection.
fn prepare_many<T>(
    items: Vec<T>,
    capacity: usize,
    prepare: impl Fn(T) -> anyhow::Result<Selected>,
) -> anyhow::Result<Vec<Selected>> {
    anyhow::ensure!(
        items.len() <= capacity,
        "Najednou lze přiložit nejvýše {} položek. Zbývá míst: {capacity}.",
        files::MAX_ATTACHMENTS
    );
    items
        .into_iter()
        .map(|item| {
            anyhow::ensure!(!crate::net::media_blocked(), "Zařízení je uzamčeno.");
            prepare(item).map(Selected::compact)
        })
        .collect()
}

impl Panel {
    pub(super) fn pause_visuals(&mut self) {
        self.files = Default::default();
        self.mentions = Default::default();
        self.roster = Default::default();
        self.read_at = None;
        self.cache.clear();
        self.portraits = Default::default();
        self.room_icons = Default::default();
        self.zoom = None;
        self.delivery.close();
        self.hover = Default::default();
        self.menu = None;
        self.reaction = None;
        self.emoji = false;
        self.online = Default::default();
    }
    pub(super) fn attachment_menu(
        &mut self,
        ui: &Ui,
        area: Rect,
        id: Id,
        line: &Line,
        actions: reading::Actions,
    ) {
        let Some(m) = &line.meta else { return };
        let d = &m.details;
        if d.deleted || self.preview_open() {
            return;
        }
        let op = reading::popup_menu(ui, id.with("attachment-menu"), area, Some(actions), |ui| {
            if let Some(file) = &d.file {
                if !file.expired()
                    && !self.downloads.has(d.id)
                    && reading::item(ui, Icon::Download, "Uložit jako…", false)
                {
                    self.saving = Some(d.id);
                    ui.close();
                }
                if reading::item(ui, Icon::Copy, "Kopírovat název", false) {
                    ui.ctx().copy_text(file.name.clone());
                    paste::feedback(ui.ctx());
                    ui.close();
                }
            } else if d.missing_image {
                if reading::item(ui, Icon::Download, "Znovu stáhnout", false) {
                    self.download = Some(d.id);
                    ui.close();
                }
            } else if let Some(bytes) = &m.image
                && reading::item(ui, Icon::Expand, "Zvětšit obrázek", false)
            {
                self.zoom = Some(bytes.clone());
                ui.close();
            }
        });
        match op {
            Some(reading::Command::React(glyph)) => self.reaction = Some((d.id, glyph)),
            Some(reading::Command::Action(icon)) => {
                message_actions::perform(icon, line, d.id, actions.editable, self)
            }
            None => (),
        }
    }
    pub(super) fn preview_open(&self) -> bool {
        self.modal_open() || self.has_attachment()
    }

    pub(super) fn modal_open(&self) -> bool {
        self.zoom.is_some() || self.emoji
    }

    pub(super) fn has_attachment(&self) -> bool {
        !self.pending.is_empty() || self.opening.is_some()
    }
    pub(super) fn sending_attachments(&self) -> bool {
        !self.outbox.is_empty()
    }
    pub(super) fn can_append(&self) -> bool {
        !self.modal_open() && self.opening.is_none() && !self.sending_attachments()
    }
    pub(super) fn discard_draft(&mut self) {
        self.reply = None;
        self.clear_pending();
    }
    fn clear_pending(&mut self) {
        self.opening = None;
        self.pending.clear();
        self.page = 0;
    }
    pub(super) fn cancel_files(&mut self) {
        self.clear_pending();
        self.outbox.clear();
        self.image_result = None;
        self.saving = None;
        self.file_caption = None;
        self.downloads.interrupt();
        if let Some(job) = self.upload_job.take() {
            job.cancel();
        }
    }
    pub(super) fn apply(&mut self, lines: &mut VecDeque<Line>, page: Result<Page, String>) {
        if let Ok(Page {
            direction: HistoryDirection::At((_, id)),
            ..
        }) = &page
        {
            self.jump = Some(*id);
        }
        self.history.apply(lines, page);
        self.cache.retain(|i| {
            lines.iter().any(|l| {
                l.meta
                    .as_ref()
                    .and_then(|m| m.image.as_ref())
                    .is_some_and(|b| Arc::ptr_eq(b, &i.bytes))
            })
        });
    }

    pub(super) fn open(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.stage(ctx, move |capacity| {
                prepare_many(paths, capacity, Selected::read)
            });
        }
    }
    fn stage(
        &mut self,
        ctx: &Context,
        read: impl FnOnce(usize) -> anyhow::Result<Vec<Selected>> + Send + 'static,
    ) {
        if !self.can_append() {
            return;
        }
        let capacity = files::MAX_ATTACHMENTS.saturating_sub(self.pending.len());
        let (tx, rx) = mpsc::channel();
        self.opening = Some(rx);
        self.focus = true;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(read(capacity));
            ctx.request_repaint();
        });
    }
    fn paint(&mut self, ui: &mut Ui, r: Rect, bytes: &Bytes, align_right: bool) -> Rect {
        ui.painter().rect_filled(r, radius(7), swatch().bg);
        if let Some(rx) = &self.decoding {
            match rx.try_recv() {
                Ok(mut decoded) => {
                    self.decoding = None;
                    // Avoid decoding the same two large animations every repaint.
                    if self.cache.len() >= 10 {
                        self.cache.pop_front();
                    }
                    while self.cache.iter().map(Rendered::memory).sum::<usize>() + decoded.memory()
                        > 48 * 1024 * 1024
                    {
                        let biggest = self
                            .cache
                            .iter_mut()
                            .chain(std::iter::once(&mut decoded))
                            .filter(|item| item.pic.as_ref().is_some_and(|p| p.frames.len() > 1))
                            .max_by_key(|item| item.memory());
                        if let Some(biggest) = biggest {
                            biggest.reduce_frames();
                        } else if self.cache.pop_front().is_none() {
                            break;
                        }
                    }
                    self.cache.push_back(decoded);
                }
                Err(mpsc::TryRecvError::Disconnected) => self.decoding = None,
                Err(_) => {}
            }
        }
        if let Some(i) = self.cache.iter().position(|v| Arc::ptr_eq(&v.bytes, bytes)) {
            let mut item = self.cache.remove(i).unwrap();
            // Align thumbnails with the caption once the decoder supplies
            // dimensions. The zoom viewer still centers the whole picture.
            let mut r = r;
            if swatch().fluent
                && self.zoom.is_none()
                && let Some(pic) = &item.pic
            {
                let [w, h] = pic.size;
                let fit = r.width().min(r.height() * w as f32 / h.max(1) as f32);
                if align_right {
                    r.min.x = r.right() - fit;
                } else {
                    r.max.x = r.left() + fit;
                }
            }
            let dest = item.paint(ui, r);
            self.cache.push_back(item);
            return dest;
        }
        if self.decoding.is_none() {
            let (tx, rx) = mpsc::channel();
            self.decoding = Some(rx);
            let data = bytes.clone();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let pic = picture::decode(&data).ok();
                let _ = tx.send(Rendered::new(data, pic));
                ctx.request_repaint();
            });
        }
        center(
            ui.painter(),
            r.center(),
            "Načítám obrázek…",
            14.,
            swatch().sub,
        );
        r
    }
    pub(super) fn thumbnail(
        &mut self,
        ui: &mut Ui,
        id: Id,
        r: Rect,
        bytes: &Bytes,
        align_right: bool,
    ) {
        if self.zoom.is_some() {
            return;
        }
        let dest = self.paint(ui, r, bytes, align_right);
        if ui
            .interact(dest, id, Sense::click())
            .on_hover_cursor(CursorIcon::ZoomIn)
            .on_hover_text("Zvětšit obrázek")
            .clicked()
        {
            self.zoom = Some(bytes.clone());
        }
    }
}

unsafe extern "C" {
    fn wr_pick_image(buf: *mut u16, len: u32) -> i32;
}
pub(super) fn choose() -> Option<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    // SAFETY: the dialog is synchronous and receives the writable capacity in UTF-16 units.
    if unsafe { wr_pick_image(buffer.as_mut_ptr(), buffer.len() as u32) } == 0 {
        return None;
    }
    let end = buffer.iter().position(|v| *v == 0)?;
    Some(std::ffi::OsString::from_wide(&buffer[..end]).into())
}
impl Line {
    pub(super) fn display_name<'a>(
        &'a self,
        names: &'a crate::net::archive::names::Names,
    ) -> &'a str {
        self.meta
            .as_ref()
            .and_then(|m| names.get(&m.key))
            .or_else(|| self.author.as_ref().map(|(_, signed)| signed.as_str()))
            .unwrap_or_default()
    }
}
impl From<Post> for Line {
    fn from(post: Post) -> Self {
        let Post {
            details,
            key,
            stamp,
            name,
            body,
            image,
            mine,
            historical,
        } = post;
        let id = details
            .sender
            .unwrap_or_else(|| Peer::from_be_bytes(key[..4].try_into().unwrap()));
        let (day, time) = bubbles::local_time(stamp);
        Line {
            entered: None,
            stamp,
            day,
            time,
            author: Some((id, name)),
            body,
            meta: Some(Meta {
                details,
                key,
                mine,
                historical,
                image,
            }),
        }
    }
}
impl BitWave {
    pub(super) fn released_images(&mut self, ids: Vec<crate::net::archive::Hash>) {
        for line in &mut self.chat {
            if let Some(meta) = &mut line.meta
                && ids.contains(&meta.details.id)
                && let Some(data) = meta.image.take()
            {
                meta.details.missing_image = true;
                self.media.cache.retain(|i| !Arc::ptr_eq(&i.bytes, &data));
                if self
                    .media
                    .zoom
                    .as_ref()
                    .is_some_and(|b| Arc::ptr_eq(b, &data))
                {
                    self.media.zoom = None;
                }
            }
        }
    }
    pub(super) fn flush_reads(&mut self, ctx: &Context) {
        let Some(history) = self.find.history.as_mut() else {
            return;
        };
        let reads = &mut history.reads;
        if let Some(delay) = reads.delay() {
            if delay.is_zero() {
                reads.flush();
                if let Some(next) = reads.delay() {
                    ctx.request_repaint_after(next);
                }
            } else {
                ctx.request_repaint_after(delay);
            }
        }
        if let Some(message) = &reads.error
            && self.error.is_empty()
        {
            self.error = message.clone();
        }
    }

    pub(super) fn resume_reading(&mut self, tag: crate::net::nearby::Tag) {
        if self.find.ephemeral {
            return;
        }
        let baseline = self
            .chat
            .iter()
            .rev()
            .find_map(history::cursor)
            .unwrap_or_else(|| (crate::net::archive::now(), [255; 32]));
        let reads = &mut self.find.saved().reads;
        let through = reads.begin(tag, baseline);
        self.read_room = Some((tag, through));
        self.media.unread = reads.first(tag);
        self.media.seek = self.media.unread;
        self.alerts.set_unread(reads.count(tag));
    }

    fn record_delivery(&mut self, post: &Post) {
        let Some((tag, baseline)) = self.read_room else {
            return;
        };
        let key = (post.stamp, post.details.id);
        // Keep the entry watermark fixed for this visit. Catch-up batches
        // can arrive newest first and a revision is not another delivery.
        if post.mine
            || (post.historical
                && !post.details.deleted
                && (!post.details.newly_synced || key <= baseline))
        {
            return;
        }
        let reads = &mut self.find.saved().reads;
        if !reads.receive(tag, key, post.details.deleted) {
            return;
        }
        self.alerts.set_unread(reads.count(tag));
        if post.details.deleted {
            if self.media.unread == Some(key) {
                self.media.unread = reads.first(tag);
            }
            if self.media.seek == Some(key) {
                self.media.seek = reads.first(tag);
            }
        } else if post.historical {
            self.media.unread = reads.first(tag);
            self.media.read_at = None;
        }
    }

    pub(super) fn reading_chat(&self) -> bool {
        self.media.at_end && self.chat_visible()
    }

    // Reading older pages can advance the cursor without reaching the end.
    pub(super) fn chat_visible(&self) -> bool {
        !self.room_dialog_open()
            && !self.hub.sidebar.drawer
            && !self.hub.sidebar.sections_expanded
            && !self.members_drawer
            && !self.hub.background
            && self.alerts.focused
            && !self.alerts.hidden
            && !self.expanded
            && !(self.watching() && self.view.viewer.members)
            && !self.view.fullscreen
    }
    pub(super) fn track_unread(&mut self, cursor: Cursor) {
        if !self.reading_chat() {
            if self.alerts.unread == 0 || self.media.unread.is_none_or(|first| cursor < first) {
                self.media.unread = Some(cursor);
            }
            self.media.read_at = None;
        }
    }
    pub(super) fn receive_post(&mut self, post: Post) {
        if post.mine && !post.historical {
            self.media.delivery.sending = None;
        }
        self.media.search.changed(&post);
        self.media.files.changed(&post);
        self.media.downloads.changed(&post);
        if post.historical || post.details.deleted {
            self.record_delivery(&post);
        }
        let Post {
            ref name,
            ref body,
            mine,
            historical,
            stamp,
            ..
        } = post;
        if post.details.deleted && self.media.reply == Some(post.details.id) {
            self.media.reply = None;
            self.error = "Původní zpráva byla smazána. Odpověď byla zrušena.".into();
        }
        if let Some(line) = self.chat.iter_mut().find(|line| {
            line.meta
                .as_ref()
                .is_some_and(|m| m.details.id == post.details.id)
        }) {
            self.media.online.changed(&post);
            let mut next = Line::from(post);
            if let (Some(old), Some(new)) = (&line.meta, &mut next.meta) {
                if self.media.moving
                    && !new.details.deleted
                    && (old.details.counts != new.details.counts
                        || old.details.extra != new.details.extra
                        || old.details.selected != new.details.selected)
                {
                    self.media.reaction_pulse = Some((new.details.id, Instant::now()));
                }
                new.historical = old.historical;
                if old.image == new.image {
                    new.image = old.image.clone();
                }
                if new.details.deleted
                    && let Some(data) = &old.image
                {
                    self.media.cache.retain(|i| !Arc::ptr_eq(&i.bytes, data));
                    if self
                        .media
                        .zoom
                        .as_ref()
                        .is_some_and(|b| Arc::ptr_eq(b, data))
                    {
                        self.media.zoom = None;
                    }
                }
            }
            next.author = line.author.take();
            *line = next;
            return;
        }
        if !mine && !historical {
            self.track_unread((stamp, post.details.id));
            let reply = post.details.reply.is_some_and(|id| {
                self.chat.iter().any(|line| {
                    line.meta
                        .as_ref()
                        .is_some_and(|m| m.mine && m.details.id == id)
                })
            });
            // A file name containing @everyone is not a mention in the chat.
            let excerpt = if !body.is_empty() {
                body.as_str()
            } else if post.details.file.is_some() {
                "Soubor ke stažení"
            } else {
                "Obrázek nebo GIF"
            };
            self.notify_post(name, excerpt, reply);
        }
        if !historical && !post.details.deleted {
            self.record_delivery(&post);
        }
        if self.media.history.newer {
            return;
        }
        if historical
            && self.session.is_some()
            && self.room.members.len() > 1
            && !crate::net::live_only(&self.ticket)
        {
            self.media.history.older = true;
        }
        let key = (stamp, post.details.id);
        let index = self
            .chat
            .iter()
            .position(|l| {
                l.meta
                    .as_ref()
                    .is_some_and(|m| (l.stamp, m.details.id) > key)
            })
            .unwrap_or(self.chat.len());
        let animate = self.effects.moving
            && !historical
            && !post.details.deleted
            && post.details.revision == 0
            && index == self.chat.len();
        let mut line = Line::from(post);
        line.entered = animate.then(Instant::now);
        self.chat.insert(index, line);
        self.media.history.trim(&mut self.chat, false);
    }
    pub(super) fn paste_available(&self) -> bool {
        self.chat_visible()
            && self.media.can_append()
            && !self.media_locked()
            && !crate::net::media_blocked()
    }

    fn accepts_attachment_shortcut(&self, ui: &Ui) -> bool {
        let draft = ui.make_persistent_id("Napiš zprávu…");
        ui.is_enabled()
            && self.paste_available()
            && self.room_shortcuts_enabled(ui.ctx())
            && ui.memory(|m| m.focused().is_none_or(|id| id == draft))
            // TextEdit handles text and rich selections with a text fallback.
            && ui.input(|i| {
                i.focused && !i.events.iter().any(|e| matches!(e, eframe::egui::Event::Paste(_)))
            })
    }

    pub(super) fn paste_shortcut(&mut self, ui: &Ui, sequence: u32) {
        if self.accepts_attachment_shortcut(ui) {
            self.media.stage(ui.ctx(), move |capacity| {
                clipboard::read(sequence, capacity)
            });
        }
    }

    pub(super) fn paste_from_menu(&mut self, ctx: &Context) {
        if self.paste_available() {
            let seq = clipboard::sequence();
            self.media
                .stage(ctx, move |capacity| clipboard::read(seq, capacity));
        }
    }

    pub(super) fn media_buttons(&mut self, ui: &mut Ui, composer: Rect) {
        let y = composer.center().y - 20.;
        let (attach, emoji) = if swatch().fluent {
            (
                rect(composer.left() + 3., y, 40., 40.),
                rect(composer.right() - 95., y, 40., 40.),
            )
        } else {
            let attach = rect(composer.right() - 146., y, 40., 40.);
            (attach, attach.translate(vec2(43., 0.)))
        };
        if icon_button(
            ui,
            attach,
            Icon::Plus,
            &if self.media.can_append() {
                format!(
                    "Přiložit obrázky, videa a soubory · až {} příloh po {}\nZe schránky vložíš přes Ctrl+V",
                    files::MAX_ATTACHMENTS,
                    files::size(files::LIMIT)
                )
            } else {
                "Počkej na dokončení přípravy nebo odesílání příloh.".to_owned()
            },
            swatch().card,
            swatch().sub,
        ) && self.media.can_append()
            && !self.media_locked()
        {
            match files::choose_many() {
                Ok(paths) if !crate::net::media_blocked() => self.media.open(ui.ctx(), paths),
                Err(e) => self.error = e.to_string(),
                _ => {}
            }
        }
        if icon_button(
            ui,
            emoji,
            Icon::Smile,
            if self.media.has_attachment() {
                "Přidat emoji do popisku"
            } else {
                "Emoji, GIFy, memy a samolepky"
            },
            swatch().card,
            swatch().sub,
        ) && !self.media.modal_open()
        {
            self.media.emoji_index = None;
            self.media.emoji = true;
        }
    }
    pub(super) fn drop_attachment(&mut self, ctx: &Context) {
        if self.room_dialog_open() || self.media_locked() {
            return;
        }
        let paths = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path.clone())
                .collect::<Option<Vec<_>>>()
        });
        let Some(paths) = paths else {
            self.error = "Přetáhni soubory z Průzkumníka.".into();
            return;
        };
        if paths.is_empty() || crate::net::media_blocked() {
            return;
        }
        if paths.iter().any(|p| crate::updates::is_package(p)) {
            if paths.len() > 1 {
                self.error = "Balíček aktualizace přetáhni samostatně.".into();
            }
        } else if self.media.can_append() {
            self.media.open(ctx, paths);
        } else {
            self.error = "Počkej na dokončení přípravy nebo odesílání příloh.".into();
        }
    }
    pub(super) fn media_dialogs(&mut self, ctx: &Context) {
        if let Some(rx) = &self.media.opening {
            match rx.try_recv() {
                Ok(Ok(items)) => {
                    self.media.page = if self.media.pending.is_empty() {
                        0
                    } else {
                        self.media.pending.len()
                    };
                    self.media.pending.extend(items);
                    self.media.opening = None;
                    ctx.request_repaint();
                }
                Ok(Err(e)) => {
                    self.error = format!("Přílohu nelze přidat. {e}");
                    self.media.opening = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.media.opening = None;
                    self.error = "Chyba při čtení přílohy.".into();
                }
                Err(_) => {}
            }
        }
        if self.media.emoji {
            self.emoji_dialog(ctx);
        } else if let Some(bytes) = self.media.zoom.clone() {
            let mut close = false;
            let modal = Self::dialog("image-zoom").show(ctx, |ui| {
                Self::dialog_style(ui);
                let (r, _) =
                    ui.allocate_exact_size(ctx.content_rect().size() * 0.78, Sense::hover());
                self.media.paint(ui, r, &bytes, false);
                close = ui.button("Zavřít").clicked();
            });
            if close || modal.should_close() {
                self.media.zoom = None;
            }
        }
    }
}

enum OfflineRequest {
    Page(HistoryDirection),
    Scan(Scan),
}
pub(super) struct Offline {
    tag: crate::net::nearby::Tag,
    title: String,
    lines: VecDeque<Line>,
    media: Panel,
    tx: mpsc::SyncSender<OfflineRequest>,
    rx: mpsc::Receiver<Result<(Page, crate::net::archive::names::Names), String>>,
    opening: bool,
    problem: Option<String>,
}
impl Offline {
    pub fn open(title: String, code: &str, tag: crate::net::nearby::Tag) -> anyhow::Result<Self> {
        let (tx, requests) = mpsc::sync_channel(1);
        let (results, rx) = mpsc::sync_channel(1);
        let code = code.to_owned();
        std::thread::Builder::new()
            .name("offline-history".into())
            .spawn(move || {
                let mut archive = match crate::net::archive::offline(&code) {
                    Ok(a) => a,
                    Err(e) => {
                        let _ = results.send(Err(format!("Historii nelze ověřit. {e}")));
                        return;
                    }
                };
                let initial = archive.first();
                if results.send(Ok((initial, archive.names()))).is_err() {
                    return;
                }
                while let Ok(request) = requests.recv() {
                    let dir = match request {
                        OfflineRequest::Page(dir) => dir,
                        OfflineRequest::Scan(scan) => {
                            let page = archive.page(scan.direction());
                            scan.complete(page);
                            continue;
                        }
                    };
                    if results
                        .send(
                            archive
                                .page(dir)
                                .map(|p| (p, archive.names()))
                                .map_err(|e| e.to_string()),
                        )
                        .is_err()
                    {
                        break;
                    }
                }
            })?;
        Ok(Self {
            tag,
            title,
            lines: VecDeque::new(),
            media: Panel::default(),
            tx,
            rx,
            opening: true,
            problem: None,
        })
    }
    pub fn show(
        &mut self,
        ctx: &Context,
        reads: &mut crate::net::history::Reads,
        remember: bool,
    ) -> bool {
        let mut close = false;
        if let Ok(result) = self.rx.try_recv() {
            if self.opening && remember {
                self.media.unread = reads.first(self.tag);
                self.media.seek = self.media.unread;
            }
            if self.opening
                && let Err(e) = &result
            {
                self.problem = Some(e.clone());
            }
            self.opening = false;
            let page = result.map(|(p, names)| {
                self.media.names = names;
                p
            });
            self.media.apply(&mut self.lines, page);
        }
        let modal = BitWave::dialog("local-chat").show(ctx, |ui| {
            BitWave::dialog_style(ui);
            let area = ctx.content_rect().size() * 0.76;
            ui.set_width(area.x);
            ui.horizontal(|ui| {
                ui.heading(&self.title);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = ui.button("Zavřít").clicked();
                    if ui.button("Připnuté").clicked() {
                        self.media.search.begin(true);
                    }
                    if ui.button("Hledat").clicked() {
                        self.media.search.begin(false);
                    }
                });
            });
            ui.colored_label(swatch().accent, "Místní historie  ·  pouze pro čtení");
            ui.separator();
            if let Some(bytes) = self.media.zoom.clone() {
                let (r, _) = ui.allocate_exact_size(vec2(area.x, area.y - 95.), Sense::hover());
                self.media.paint(ui, r, &bytes, false);
                if ui.button("Zpět na zprávy").clicked() {
                    self.media.zoom = None;
                }
            } else if self.opening {
                ui.spinner();
                ui.label("Ověřuji místní historii…");
                ctx.request_repaint_after(Duration::from_millis(50));
            } else if let Some(e) = &self.problem {
                ui.colored_label(ROSE, e);
            } else if self.lines.is_empty() {
                ui.label("Na tomto zařízení zatím nejsou uložené zprávy.");
            } else {
                let scroll = history::show(
                    ui,
                    area.x,
                    None,
                    &mut self.media,
                    &self.lines,
                    false,
                    area.y - 70.,
                );
                if remember
                    && !self.media.search.open
                    && ctx.input(|i| i.focused)
                    && let Some(last) = scroll.read_until
                {
                    reads.read_until(self.tag, last);
                    if scroll.end {
                        self.media.unread = None;
                    }
                }
                if let Some(dir) = scroll.request
                    && self.tx.try_send(OfflineRequest::Page(dir)).is_err()
                {
                    self.media
                        .apply(&mut self.lines, Err("Historii nelze načíst.".into()));
                }
            }
        });
        let searching = self.media.search.open;
        if !searching && ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::F)) {
            self.media.search.begin(false);
        }
        if let Some(target) = self.media.search.show(ctx, &self.media.names, |scan| {
            self.tx.try_send(OfflineRequest::Scan(scan)).is_ok()
        }) {
            self.media.zoom = None;
            self.media.seek = Some(target);
            ctx.request_repaint();
        }
        close || (!searching && modal.should_close())
    }
}

#[test]
fn restored_posts_are_silent_and_room_local() {
    let mut app = BitWave::default();
    let post = |stamp, historical| Post {
        details: crate::net::archive::Details {
            id: [stamp as u8; 32],
            ..Default::default()
        },
        key: [7; 32],
        stamp,
        name: "Eva".into(),
        mine: false,
        historical,
        body: String::new(),
        image: Some(Arc::new(picture::fixture(true))),
    };
    app.effects.frame(true);
    app.receive_post(post(12, true));
    app.receive_post(post(9, true));
    assert_eq!(app.chat.front().unwrap().stamp, 9);
    assert!(app.chat.iter().all(|l| l.entered.is_none()));
    assert_eq!(app.alerts.unread, 0);
    app.receive_post(post(13, false));
    assert!(app.chat.back().unwrap().entered.is_some());
    assert_eq!(app.alerts.unread, 1);
    assert_eq!(app.media.unread, Some((13, [13; 32])));
    app.receive_post(post(14, false));
    app.receive_post(post(13, true));
    assert_eq!(app.media.unread, Some((13, [13; 32])));
    assert_eq!(app.alerts.unread, 2);
    app.reset(String::new());
    assert!(app.chat.is_empty() && app.alerts.unread == 0 && app.media.unread.is_none());
    app.alerts.focused = true;
    app.media.at_end = true;
    app.receive_post(post(15, false));
    assert!(app.media.unread.is_none());
    app.media.search.begin(false);
    app.receive_post(post(16, false));
    assert_eq!(app.media.unread, Some((16, [16; 32])));
}

#[test]
fn saved_unread_counts_only_new_deliveries_and_survives_switches() {
    let post = |stamp: u8, synced: bool| Post {
        details: crate::net::archive::Details {
            id: [stamp; 32],
            newly_synced: synced,
            ..Default::default()
        },
        key: [5; 32],
        stamp: stamp.into(),
        name: "Jan".into(),
        mine: false,
        historical: true,
        body: "Test".into(),
        image: None,
    };
    let mut app = BitWave::default();
    let tag = [17; 16];
    app.receive_post(post(12, false));
    app.resume_reading(tag);
    app.receive_post(post(9, true));
    app.receive_post(post(15, false));
    assert_eq!(app.alerts.unread, 0);
    app.receive_post(post(14, true));
    app.receive_post(post(13, true));
    app.receive_post(post(14, true));
    let mut own = post(18, true);
    own.mine = true;
    app.receive_post(own);
    assert_eq!(app.alerts.unread, 2);
    let mut deleted = post(13, false);
    deleted.details.deleted = true;
    app.receive_post(deleted);
    assert_eq!(app.alerts.unread, 1);
    let mut live = post(19, false);
    live.historical = false;
    app.receive_post(live);
    assert_eq!(app.alerts.unread, 2);
    app.reset(String::new());
    app.find.ephemeral = true;
    app.resume_reading(tag);
    assert!(app.read_room.is_none() && app.alerts.unread == 0);
    app.find.ephemeral = false;
    app.resume_reading([18; 16]);
    assert!(app.media.unread.is_none());
    app.reset(String::new());
    app.resume_reading(tag);
    assert_eq!(app.alerts.unread, 2);
    assert_eq!(app.media.seek, Some((14, [14; 32])));
}
