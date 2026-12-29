//! A pending attachment belongs to the draft, never to the message history.
use super::*;
use crate::files;
use std::{
    os::windows::ffi::OsStrExt,
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
};

pub(super) const HEIGHT: f32 = 78.;
const EDGE: usize = 192;

unsafe extern "C" {
    fn bw_file_thumbnail(
        path: *const u16,
        rgba: *mut u8,
        side: u32,
        width: *mut u32,
        height: *mut u32,
    ) -> i32;
}

fn shell_thumbnail(path: &Path) -> Option<ColorImage> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut rgba = vec![0u8; EDGE * EDGE * 4];
    let (mut width, mut height) = (0, 0);
    // SAFETY: the terminated path and the EDGE² pixel buffer remain alive throughout
    // the synchronous call. The bridge rejects bitmaps larger than either dimension.
    let ok = unsafe {
        bw_file_thumbnail(
            path.as_ptr(),
            rgba.as_mut_ptr(),
            EDGE as u32,
            &mut width,
            &mut height,
        )
    };
    let (w, h) = (width as usize, height as usize);
    if ok == 0 || !(1..=EDGE).contains(&w) || !(1..=EDGE).contains(&h) {
        return None;
    }
    Some(ColorImage::from_rgba_unmultiplied(
        [w, h],
        &rgba[..w * h * 4],
    ))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Image,
    Video,
    Document,
}

fn kind(path: &Path) -> Kind {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v" | "wmv" | "mpg" | "mpeg" | "m2ts"
        | "mts" | "3gp" | "flv" | "ts" => Kind::Video,
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "heif" | "heic" | "avif" | "tif"
        | "tiff" | "jfif" => Kind::Image,
        _ => Kind::Document,
    }
}

#[derive(Default)]
pub(super) enum Thumbnail {
    #[default]
    New,
    Waiting(mpsc::Receiver<Option<ColorImage>>),
    Ready(TextureHandle),
    Fallback,
}

