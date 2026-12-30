//! Windows supplies the glyphs. The text and selection remain plain Unicode.
use eframe::egui::{text::LayoutJob, *};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use unicode_properties::UnicodeEmoji;
use unicode_segmentation::UnicodeSegmentation;

unsafe extern "C" {
    fn wr_emoji(text: *const u16, len: u32, bgra: *mut u8) -> i32;
    fn wr_emoji_panel() -> i32;
}
pub fn open() -> bool {
    // SAFETY: the bridge checks foreground ownership and sends only Win + period.
    unsafe { wr_emoji_panel() != 0 }
}
pub fn valid(g: &str) -> bool {
    if g.len() > 64 || g.graphemes(true).count() != 1 {
        return false;
    }
    let Some(c) = g.chars().next() else {
        return false;
    };
    c.is_emoji_char()
        && (!c.is_ascii() || g.ends_with('\u{20e3}'))
        && !g.contains('\u{fe0e}')
        && g.chars().all(|c| {
            c.is_emoji_char_or_emoji_component()
                || matches!(c, '\u{200d}' | '\u{fe0f}' | '\u{20e3}')
        })
}
fn render(text: &str) -> Option<ColorImage> {
    let wide: Vec<_> = text.encode_utf16().collect();
    let mut bgra = vec![0u8; 64 * 64 * 4];
    // SAFETY: the bridge synchronously reads len UTF-16 units and writes exactly 64x64 BGRA.
    if unsafe { wr_emoji(wide.as_ptr(), wide.len() as u32, bgra.as_mut_ptr()) } == 0 {
        return None;
    }
    let mut visible = false;
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
        visible |= px[3] != 0;
    }
    visible.then(|| ColorImage::from_rgba_premultiplied([64, 64], &bgra))
}
type Cache = Arc<Mutex<VecDeque<(String, Option<TextureHandle>)>>>;
fn texture(ctx: &Context, g: &str) -> Option<TextureHandle> {
    let cache: Cache = ctx.data_mut(|m| {
        m.get_temp_mut_or_default::<Cache>(Id::new("windows-emoji"))
            .clone()
    });
    let mut items = cache.lock().unwrap();
    if let Some((_, handle)) = items.iter().find(|(s, _)| s == g) {
        return handle.clone();
    }
    let result = render(g).map(|image| ctx.load_texture("emoji", image, TextureOptions::LINEAR));
    if items.len() >= 256 {
        items.pop_front();
    }
    items.push_back((g.to_owned(), result.clone()));
    result
}
pub fn paint(p: &Painter, center: Pos2, g: &str, size: f32) {
    let r = Rect::from_center_size(center, Vec2::splat(size * 1.25));
    if !r.intersects(p.clip_rect()) {
        return;
    }
    if let Some(tex) = texture(p.ctx(), g) {
        p.image(
            tex.id(),
            r,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        p.text(
            center,
            Align2::CENTER_CENTER,
            g,
            FontId::proportional(size),
            crate::design::swatch().text,
        );
    }
}
pub fn button(ui: &mut Ui, g: &str, selected: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(40., 40.), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let c = crate::design::swatch();
    let (fill, edge) = if selected {
        crate::design::controls::primary_colors(&response)
    } else {
        crate::design::controls::interaction(&response, c.field, Color32::TRANSPARENT)
    };
    crate::design::panel(ui.painter(), r, 7, fill, edge);
    crate::design::controls::reveal(ui.painter(), &response, r);
    paint(ui.painter(), r.center(), g, 25.);
    response.clicked()
}
pub fn layout(p: &Painter, text: &str, size: f32, color: Color32, width: f32) -> Arc<Galley> {
    let font = FontId::proportional(size);
    if text.is_ascii() {
        return p.layout(text.to_owned(), font, color, width);
    }
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    append(&mut job, text, TextFormat::simple(font, color));
    p.layout_job(job)
}

pub(crate) fn append(job: &mut LayoutJob, text: &str, normal: TextFormat) {
    if text.is_ascii() {
        job.append(text, 0., normal);
        return;
    }
    let size = normal.font_id.size;
    let mut last = 0;
    for (offset, g) in text.grapheme_indices(true) {
        if !valid(g) {
            continue;
        }
        if offset > last {
            job.append(&text[last..offset], 0., normal.clone());
        }
        let n = g.chars().next().unwrap().len_utf8();
        let hidden = TextFormat {
            line_height: Some(size * 1.28),
            ..TextFormat::simple(normal.font_id.clone(), Color32::TRANSPARENT)
        };
        job.append(&g[..n], 0., hidden.clone());
        if n < g.len() {
            let mut tail = hidden;
            tail.font_id.size = 1.;
            job.append(&g[n..], 0., tail);
        }
        last = offset + g.len();
    }
    if last < text.len() {
        job.append(&text[last..], 0., normal);
    }
}
pub fn overlay(p: &Painter, at: Pos2, galley: &Galley, size: f32) {
    if galley.text().is_ascii() {
        return;
    }
    let mut graphemes = galley.text().graphemes(true);
    let mut skip = 0;
    for row in &galley.rows {
        for glyph in &row.glyphs {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let Some(g) = graphemes.next() else { return };
            skip = g.chars().count() - 1;
            if valid(g) {
                let center = at
                    + vec2(
                        row.pos.x + glyph.pos.x + glyph.advance_width * 0.5,
                        row.pos.y + row.size.y * 0.5,
                    );
                paint(p, center, g, size);
            }
        }
        if row.ends_with_newline {
            graphemes.next();
        }
    }
}
/// Fit short, single-line previews without splitting a Windows emoji sequence.
pub fn ellipsize(p: &Painter, s: &str, size: f32, width: f32) -> String {
    let fits = |value: &str| {
        layout(p, value, size, Color32::WHITE, f32::INFINITY)
            .size()
            .x
            <= width
    };
    if fits(s) {
        return s.to_owned();
    }
    let ends = s.grapheme_indices(true).map(|(i, _)| i).collect::<Vec<_>>();
    let n = ends.partition_point(|&i| fits(&format!("{}…", &s[..i])));
    let prefix = s[..ends[n.saturating_sub(1)]].trim_end();
    let prefix = prefix.rsplit_once(' ').map_or(prefix, |(words, _)| {
        if words.len() > prefix.len() / 2 {
            words.trim_end()
        } else {
            prefix
        }
    });
    format!("{prefix}…")
}
pub fn inline(p: &Painter, x: f32, y: f32, s: &str, size: f32, color: Color32) {
    let galley = layout(p, s, size, color, f32::INFINITY);
    let at = pos2(x, y - galley.size().y * 0.5);
    p.galley(at, galley.clone(), color);
    overlay(p, at, &galley, size);
}
pub fn edit(
    ui: &mut Ui,
    value: &mut String,
    config: impl for<'a> FnOnce(TextEdit<'a>) -> TextEdit<'a>,
) -> Response {
    let mut layouter = |ui: &Ui, buf: &dyn TextBuffer, _: f32| {
        layout(
            ui.painter(),
            buf.as_str(),
            16.,
            crate::design::swatch().text,
            f32::INFINITY,
        )
    };
    let out = config(TextEdit::singleline(value))
        .font(FontId::proportional(16.))
        .layouter(&mut layouter)
        .show(ui);
    overlay(
        &ui.painter_at(out.text_clip_rect),
        out.galley_pos,
        &out.galley,
        16.,
    );
    out.response
}
#[test]
fn windows_color_and_clusters() {
    for s in ["👍🏽", "❤", "👩‍👩‍👦", "😀", "🔥", "1️⃣"] {
        assert!(valid(s), "{s}");
    }
    for s in ["x", "hello", "1", "😀👍", "\n", ""] {
        assert!(!valid(s));
    }
    let image = render("😀").unwrap();
    assert!(image.pixels.iter().any(|c| c.r().abs_diff(c.b()) > 60));
}

pub const QUICK: &str = "😀😄😂🤣😊😍😎🥳😉😅🤔😮😢😭😡😴👍👎👏🙌🙏👌💪👋❤💚💜🔥🎉🎮🚀⭐";
pub fn quick(s: &str) -> Option<u8> {
    let s = s.trim_end_matches('\u{fe0f}');
    QUICK
        .chars()
        .position(|ch| s.starts_with(ch) && s.len() == ch.len_utf8())
        .map(|i| i as u8)
}
