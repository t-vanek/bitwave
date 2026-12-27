use super::*;
use crate::{
    net::archive::{Cursor, Direction as HistoryDirection, Page, Post, Scan},
    picture::{self, Picture},
};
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
    pub moving: bool,
    pub look: personal::Look,
    pub(super) mentions: mentions::Picker,
    pub(super) roster: mentions::Roster,
    pub(super) names: crate::net::archive::names::Names,
    pub(super) portraits: portraits::Cache,
    pub(super) history: history::Window,
    pub(super) search: search::Search,
    pub(super) seek: Option<Cursor>,
    pub(super) highlight: Option<(crate::net::archive::Hash, Instant)>,
    pub(super) unread: Option<Cursor>,
    pub(super) read_at: Option<Instant>,
    pub(super) at_end: bool,
    pub(super) emoji: bool,
    pub(super) reply: Option<crate::net::archive::Hash>,
    pub(super) focus: bool,
    pub(super) system: bool,
    pub(super) jump: Option<crate::net::archive::Hash>,
    pub(super) menu: Option<message_actions::Menu>,
    pub(super) download: Option<crate::net::archive::Hash>,
    pub(super) reaction: Option<(crate::net::archive::Hash, String)>,
    preview: Option<Rendered>,
    zoom: Option<Bytes>,
    opening: Option<mpsc::Receiver<anyhow::Result<Rendered>>>,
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
        let Some(pic) = &mut self.pic else {
            center(ui.painter(), r.center(), "Obrázek nelze zobrazit", 14., SUB);
            return r;
        };
        let now = Instant::now();
        if self.texture.is_none() || (pic.frames.len() > 1 && now >= self.next) {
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
        if pic.frames.len() > 1 {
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
impl Panel {
    pub(super) fn pause_visuals(&mut self) {
        self.mentions = Default::default();
        self.roster = Default::default();
        self.read_at = None;
        self.cache.clear();
        self.portraits = Default::default();
        self.zoom = None;
        self.menu = None;
        self.reaction = None;
        self.emoji = false;
    }
    pub(super) fn preview_open(&self) -> bool {
        self.zoom.is_some() || self.preview.is_some() || self.emoji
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

    fn open(&mut self, ctx: &Context, path: PathBuf) {
        if self.opening.is_some() || self.preview.is_some() || self.zoom.is_some() {
            return;
        }
        self.emoji = false;
        let (tx, rx) = mpsc::channel();
        self.opening = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let read = || -> anyhow::Result<Rendered> {
                anyhow::ensure!(path.is_file(), "Vyber soubor PNG, JPEG nebo GIF.");
                let mut bytes = Vec::new();
                std::fs::File::open(path)?
                    .take(picture::LIMIT as u64 + 1)
                    .read_to_end(&mut bytes)?;
                let pic = picture::decode(&bytes)?;
                Ok(Rendered::new(Arc::new(bytes), Some(pic)))
            };
            let _ = tx.send(read());
            ctx.request_repaint();
        });
    }
    fn paint(&mut self, ui: &mut Ui, r: Rect, bytes: &Bytes) -> Rect {
        ui.painter().rect_filled(r, 7, BG);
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
        center(ui.painter(), r.center(), "Načítám obrázek…", 14., SUB);
        r
    }
    pub(super) fn thumbnail(&mut self, ui: &mut Ui, id: Id, r: Rect, bytes: &Bytes) {
        if self.zoom.is_some() {
            return;
        }
        let dest = self.paint(ui, r, bytes);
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
        !self.social.open
            && !self.hub.sidebar.drawer
            && !self.hub.background
            && self.find.rooms.next.is_none()
            && self.alerts.focused
            && !self.alerts.hidden
            && !self.expanded
            && !self.view.fullscreen
            && !self.confirm
            && self.preferences.tab.is_none()
            && !self.media.search.open
            && self.media.menu.is_none()
            && !self.media.preview_open()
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
        self.media.search.changed(&post);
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
            let mut next = Line::from(post);
            if let (Some(old), Some(new)) = (&line.meta, &mut next.meta) {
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
            self.notify_post(
                name,
                if body.is_empty() {
                    "Obrázek nebo GIF"
                } else {
                    body
                },
                reply,
            );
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
    pub(super) fn media_buttons(&mut self, ui: &mut Ui, x: f32, y: f32) {
        let photo = rect(x, y, 40., 40.);
        let emoji = photo.translate(vec2(43., 0.));
        if button(ui, photo, "", Some(Icon::Image), CARD, SUB)
            && let Some(path) = choose()
        {
            self.media.open(ui.ctx(), path);
        }
        if button(ui, emoji, "", Some(Icon::Smile), CARD, SUB) {
            self.media.emoji = true;
        }
        ui.interact(photo, ui.id().with("file-help"), Sense::hover())
            .on_hover_text("Přidat obrázek nebo GIF · do 3 MiB");
        ui.interact(emoji, ui.id().with("emoji-help"), Sense::hover())
            .on_hover_text("Emotikony");
    }
    pub(super) fn drop_attachment(&mut self, ctx: &Context) {
        if let Some(path) = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.as_ref())
                .find(|p| {
                    p.extension().is_some_and(|e| {
                        matches!(
                            e.to_string_lossy().to_ascii_lowercase().as_str(),
                            "png" | "jpg" | "jpeg" | "gif"
                        )
                    })
                })
                .cloned()
        }) {
            self.media.open(ctx, path);
        }
    }
    pub(super) fn media_dialogs(&mut self, ctx: &Context) {
        if let Some(rx) = &self.media.opening {
            match rx.try_recv() {
                Ok(Ok(item)) => {
                    self.media.preview = Some(item);
                    self.media.opening = None;
                }
                Ok(Err(e)) => {
                    self.error = format!("Obrázek nelze přidat. {e}");
                    self.media.opening = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.media.opening = None;
                    self.error = "Chyba při čtení obrázku.".into();
                }
                Err(_) => {}
            }
        }
        if self.media.emoji {
            let modal = Self::dialog("emoji").show(ctx, |ui| {
                Self::dialog_style(ui);
                settings_ui::heading(ui, "Emotikony");
                ui.spacing_mut().button_padding = vec2(4., 4.);
                for row in [
                    "😀😄😂🤣😊😍😎🥳",
                    "😉😅🤔😮😢😭😡😴",
                    "👍👎👏🙌🙏👌💪👋",
                    "❤💚💜🔥🎉🎮🚀⭐",
                ] {
                    ui.horizontal(|ui| {
                        for ch in row.chars() {
                            if crate::emoji::button(ui, &ch.to_string(), false) {
                                if self.draft.chars().count() < CHAT_LIMIT {
                                    self.draft.push(ch);
                                }
                                self.media.emoji = false;
                            }
                        }
                    });
                }
                ui.spacing_mut().button_padding = vec2(11., 7.);
                ui.horizontal(|ui| {
                    if ui.button("Zavřít").clicked() {
                        self.media.emoji = false;
                    }
                    if ui
                        .button(RichText::new("Emoji Windows   ·   Win + .").color(MINT))
                        .clicked()
                    {
                        self.media.emoji = false;
                        self.media.focus = true;
                        self.media.system = true;
                    }
                });
            });
            if modal.should_close() {
                self.media.emoji = false;
            }
        } else if let Some(item) = &mut self.media.preview {
            let mut send = false;
            let mut cancel = false;
            let modal=Self::dialog("image-preview").show(ctx,|ui|{
                Self::dialog_style(ui);
                ui.set_width(420.);
                ui.heading("Odeslat do společného chatu?");
                if let Some(id)=self.media.reply{ui.add(Label::new(message_actions::quote(&self.chat,id,&self.media.names)).truncate());}
                let (r,_)=ui.allocate_exact_size(vec2(420.,(ctx.content_rect().height()*0.43).min(300.)),Sense::hover());
                ui.painter().rect_filled(r,8,BG);
                item.paint(ui,r);
                ui.label(format!("{:.2} MiB · Originál může obsahovat polohu a další metadata. Uvidí ho i noví členové.",item.bytes.len() as f32/1048576.));
                crate::emoji::edit(ui,&mut self.draft,|e|e.desired_width(410.).hint_text("Popisek (volitelný)").char_limit(CHAT_LIMIT));
                ui.horizontal(|ui|{
                    cancel=ui.button("Zrušit").clicked();
                    send=ui.add(Button::new(RichText::new("Odeslat").color(INK)).fill(MINT)).clicked();
                });
            });
            if cancel || modal.should_close() {
                self.media.preview = None;
            } else if send {
                let msg = match self.media.reply {
                    Some(id) => Input::Change(crate::net::archive::Change::Reply(
                        id,
                        self.draft.clone(),
                        Some(item.bytes.clone()),
                    )),
                    None => Input::Image(self.draft.clone(), item.bytes.clone()),
                };
                if self
                    .session
                    .as_ref()
                    .is_some_and(|s| s.tx.try_send(msg).is_ok())
                {
                    self.media.reply = None;
                    self.draft.clear();
                    self.media.preview = None;
                } else {
                    self.error = "Obrázek se nepodařilo odeslat.".into();
                }
            }
        } else if let Some(bytes) = self.media.zoom.clone() {
            let mut close = false;
            let modal = Self::dialog("image-zoom").show(ctx, |ui| {
                Self::dialog_style(ui);
                let (r, _) =
                    ui.allocate_exact_size(ctx.content_rect().size() * 0.78, Sense::hover());
                self.media.paint(ui, r, &bytes);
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
            ui.colored_label(MINT, "Místní historie  ·  pouze pro čtení");
            ui.separator();
            if let Some(bytes) = self.media.zoom.clone() {
                let (r, _) = ui.allocate_exact_size(vec2(area.x, area.y - 95.), Sense::hover());
                self.media.paint(ui, r, &bytes);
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
