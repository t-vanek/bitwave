//! The picker decodes the local file off the UI thread. Peers only send
//! normalized samples, never encoded files or external URLs.
use super::*;
use crate::{net::archive::names::Avatar, picture};
use std::{
    io::Read,
    sync::{Arc, mpsc},
};

pub(super) fn texture(ctx: &Context, bytes: &[u8]) -> Option<TextureHandle> {
    let rgba = picture::avatar_rgba(bytes)?;
    let image = ColorImage::from_rgba_unmultiplied([picture::AVATAR_SIDE; 2], &rgba);
    Some(ctx.load_texture("profil", image, TextureOptions::LINEAR))
}
pub(super) fn paint(ui: &Ui, at: Pos2, size: f32, handle: &TextureHandle) {
    let area = Rect::from_center_size(at, Vec2::splat(size));
    if crate::design::swatch().fluent {
        // Keep the square crop inside the disc of signed RGB samples.
        let uv = Rect::from_min_max(pos2(0.16, 0.16), pos2(0.84, 0.84));
        ui.painter()
            .add(epaint::RectShape::filled(area, 3, Color32::WHITE).with_texture(handle.id(), uv));
    } else {
        ui.painter().image(
            handle.id(),
            area,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    }
}

#[derive(Default)]
pub(super) struct Cache(VecDeque<(Arc<Avatar>, TextureHandle)>);
impl Cache {
    pub fn draw(&mut self, ui: &Ui, at: Pos2, size: f32, record: Option<&Arc<Avatar>>) -> bool {
        self.image(ui, at, size, record, false)
    }
    pub fn round(&mut self, ui: &Ui, at: Pos2, size: f32, record: Option<&Arc<Avatar>>) -> bool {
        self.image(ui, at, size, record, true)
    }
    fn image(
        &mut self,
        ui: &Ui,
        at: Pos2,
        size: f32,
        record: Option<&Arc<Avatar>>,
        round: bool,
    ) -> bool {
        let Some(record) = record.filter(|r| !r.pixels().is_empty()) else {
            return false;
        };
        if !ui.is_rect_visible(Rect::from_center_size(at, vec2(size, size))) {
            return true;
        }
        if let Some(i) = self.0.iter().position(|(r, _)| Arc::ptr_eq(r, record)) {
            let hit = self.0.remove(i).unwrap();
            self.0.push_front(hit);
        } else {
            let Some(handle) = texture(ui.ctx(), record.pixels()) else {
                return false;
            };
            self.0.retain(|(old, _)| old.author != record.author);
            self.0.push_front((record.clone(), handle));
            self.0.truncate(32);
        }
        if round {
            ui.painter().image(
                self.0[0].1.id(),
                Rect::from_center_size(at, Vec2::splat(size)),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        } else {
            paint(ui, at, size, &self.0[0].1);
        }
        true
    }
}
#[derive(Default)]
pub(super) struct Editor {
    pub change: Option<Vec<u8>>,
    pub(super) preview: Option<TextureHandle>,
    loading: Option<mpsc::Receiver<anyhow::Result<Vec<u8>>>>,
    error: String,
}
impl Editor {
    pub fn busy(&self) -> bool {
        self.loading.is_some()
    }
    fn open(&mut self, ctx: &Context, path: std::path::PathBuf) {
        let (tx, rx) = mpsc::channel();
        *self = Self {
            loading: Some(rx),
            ..Self::default()
        };
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let read = || -> anyhow::Result<Vec<u8>> {
                anyhow::ensure!(path.is_file(), "Vyber soubor PNG, JPEG nebo GIF.");
                let mut bytes = Vec::new();
                std::fs::File::open(path)?
                    .take(picture::LIMIT as u64 + 1)
                    .read_to_end(&mut bytes)?;
                picture::avatar(&bytes)
            };
            let _ = tx.send(read());
            ctx.request_repaint();
        });
    }
    pub(super) fn poll(&mut self, ctx: &Context) {
        let Some(rx) = &self.loading else {
            return;
        };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => self.error = "Načítání obrázku se přerušilo.".into(),
            Ok(Err(e)) => self.error = format!("Obrázek nelze použít. {e}"),
            Ok(Ok(bytes)) => {
                self.preview = texture(ctx, &bytes);
                self.change = Some(bytes);
            }
        }
        self.loading = None;
    }
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        cache: &mut Cache,
        current: Option<&Arc<Avatar>>,
        name: &str,
        id: Peer,
    ) {
        self.picker(
            ui,
            "Profilový obrázek v této místnosti",
            "Po uložení se změní i u dřívějších zpráv.",
            current.is_some_and(|r| !r.pixels().is_empty()),
            |ui, at, removed| {
                if removed || !cache.draw(ui, at, 60., current) {
                    avatar(ui.painter(), at, name, id);
                }
            },
        );
    }
    pub(super) fn picker(
        &mut self,
        ui: &mut Ui,
        title: &str,
        changed: &str,
        has_image: bool,
        draw: impl FnOnce(&Ui, Pos2, bool),
    ) {
        self.poll(ui.ctx());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(64., 64.), Sense::hover());
            let at = r.center();
            if let Some(handle) = &self.preview {
                paint(ui, at, 60., handle);
            } else {
                draw(ui, at, self.change.is_some());
            }
            ui.vertical(|ui| {
                ui.label(RichText::new(title).color(swatch().text));
                let present = self.change.as_ref().map_or(has_image, |b| !b.is_empty());
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !self.busy(),
                            controls::secondary(if present {
                                "Změnit obrázek…"
                            } else {
                                "Vybrat obrázek…"
                            }),
                        )
                        .clicked()
                        && let Some(path) = media::choose()
                    {
                        self.open(ui.ctx(), path);
                    }
                    if present
                        && ui
                            .add_enabled(!self.busy(), controls::secondary("Odebrat"))
                            .clicked()
                    {
                        self.change = Some(vec![]);
                        self.preview = None;
                        self.error.clear();
                    }
                });
                if self.busy() {
                    ui.label("Načítám obrázek…");
                } else if self.change.is_some() {
                    ui.colored_label(swatch().accent, changed);
                } else {
                    ui.small("PNG, JPEG nebo první snímek GIFu do 3 MiB. Výřez ze středu.");
                }
            });
        });
        if !self.error.is_empty() {
            ui.colored_label(ROSE, &self.error);
        }
        ui.add_space(6.);
    }
}

#[test]
fn avatar_picker_discards_previous_draft_on_bad_file() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("photo.png");
    let ctx = Context::default();
    let mut editor = Editor::default();
    let pick = |editor: &mut Editor| {
        editor.open(&ctx, file.clone());
        let start = std::time::Instant::now();
        while editor.busy() {
            assert!(start.elapsed().as_secs() < 5);
            std::thread::sleep(std::time::Duration::from_millis(5));
            editor.poll(&ctx);
        }
    };
    let picture = picture::fixture(false);
    std::fs::write(&file, &picture)?;
    pick(&mut editor);
    assert_eq!(editor.change, Some(picture::avatar(&picture)?));
    assert!(editor.preview.is_some() && editor.error.is_empty());
    std::fs::write(&file, b"broken")?;
    pick(&mut editor);
    assert!(editor.change.is_none() && editor.preview.is_none() && !editor.error.is_empty());
    Ok(())
}
