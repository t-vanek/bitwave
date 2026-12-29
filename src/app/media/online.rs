//! KLIPY references travel as signed text. A received message can never
//! initiate HTTP. Only an explicit user gesture starts a bounded worker.
use super::{klipy_store::Store, *};
use crate::klipy::{Client, Id as MediaId, Item, Kind, Page as Results};
use std::sync::atomic::{AtomicUsize, Ordering};

mod picker;

impl Kind {
    pub(in crate::app) fn label(self) -> &'static str {
        match self {
            Self::Gif => "GIF",
            Self::Meme => "Mem",
            Self::Sticker => "Samolepka",
        }
    }
}

impl MediaId {
    pub(crate) fn message(&self, caption: &str) -> String {
        let mut text = format!("KLIPY · {} · {}", self.kind.label(), self.slug);
        if !caption.trim().is_empty() {
            text.push('\n');
            text.push_str(caption);
        }
        text
    }

    fn parse(text: &str) -> Option<(Self, &str)> {
        let tail = text.strip_prefix("KLIPY · ")?;
        let (header, caption) = tail.split_once('\n').unwrap_or((tail, ""));
        let (kind, slug) = header.split_once(" · ")?;
        let kind = [Kind::Gif, Kind::Meme, Kind::Sticker]
            .into_iter()
            .find(|k| k.label() == kind)?;
        Some((Self::new(kind, slug)?, caption))
    }
}

impl Line {
    pub(in crate::app) fn klipy(&self) -> Option<(MediaId, &str)> {
        let meta = self.meta.as_ref()?;
        if meta.details.deleted
            || meta.details.missing_image
            || meta.image.is_some()
            || meta.details.file.is_some()
        {
            return None;
        }
        MediaId::parse(&self.body)
    }
}

impl Store {
    pub(super) fn api_key(&self) -> Result<&'static str, String> {
        if !self.enabled {
            return Err("KLIPY je vypnuté. Zapneš ho přes smajlík a Nastavení KLIPY.".into());
        }
        crate::klipy::app_key()
    }
}

// Bound outstanding calls even if someone changes tabs rapidly. Dropping a
// receiver discards its result and stops work after the current HTTP request.
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
struct Permit;
impl Drop for Permit {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

enum Load<T> {
    Pending(mpsc::Receiver<Result<T, String>>, Arc<()>),
    Done(T),
    Error(String),
}

impl<T: Send + 'static> Load<T> {
    fn start(
        ctx: &Context,
        work: impl FnOnce(&dyn Fn() -> bool) -> Result<T, String> + Send + 'static,
    ) -> Self {
        if ACTIVE
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
                (v < 5).then_some(v + 1)
            })
            .is_err()
        {
            return Self::Error("Dobíhají předchozí požadavky. Zkus to za chvíli.".into());
        }
        let permit = Permit;
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        let view = Arc::new(());
        let active = Arc::downgrade(&view);
        match std::thread::Builder::new()
            .name("klipy".into())
            .spawn(move || {
                let canceled = || active.strong_count() == 0 || crate::net::media_blocked();
                if canceled() {
                    return;
                }
                let result = work(&canceled);
                drop(permit);
                if tx.send(result).is_ok() {
                    ctx.request_repaint();
                }
            }) {
            Ok(_) => Self::Pending(rx, view),
            Err(_) => Self::Error("Nelze spustit načítání KLIPY.".into()),
        }
    }

    fn poll(&mut self) {
        if let Self::Pending(rx, _view) = self {
            *self = match rx.try_recv() {
                Ok(Ok(value)) => Self::Done(value),
                Ok(Err(message)) => Self::Error(message),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Self::Error("Načítání KLIPY selhalo.".into())
                }
                Err(mpsc::TryRecvError::Empty) => return,
            };
        }
    }
}

fn download(client: &Client, item: &Item, small: bool) -> Result<Rendered, String> {
    let data = client.media(item, small)?;
    let pic = picture::klipy(&data, small)
        .map_err(|_| "Obrázek KLIPY se nepodařilo zobrazit.".to_owned())?;
    // The compressed file serves no further purpose after decoding.
    Ok(Rendered::new(Arc::default(), Some(pic)))
}

