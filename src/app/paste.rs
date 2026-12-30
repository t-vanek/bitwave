//! Windows clipboard bridge. Open only during an explicit copy/paste action.
use super::{import, rich, *};
use pulldown_cmark::{Event as E, Tag, TagEnd as End};
use windows_sys::Win32::System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT};

struct Clipboard;
impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: this guard exists only for a successful OpenClipboard.
        unsafe {
            CloseClipboard();
        }
    }
}
impl Clipboard {
    fn bytes(&self, kind: u32) -> Option<Vec<u8>> {
        // SAFETY: the OS owns this handle until CloseClipboard. Copy only the
        // bounded allocation while it is locked. No clipboard pointer escapes.
        unsafe {
            if kind == 0 || IsClipboardFormatAvailable(kind) == 0 {
                return None;
            }
            let h = GetClipboardData(kind);
            if h.is_null() {
                return None;
            }
            let n = GlobalSize(h);
            if !(1..=512 * 1024).contains(&n) {
                return None;
            }
            let data = GlobalLock(h).cast::<u8>();
            if data.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(data, n).to_vec();
            GlobalUnlock(h);
            Some(bytes)
        }
    }
    fn text(&self, fmt: *const u16) -> Option<String> {
        // SAFETY: callers supply static NUL-terminated format names.
        let mut bytes = self.bytes(unsafe { RegisterClipboardFormatW(fmt) })?;
        bytes.truncate(bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len()));
        String::from_utf8(bytes).ok().filter(|s| !s.is_empty())
    }
}

pub(super) fn sequence() -> u32 {
    // SAFETY: this reads a scalar clipboard version, no data is dereferenced.
    unsafe { GetClipboardSequenceNumber() }
}

pub(super) fn decode_unicode_text(data: &[u8]) -> Option<String> {
    let units: Vec<_> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| u16::from_le_bytes(pair))
        .take_while(|&unit| unit != 0)
        .collect();
    String::from_utf16(&units).ok()
}

pub(super) fn current(seq: u32) -> Option<String> {
    // SAFETY: read-only access for a user-initiated format selection.
    if seq == 0
        || crate::net::media_blocked()
        || unsafe { OpenClipboard(std::ptr::null_mut()) } == 0
    {
        return None;
    }
    let clip = Clipboard;
    if sequence() != seq {
        return None;
    }
    decode_unicode_text(&clip.bytes(CF_UNICODETEXT.into())?)
}

fn imported(plain: &str, opts: rich::Options) -> Option<String> {
    if cfg!(test) || crate::net::media_blocked() {
        return None;
    }
    // SAFETY: read-only, scoped clipboard lock. Bind every format to the
    // Unicode event, so a change of clipboard cannot replace a pending paste.
    if unsafe { OpenClipboard(std::ptr::null_mut()) } == 0 {
        return None;
    }
    let clip = Clipboard;
    let text = decode_unicode_text(&clip.bytes(CF_UNICODETEXT.into())?)?;
    if normalize(&text, opts.indent) != plain {
        return None;
    }
    if let Some(md) = clip.text(windows_sys::w!("BitWave.Markdown.1")) {
        return Some(md);
    }
    let html = clip.text(windows_sys::w!("HTML Format"));
    let rtf = clip.text(windows_sys::w!("Rich Text Format"));
    drop(clip);
    let converted = html.and_then(|s| {
        // Editors frequently export a span per token. In that case the
        // Unicode source preserves the code's indentation more faithfully.
        if opts.code
            && plain.contains('\n')
            && !import::language(plain).is_empty()
            && !s.contains("<pre")
        {
            return None;
        }
        let lower = s.to_ascii_lowercase();
        if ![
            "<b>",
            "<i>",
            "<s>",
            "<b ",
            "<i ",
            "<del",
            "<strong",
            "<em",
            "<blockquote",
            "<a ",
            "<ol",
            "<ul",
            "<li",
            "<h1",
            "<h2",
            "<h3",
            "<h4",
            "<h5",
            "<h6",
            "<table",
            "<pre",
            "<code",
            "font-weight",
            "font-style",
            "line-through",
        ]
        .iter()
        .any(|tag| lower.contains(tag))
        {
            return None;
        }
        import::html(&s, opts.tables)
    });
    converted
        .or_else(|| rtf.and_then(|s| import::rtf(&s, plain)))
        .filter(|md| !md.is_empty() && md != plain)
}