impl Thumbnail {
    fn start(&mut self, ctx: &Context, path: &Path) {
        // Keep slow shell extensions from accumulating unbounded threads when
        // rapidly replacing a selection. Dropping the tile discards late results.
        static ACTIVE: AtomicUsize = AtomicUsize::new(0);
        if ACTIVE
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < 2).then_some(n + 1)
            })
            .is_err()
        {
            ctx.request_repaint_after(Duration::from_millis(250));
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let path = path.to_owned();
        if std::thread::Builder::new()
            .name("file-thumbnail".into())
            .spawn(move || {
                let frame = shell_thumbnail(&path);
                ACTIVE.fetch_sub(1, Ordering::Release);
                let _ = tx.send(frame);
                ctx.request_repaint();
            })
            .is_err()
        {
            ACTIVE.fetch_sub(1, Ordering::Release);
            *self = Self::Fallback;
        } else {
            *self = Self::Waiting(rx);
        }
    }

    fn paint(&mut self, ui: &Ui, r: Rect, path: &Path) {
        let kind = kind(path);
        if kind != Kind::Document && matches!(self, Self::New) {
            self.start(ui.ctx(), path);
        }
        if let Self::Waiting(rx) = self {
            match rx.try_recv() {
                Ok(Some(pixels)) => {
                    *self = Self::Ready(ui.ctx().load_texture(
                        "file-preview",
                        pixels,
                        TextureOptions::LINEAR,
                    ))
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => *self = Self::Fallback,
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        let p = ui.painter();
        if let Self::Ready(texture) = self {
            let size = texture.size_vec2();
            let scale = (r.width() / size.x).min(r.height() / size.y);
            let dest = Rect::from_center_size(r.center(), size * scale);
            p.image(
                texture.id(),
                dest,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        } else if kind == Kind::Image {
            icon(p, r.center(), Icon::Image, swatch().accent);
        } else if kind == Kind::Document {
            let at = r.center();
            let stroke = Stroke::new(1.6_f32, swatch().accent);
            let points = |pts: &[(f32, f32)]| {
                p.add(Shape::line(
                    pts.iter().map(|(x, y)| at + vec2(*x, *y)).collect(),
                    stroke,
                ));
            };
            points(&[
                (-12., 16.),
                (-12., -16.),
                (4., -16.),
                (12., -8.),
                (12., 16.),
                (-12., 16.),
            ]);
            points(&[(4., -16.), (4., -8.), (12., -8.)]);
            points(&[(-6., 0.), (6., 0.)]);
            points(&[(-6., 6.), (3., 6.)]);
        }
        if kind == Kind::Video {
            let at = r.center();
            p.circle_filled(at, 12., Color32::from_black_alpha(175));
            p.add(Shape::convex_polygon(
                vec![at + vec2(-3., -6.), at + vec2(6., 0.), at + vec2(-3., 6.)],
                Color32::WHITE,
                Stroke::NONE,
            ));
        }
    }
}

// The cursor is an item index, so resizing the chat never makes a page unreachable.
pub(super) fn strip(
    ui: &mut Ui,
    r: Rect,
    count: usize,
    first: &mut usize,
    mut draw: impl FnMut(&mut Ui, Rect, usize) -> bool,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let gap = 6.;
    let visible = |width: f32| (((width + gap) / (214. + gap)) as usize).clamp(1, count);
    let mut area = r;
    if visible(r.width()) < count {
        let c = swatch();
        let nav = r.with_max_x(r.left() + 42.);
        area = r.with_min_x(nav.right() + gap);
        let step = visible(area.width());
        let last = (count - 1) / step * step;
        *first = (*first / step * step).min(last);
        if button(
            ui,
            nav.with_max_y(nav.top() + 27.),
            "‹",
            None,
            c.field,
            c.text,
        ) {
            *first = if *first == 0 { last } else { *first - step };
        }
        if button(
            ui,
            nav.with_min_y(nav.bottom() - 27.),
            "›",
            None,
            c.field,
            c.text,
        ) {
            *first = if *first == last { 0 } else { *first + step };
        }
        let label = format!("{}/{}", *first / step + 1, count.div_ceil(step));
        center(ui.painter(), nav.center(), &label, 12., c.accent);
        ui.interact(nav, ui.id().with("attachment-pages"), Sense::hover())
            .on_hover_text(format!(
                "Celkem příloh: {count}. Šipkami můžeš procházet stránky."
            ));
    } else {
        *first = 0;
    }
    let n = visible(area.width());
    let width = (area.width() + gap) / n as f32 - gap;
    let mut remove = None;
    for i in *first..(*first + n).min(count) {
        let tile = rect(
            area.left() + (i - *first) as f32 * (width + gap),
            area.top(),
            width,
            area.height(),
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("pending-tile", i, count))
                .max_rect(tile),
        );
        child.set_clip_rect(tile.intersect(ui.clip_rect()));
        if draw(&mut child, tile, i) {
            remove = Some(i);
        }
    }
    remove
}

pub(super) fn card(ui: &mut Ui, r: Rect, name: &str, detail: &str, hint: &str) -> (Rect, bool) {
    let c = swatch();
    let p = ui.painter().clone();
    panel(&p, r, 8, c.card, c.border);
    let thumb = rect(
        r.left() + 7.,
        r.top() + 7.,
        if r.width() < 236. {
            (r.width() - 170.).clamp(32., 62.)
        } else if r.width() < 366. {
            62.
        } else {
            86.
        },
        r.height() - 14.,
    );
    p.rect_filled(thumb, 5, c.input);
    let x = thumb.right() + 10.;
    let right = r.right() - 40.;
    let title = rect(x, r.top() + 6., (right - x).max(1.), 20.);
    fit_text(&p, title, name, 14., c.text);
    fit_text(&p, title.translate(vec2(0., 20.)), detail, 12., c.sub);
    ui.interact(r, ui.id().with("attachment-hint"), Sense::hover())
        .on_hover_text(format!("{name}\n{hint}"));
    let remove = icon_button(
        ui,
        rect(r.right() - 36., r.top() + 4., 32., 32.),
        Icon::Close,
        "Odebrat přílohu",
        c.field,
        c.text,
    );
    (thumb, remove)
}

impl Thumbnail {
    pub(super) fn file(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        path: &Path,
        size: u64,
        lifetime: &mut files::Lifetime,
        hint: &str,
    ) -> bool {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Soubor");
        let (thumb, remove) = card(ui, r, name, &files::size(size), hint);
        self.paint(ui, thumb, path);
        let mut x = thumb.right() + 10.;
        if r.right() - x >= 225. {
            text(
                ui.painter(),
                x,
                r.bottom() - 18.,
                "Platnost",
                13.,
                swatch().sub,
            );
            x += 66.;
        }
        let selector = rect(x, r.bottom() - 32., 148., 28.);
        let mut row = ui.new_child(
            UiBuilder::new()
                .id_salt("pending-lifetime")
                .max_rect(selector),
        );
        lifetime.ui(&mut row);
        if r.right() - selector.right() > 154. {
            fit_text(
                ui.painter(),
                rect(
                    selector.right() + 8.,
                    selector.top(),
                    r.right() - selector.right() - 16.,
                    26.,
                ),
                if lifetime.original_only() {
                    "Pouze při tvém připojení"
                } else {
                    "Odešle se jako soubor"
                },
                12.,
                swatch().sub,
            );
        }
        remove
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_media_requests_shell_thumbnails() {
        for name in [
            "rozpočet.pdf",
            "projekt.zip",
            "video.mp4.exe",
            "bez přípony",
        ] {
            assert_eq!(kind(Path::new(name)), Kind::Document);
        }
        assert_eq!(kind(Path::new("Film.Mp4")), Kind::Video);
        assert_eq!(kind(Path::new("Snímek.WEBP")), Kind::Image);
    }

    #[test]
    fn windows_image_thumbnail_is_bounded_and_in_color() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("náhled.png");
        image::RgbaImage::from_pixel(800, 400, image::Rgba([245_u8, 86, 32, 255]))
            .save(&path)
            .unwrap();
        let thumb = shell_thumbnail(&path).expect("Windows image thumbnail");
        assert!(thumb.width() <= EDGE && thumb.height() <= EDGE);
        assert!(thumb.width() > thumb.height());
        let mid = thumb.pixels[thumb.pixels.len() / 2 + thumb.width() / 2];
        assert!(mid.r() > mid.b() && mid.a() == 255);
    }

    #[test]
    #[ignore = "Requires a local video fixture in BITWAVE_TEST_VIDEO"]
    fn windows_video_thumbnail_has_actual_pixels() {
        let path = std::path::PathBuf::from(std::env::var_os("BITWAVE_TEST_VIDEO").unwrap());
        assert_eq!(kind(&path), Kind::Video);
        let thumb = shell_thumbnail(&path).expect("Windows video thumbnail");
        assert!(thumb.width() <= EDGE && thumb.height() <= EDGE);
        assert!(thumb.pixels.iter().any(|pixel| *pixel != thumb.pixels[0]));
        println!("Video preview size {} x {}", thumb.width(), thumb.height());
    }
}