struct Player {
    item: Item,
    image: Rendered,
    playback: Option<bool>,
}

impl Player {
    fn request(
        ctx: &Context,
        key: Result<&'static str, String>,
        id: MediaId,
        selected: Option<Item>,
    ) -> Load<Self> {
        let key = match key {
            Ok(k) => k,
            Err(e) => return Load::Error(e),
        };
        Load::start(ctx, move |canceled| {
            let client = Client::new(key)?;
            let item = match selected {
                Some(item) => item,
                None => client.item(&id)?,
            };
            if canceled() {
                return Err("Náhled byl zavřen.".into());
            }
            let image = download(&client, &item, false)?;
            Ok(Self {
                item,
                image,
                playback: None,
            })
        })
    }

    fn paint(&mut self, ui: &mut Ui, area: Rect, moving: bool) {
        ui.painter().rect_filled(area, radius(8), swatch().bg);
        let playing = self.playback.unwrap_or(moving) && ui.input(|i| i.focused);
        self.image.paint_playing(ui, area, playing);
        if self.image.pic.as_ref().is_some_and(|p| p.frames.len() > 1) {
            let w = area.width().min(84.);
            let play = rect(area.right() - w, area.bottom() - 29., w, 29.);
            if button(
                ui,
                play,
                if playing { "Pauza" } else { "Přehrát" },
                None,
                swatch().card,
                swatch().accent,
            ) {
                self.playback = Some(!playing);
                ui.ctx().request_repaint();
            }
        }
    }
}

struct OpenCard {
    post: crate::net::archive::Hash,
    id: MediaId,
    player: Load<Player>,
}

#[derive(Default)]
pub(super) struct Online {
    picker: Option<Box<picker::Picker>>,
    card: Option<Box<OpenCard>>,
    last: picker::Tab,
}

impl Online {
    pub(super) fn changed(&mut self, post: &Post) {
        if self.card.as_ref().is_some_and(|c| {
            c.post == post.details.id
                && (post.details.deleted
                    || MediaId::parse(&post.body).is_none_or(|(id, _)| id != c.id))
        }) {
            self.card = None;
        }
    }
}

impl Panel {
    pub(in crate::app) fn klipy_open(&self, post: crate::net::archive::Hash, id: &MediaId) -> bool {
        self.online
            .card
            .as_ref()
            .is_some_and(|c| c.post == post && c.id == *id)
    }

    pub(in crate::app) fn klipy_card(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        post: crate::net::archive::Hash,
        id: &MediaId,
    ) {
        if !self.klipy_open(post, id) {
            let label = if r.width() < 160. {
                format!("KLIPY · {}", id.kind.label())
            } else {
                format!("{} · Načíst z KLIPY", id.kind.label())
            };
            if button(ui, r, &label, None, swatch().field, swatch().accent) {
                let key = Store::load().and_then(|s| s.api_key());
                self.online.card = Some(Box::new(OpenCard {
                    post,
                    id: id.clone(),
                    player: Player::request(ui.ctx(), key, id.clone(), None),
                }));
                ui.ctx().request_repaint();
            }
            return;
        }
        let card = self.online.card.as_mut().unwrap();
        let main = r.with_max_y(r.bottom() - 32.);
        card.player.poll();
        let mut credit = "KLIPY".to_owned();
        match &mut card.player {
            Load::Done(p) => {
                p.paint(ui, main, self.moving);
                if !p.item.attribution.is_empty() {
                    credit.push_str(" · ");
                    credit.push_str(&p.item.attribution);
                }
            }
            Load::Pending(..) => {
                ui.put(main, Spinner::new());
            }
            Load::Error(e) => {
                ui.put(
                    main,
                    Label::new(RichText::new(e.as_str()).color(ROSE)).wrap(),
                );
            }
        }
        let close = rect(r.right() - 59., r.bottom() - 28., 59., 28.);
        let by = rect(r.left(), close.top(), (r.width() - 62.).max(0.), 28.);
        ui.put(
            by,
            Label::new(RichText::new(&credit).size(12.).color(swatch().sub)).truncate(),
        )
        .on_hover_text(credit);
        if button(ui, close, "Skrýt", None, swatch().field, swatch().accent) {
            self.online.card = None;
        }
    }
}