pub(super) fn normalize(raw: &str, indent: bool) -> String {
    let s = raw.replace("\r\n", "\n").replace('\r', "\n");
    if indent {
        s
    } else {
        s.split('\n').map(str::trim).collect::<Vec<_>>().join("\n")
    }
}
pub(super) fn formatted(text: &str, opts: rich::Options) -> String {
    let plain = normalize(text, opts.indent);
    if !opts.preserve || !opts.markdown {
        return plain;
    }
    if let Some(s) = imported(&plain, opts) {
        return normalize(&s, opts.indent);
    }
    if opts.code && plain.contains('\n') {
        let lang = import::language(&plain);
        if !lang.is_empty() {
            return import::fence(&plain, lang);
        }
    }
    if opts.tables
        && let Some(s) = import::grid(&plain)
    {
        return s;
    }
    plain
}

fn fragment(html: &str) -> String {
    const START: &str = "<html><body><!--StartFragment-->";
    const END: &str = "<!--EndFragment--></body></html>";
    let header = |a: usize, b: usize, c: usize, d: usize| {
        format!(
            "Version:1.0\r\nStartHTML:{a:010}\r\nEndHTML:{b:010}\r\nStartFragment:{c:010}\r\nEndFragment:{d:010}\r\n"
        )
    };
    let a = header(0, 0, 0, 0).len();
    let c = a + START.len();
    let d = c + html.len();
    format!("{}{START}{html}{END}", header(a, d + END.len(), c, d))
}

pub(super) fn export(source: &str, markdown: bool) -> (String, String) {
    if !markdown || !rich::styled(source) {
        let s = source
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        return (
            source.into(),
            format!("<div style=\"white-space:pre-wrap\">{s}</div>"),
        );
    }
    let mut html = String::new();
    let mut plain = String::new();
    let mut lists = Vec::new();
    let mut allow_link = false;
    let mut in_table = false;
    let events = rich::parse(source).filter_map(|ev| {
        let mut newline = |n: usize| {
            if !plain.is_empty() {
                for _ in plain.chars().rev().take_while(|c| *c == '\n').count()..n {
                    plain.push('\n');
                }
            }
        };
        match &ev {
            E::Start(Tag::Image { .. }) | E::End(End::Image) => return None,
            E::Start(Tag::Link { dest_url, .. }) => {
                allow_link = import::safe_url(dest_url);
                if !allow_link {
                    return None;
                }
            }
            E::End(End::Link) if !allow_link => return None,
            E::Html(v) | E::InlineHtml(v) => {
                plain.push_str(v);
                return Some(E::Text(v.clone()));
            }
            E::Text(v) | E::Code(v) => plain.push_str(v),
            E::Start(Tag::List(n)) => lists.push(*n),
            E::End(End::List(_)) => {
                lists.pop();
            }
            E::Start(Tag::Item) => {
                newline(1);
                if let Some(Some(n)) = lists.last_mut() {
                    plain.push_str(&format!("{n}. "));
                    *n = n.saturating_add(1)
                } else {
                    plain.push_str("- ")
                }
            }
            E::Start(Tag::Paragraph | Tag::Heading { .. }) if lists.is_empty() => newline(2),
            E::Start(Tag::Table(_)) => {
                newline(2);
                in_table = true
            }
            E::End(End::Table) => in_table = false,
            E::End(End::TableHead | End::TableRow) => {
                if plain.ends_with('\t') {
                    plain.pop();
                }
                plain.push('\n')
            }
            E::End(End::TableCell) if in_table => plain.push('\t'),
            E::Start(Tag::CodeBlock(_)) => newline(2),
            E::SoftBreak | E::HardBreak => {
                plain.push('\n');
                return Some(E::HardBreak);
            }
            E::Rule => plain.push_str("\n---\n"),
            _ => {}
        }
        Some(ev)
    });
    pulldown_cmark::html::push_html(&mut html, events);
    if plain.is_empty() {
        plain = source.to_owned()
    }
    (
        plain,
        format!("<div style=\"white-space:pre-wrap\">{html}</div>"),
    )
}

