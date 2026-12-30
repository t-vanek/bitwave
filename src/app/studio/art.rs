//! Decode only locally chosen images. Peers exchange bounded raster tiles.
use super::*;
use std::cell::RefCell;
use std::io::{Cursor, Read};
use std::sync::mpsc;
fn convert(bytes: &[u8], wide: bool) -> anyhow::Result<Art> {
    let pic = crate::picture::art_preview(bytes, false)?;
    let mut art = Art {
        frames: pic.frames.len().min(4) as u8,
        ..Default::default()
    };
    let [w, h] = art.size(wide);
    let [iw, ih] = pic.size;
    for i in 0..art.frames as usize {
        let frame = &pic.frames[i * pic.frames.len() / art.frames as usize];
        let im = image::RgbaImage::from_raw(iw as u32, ih as u32, frame.pixels.clone())
            .ok_or_else(|| anyhow::anyhow!("Chybná velikost."))?;
        let (cw, ch) = if iw * h > ih * w {
            ((ih * w / h).max(1), ih)
        } else {
            (iw, (iw * h / w).max(1))
        };
        let crop = image::imageops::crop_imm(
            &im,
            ((iw - cw) / 2) as u32,
            ((ih - ch) / 2) as u32,
            cw as u32,
            ch as u32,
        );
        let tile = image::imageops::resize(
            &*crop,
            w as u32,
            h as u32,
            image::imageops::FilterType::Triangle,
        );
        for p in tile.pixels() {
            let [r, g, b, a] = p.0;
            let v = if a < 96 {
                0
            } else {
                (((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3)).max(1)
            };
            art.data.extend_from_slice(&v.to_le_bytes());
        }
    }
    Ok(art)
}
fn rgba(a: &Art, wide: bool, index: usize) -> Vec<u8> {
    let [w, h] = a.size(wide);
    let mut buf = Vec::with_capacity(w * h * 4);
    for pair in a
        .data
        .as_chunks::<2>()
        .0
        .iter()
        .skip(w * h * index)
        .take(w * h)
    {
        let n = u16::from_le_bytes([pair[0], pair[1]]);
        buf.extend_from_slice(&[
            ((n >> 11) * 255 / 31) as u8,
            (((n >> 5) & 63) * 255 / 63) as u8,
            ((n & 31) * 255 / 31) as u8,
            if n == 0 { 0 } else { 255 },
        ]);
    }
    buf
}
pub(super) fn sticker(a: &Art) -> anyhow::Result<Vec<u8>> {
    let [w, h] = a.size(false);
    let mut data = Cursor::new(Vec::new());
    let img = image::RgbaImage::from_raw(w as u32, h as u32, rgba(a, false, 0))
        .ok_or_else(|| anyhow::anyhow!("Chybí obrázek."))?;
    img.write_to(&mut data, image::ImageFormat::Png)?;
    Ok(data.into_inner())
}

#[derive(Default)]
pub(in crate::app) struct Cache(RefCell<VecDeque<(Id, TextureHandle)>>);
impl Cache {
    pub(in crate::app) fn draw(
        &self,
        ui: &Ui,
        r: Rect,
        a: &Art,
        wide: bool,
        moving: bool,
        alpha: u8,
    ) -> bool {
        if a.frames == 0 || !ui.is_rect_visible(r) {
            return false;
        }
        let frame = if a.frames > 1 {
            let time = motion::elapsed(
                ui,
                ui.id().with(("room-art", &a.data, wide)),
                r,
                moving,
                200,
            );
            (time * 5.) as usize % a.frames as usize
        } else {
            0
        };
        let id = Id::new((&a.data, wide, frame));
        let mut cache = self.0.borrow_mut();
        let texture = if let Some((_, t)) = cache.iter().find(|x| x.0 == id) {
            t.id()
        } else {
            let image = ColorImage::from_rgba_unmultiplied(a.size(wide), &rgba(a, wide, frame));
            let handle = ui
                .ctx()
                .load_texture("room-design", image, TextureOptions::LINEAR);
            let texture = handle.id();
            cache.push_front((id, handle));
            cache.truncate(32);
            texture
        };
        let ratio = if wide { 4. } else { 1. };
        let factor = r.width() / r.height() / ratio;
        let size = vec2(factor.min(1.), (1. / factor).min(1.));
        ui.painter().image(
            texture,
            r,
            Rect::from_center_size(pos2(0.5, 0.5), size),
            Color32::from_white_alpha(alpha),
        );
        true
    }
}
#[derive(Default)]
pub(super) struct Loader {
    loading: Option<(String, mpsc::Receiver<anyhow::Result<Art>>)>,
    pub error: String,
}
impl Loader {
    pub fn busy(&self) -> bool {
        self.loading.is_some()
    }
    pub fn picker(&mut self, ui: &mut Ui, a: &mut Art, label: &str, wide: bool) {
        if let Some((name, rx)) = &self.loading
            && name == label
        {
            match rx.try_recv() {
                Ok(result) => {
                    match result {
                        Ok(tile) => *a = tile,
                        Err(e) => self.error = e.to_string(),
                    }
                    self.loading = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.loading = None;
                    self.error = "Čtení se přerušilo.".into();
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    return;
                }
            }
        }
        ui.push_id(label, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!self.busy(), controls::secondary(label))
                    .clicked()
                    && let Some(path) = media::choose()
                {
                    let (tx, rx) = mpsc::channel();
                    self.error.clear();
                    self.loading = Some((label.into(), rx));
                    let ctx = ui.ctx().clone();
                    std::thread::spawn(move || {
                        let read = || -> anyhow::Result<Art> {
                            anyhow::ensure!(path.is_file(), "Vyber obrázek do 3 MiB.");
                            let mut bytes = Vec::new();
                            std::fs::File::open(path)?
                                .take(crate::picture::LIMIT as u64 + 1)
                                .read_to_end(&mut bytes)?;
                            convert(&bytes, wide)
                        };
                        let _ = tx.send(read());
                        ctx.request_repaint();
                    });
                }
                if a.frames != 0 && ui.action_button("Odebrat").clicked() {
                    *a = Art::default();
                }
            });
            if label != "Ikona místnosti…" {
                settings_ui::hint(
                    ui,
                    "PNG, JPEG, GIF nebo WebP do 3 MiB. Ořez na střed, nejvýše 4 snímky.",
                );
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_raster_roundtrip_and_bounds() {
        for gif in [false, true] {
            let bytes = crate::picture::fixture(gif);
            for wide in [false, true] {
                let a = convert(&bytes, wide).unwrap();
                assert!(a.data.len() <= 41472 && a.frames > 0);
                if !wide {
                    assert!(crate::picture::decode(&sticker(&a).unwrap()).is_ok());
                }
            }
        }
        assert!(convert(&[], true).is_err());
    }
}