pub(super) fn feedback(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(Id::new("clipboard-ok"), Instant::now()));
    ctx.request_repaint();
}
pub(super) fn show_feedback(ctx: &Context) {
    let key = Id::new("clipboard-ok");
    if let Some(t) = ctx.data(|d| d.get_temp::<Instant>(key)) {
        if let Some(left) = Duration::from_millis(1350).checked_sub(t.elapsed()) {
            let at = ctx.content_rect().center_bottom() - vec2(0., 102.);
            let p = ctx.layer_painter(LayerId::new(Order::Tooltip, key));
            p.rect_filled(
                Rect::from_center_size(at, vec2(162., 34.)),
                8,
                swatch().action,
            );
            icon(&p, at - vec2(57., 0.), Icon::Check, swatch().accent);
            center(&p, at + vec2(10., 0.), "Zkopírováno", 14., swatch().text);
            ctx.request_repaint_after(left);
        } else {
            ctx.data_mut(|d| d.remove::<Instant>(key));
        }
    }
}
pub(super) fn copy(ctx: &Context, source: &str, markdown: bool) {
    copy_fragment(ctx, source, markdown, None)
}
pub(super) fn copy_fragment(ctx: &Context, source: &str, markdown: bool, plain: Option<&str>) {
    if source.is_empty() || crate::net::media_blocked() {
        return;
    }
    feedback(ctx);
    let (rendered, html) = export(source, markdown);
    let text = plain.map_or(rendered, str::to_owned);
    #[cfg(test)]
    if ctx.data(|d| d.get_temp::<bool>(Id::new("mock-clipboard")) == Some(true)) {
        ctx.data_mut(|d| d.insert_temp(Id::new("test-copy"), (text, html, source.to_owned())));
        return;
    }
    let units: Vec<u16> = text
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut data = fragment(&html);
    data.push('\0');
    let mut raw = source.to_owned();
    raw.push('\0');
    unsafe extern "C" {
        fn bw_copy_message(
            text: *const u16,
            units: u32,
            html: *const u8,
            bytes: u32,
            source: *const u8,
            length: u32,
        ) -> i32;
    }
    // SAFETY: all three buffers are NUL-terminated and live for this call.
    if unsafe {
        bw_copy_message(
            units.as_ptr(),
            units.len() as u32,
            data.as_ptr(),
            data.len() as u32,
            raw.as_ptr(),
            raw.len() as u32,
        )
    } == 0
    {
        ctx.copy_text(text);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipboard_unicode_stops_at_nul_and_rejects_unpaired_surrogates() {
        let bytes: Vec<_> = "Žluťoučký 🐎\0další data"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode_unicode_text(&bytes).as_deref(), Some("Žluťoučký 🐎"));
        assert_eq!(decode_unicode_text(&[0x00, 0xd8, 0, 0]), None);
        assert_eq!(decode_unicode_text(&[b'A', 0, 0xff]).as_deref(), Some("A"));
    }

    #[test]
    fn html_clipboard_uses_utf8_offsets_and_inert_html() {
        let src = "**Ahoj č😀**\n\n[bad](javascript:x) ![img](https://a) <script>hi</script>";
        let (text, html) = export(src, true);
        assert!(
            text.contains("Ahoj č😀")
                && html.contains("<strong>")
                && !html.contains("<script")
                && !html.contains("<img")
                && !html.contains("javascript:")
        );
        let data = fragment(&html);
        let offsets: Vec<usize> = data
            .lines()
            .skip(1)
            .take(4)
            .map(|l| l.split_once(':').unwrap().1.parse().unwrap())
            .collect();
        assert_eq!(&data[offsets[2]..offsets[3]], html);
        assert_eq!(offsets[1], data.len());
        assert!(import::html(&data, true).unwrap().contains("**Ahoj č😀**"))
    }
    #[test]
    fn source_agnostic_paste() {
        let mut opts = rich::Options::default();
        assert!(formatted("a\tb\r\n1\t2", opts).contains("---"));
        assert!(formatted("fn main() {\n    run();\n}", opts).starts_with("```rust"));
        opts.preserve = false;
        assert_eq!(formatted("\t A  \r\n\r\nB\n", opts), "\t A  \n\nB\n");
    }
}
