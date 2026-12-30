//! Clipboard contents are read only for an explicit paste into the active chat.
//! Copy the data under the Windows clipboard lock, then decode off the UI thread.
use super::{Rendered, Selected, giphy, picture};
use anyhow::{Result, bail, ensure};
use eframe::egui::{Context, Event};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Component, PathBuf, Prefix},
    sync::Arc,
};
use windows_sys::Win32::{
    Storage::FileSystem::GetDriveTypeW,
    System::{
        DataExchange::{
            CloseClipboard, GetClipboardData, GetClipboardSequenceNumber,
            IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
        },
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        Ole::{CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT},
        WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE},
    },
    UI::Shell::DragQueryFileW,
};

pub(in crate::app) fn take_shortcut() -> Option<u32> {
    unsafe extern "C" {
        fn bw_take_paste() -> u32;
    }
    // SAFETY: consumed once at the beginning of each main-window update.
    let seq = unsafe { bw_take_paste() };
    (seq != 0).then_some(seq)
}

pub(in crate::app) fn sequence() -> u32 {
    // SAFETY: no pointers, just a version token for a user-initiated read.
    unsafe { GetClipboardSequenceNumber() }
}

enum Content {
    File(PathBuf),
    Png(Vec<u8>),
    Dib(Vec<u8>),
    Encoded(Vec<u8>),
    Giphy(giphy::Gif),
}

struct Open;
impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: constructed only on this thread after OpenClipboard succeeds.
        unsafe { CloseClipboard() };
    }
}

// SAFETY: the caller keeps the HDROP handle valid for the duration of this call.
unsafe fn file_paths(drop: windows_sys::Win32::UI::Shell::HDROP) -> Result<Vec<PathBuf>> {
    // SAFETY: the shell API accepts a null buffer for lengths and counts.
    // The final buffer includes the trailing UTF-16 NUL.
    unsafe {
        ensure!(!drop.is_null(), "Soubor se nepodařilo načíst ze schránky.");
        let count = DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0);
        ensure!(
            (1..=crate::files::MAX_ATTACHMENTS as u32).contains(&count),
            "Vyber 1 až {} příloh.",
            crate::files::MAX_ATTACHMENTS
        );
        (0..count)
            .map(|index| {
                let len = DragQueryFileW(drop, index, std::ptr::null_mut(), 0);
                ensure!((1..32768).contains(&len), "Neplatná cesta k souboru.");
                let mut path = vec![0u16; len as usize + 1];
                ensure!(
                    DragQueryFileW(drop, index, path.as_mut_ptr(), len + 1) == len,
                    "Neúplná cesta k souboru."
                );
                Ok(OsString::from_wide(&path[..len as usize]).into())
            })
            .collect()
    }
}

// SAFETY: invoked while the clipboard remains open. All data is copied
// before closing it. No HGLOBAL or borrowed pointer crosses the thread boundary.
unsafe fn block(kind: u32, limit: usize) -> Option<Vec<u8>> {
    unsafe {
        if kind == 0 || IsClipboardFormatAvailable(kind) == 0 {
            return None;
        }
        let handle = GetClipboardData(kind);
        if handle.is_null() {
            return None;
        }
        let size = GlobalSize(handle);
        if !(1..=limit).contains(&size) {
            return None;
        }
        let data = GlobalLock(handle).cast::<u8>();
        if data.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(data, size).to_vec();
        GlobalUnlock(handle);
        Some(bytes)
    }
}

fn formats() -> &'static [u32; 7] {
    static FORMATS: std::sync::OnceLock<[u32; 7]> = std::sync::OnceLock::new();
    // SAFETY: each name is a static, terminated UTF-16 literal.
    FORMATS.get_or_init(|| unsafe {
        [
            RegisterClipboardFormatW(windows_sys::w!("GIF")),
            RegisterClipboardFormatW(windows_sys::w!("image/gif")),
            RegisterClipboardFormatW(windows_sys::w!("image/webp")),
            RegisterClipboardFormatW(windows_sys::w!("PNG")),
            RegisterClipboardFormatW(windows_sys::w!("image/png")),
            RegisterClipboardFormatW(windows_sys::w!("JFIF")),
            RegisterClipboardFormatW(windows_sys::w!("image/jpeg")),
        ]
    })
}

fn media_fallback(text: &str, native: bool) -> bool {
    let text = text.trim();
    giphy::parse(text).is_some()
        || (native
            && (text.is_empty()
                || (!text.contains(char::is_whitespace)
                    && ["https://", "http://", "file:///"]
                        .iter()
                        .any(|prefix| text.starts_with(prefix)))))
}

// A bitmap often has a second representation as a text URL. Consume only
// the redundant event, leaving ordinary text, rich selections and paths alone.
pub(in crate::app) fn prefer_media(ctx: &Context, seq: u32) {
    if seq == 0
        || sequence() != seq
        || !ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Paste(_))))
    {
        return;
    }
    let native = formats()
        .iter()
        .copied()
        .chain([CF_HDROP.into(), CF_DIBV5.into(), CF_DIB.into()])
        .any(|k| k != 0 && unsafe { IsClipboardFormatAvailable(k) } != 0);
    ctx.input_mut(|i| {
        if i.events
            .iter()
            .any(|e| matches!(e,Event::Paste(s) if !media_fallback(s,native)))
        {
            return;
        }
        i.events.retain(|e| !matches!(e, Event::Paste(_)));
    });
}

fn html_gif(data: &[u8], system_input: bool) -> Result<Option<Content>> {
    // GlobalSize can include uninitialized padding after the CF_HTML NUL.
    let bytes = data.split(|&v| v == 0).next().unwrap_or_default();
    if !bytes
        .windows(9)
        .any(|s| s.eq_ignore_ascii_case(b"giphy.com"))
    {
        return Ok(None);
    }
    if let Some(gif) = std::str::from_utf8(bytes).ok().and_then(giphy::fragment) {
        return Ok(Some(Content::Giphy(gif)));
    }
    // The Windows GIF panel also provides a DIB poster. Substituting it
    // would silently send a still image, with no way to recover the frames.
    ensure!(
        !system_input,
        "Odkaz na GIF z panelu Windows nelze rozpoznat. Vlož odkaz z GIPHY nebo soubor GIF."
    );
    Ok(None)
}

fn snapshot(expected: u32) -> Result<Vec<Content>> {
    let mut attempts = 0;
    let _clipboard = loop {
        ensure!(!crate::net::media_blocked(), "Zařízení je uzamčeno.");
        // SAFETY: a null owner is sufficient for read-only access.
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            break Open;
        }
        attempts += 1;
        ensure!(
            attempts < 5,
            "Schránka je zaneprázdněná. Zkus vložení znovu."
        );
        std::thread::sleep(std::time::Duration::from_millis(12));
    };
    ensure!(
        expected != 0 && sequence() == expected,
        "Obsah schránky se změnil. Zkus vložení znovu."
    );
    // SAFETY: the clipboard stays open until the snapshot has been copied.
    // These are borrowed Windows handles. Never free them or call DragFinish.
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP.into()) != 0 {
            return Ok(file_paths(GetClipboardData(CF_HDROP.into()))?
                .into_iter()
                .map(Content::File)
                .collect());
        }
        let [gif, mime_gif, webp, png, mime_png, jfif, jpg] = *formats();
        for kind in [gif, mime_gif, webp] {
            if let Some(bytes) = block(kind, picture::IMPORT_LIMIT) {
                return Ok(vec![Content::Encoded(bytes)]);
            }
        }
        let plain = block(CF_UNICODETEXT.into(), 16384).and_then(|b| {
            let units = b
                .chunks_exact(2)
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .take_while(|&v| v != 0)
                .collect::<Vec<_>>();
            String::from_utf16(&units).ok()
        });
        if let Some(gif) = plain.as_deref().and_then(giphy::parse) {
            return Ok(vec![Content::Giphy(gif)]);
        }
        if plain.as_deref().is_none_or(|s| s.trim().is_empty())
            && let Some(data) = block(
                RegisterClipboardFormatW(windows_sys::w!("HTML Format")),
                256 * 1024,
            )
        {
            let system =
                RegisterClipboardFormatW(windows_sys::w!("SystemInputDataTransferContent"));
            if let Some(content) = html_gif(
                &data,
                system != 0 && IsClipboardFormatAvailable(system) != 0,
            )? {
                return Ok(vec![content]);
            }
        }
        for kind in [png, mime_png, jfif, jpg, CF_DIBV5.into(), CF_DIB.into()] {
            if let Some(bytes) = block(kind, picture::IMPORT_LIMIT) {
                return Ok(vec![if kind == png || kind == mime_png {
                    Content::Png(bytes)
                } else if kind == jpg || kind == jfif {
                    Content::Encoded(bytes)
                } else {
                    Content::Dib(bytes)
                }]);
            }
        }
    }
    bail!("Zkopíruj obrázek nebo soubory z Průzkumníka.")
}

fn local_file(path: PathBuf) -> Result<PathBuf> {
    // Never interpret plain clipboard text as a path or follow UNC/device names.
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        bail!("Vyber soubor na místním disku.");
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        bail!("Vyber soubor na místním disku.");
    };
    ensure!(
        path.is_absolute() && !crate::updates::is_package(&path),
        "Tento soubor nelze vložit jako přílohu."
    );
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: NUL-terminated drive root, never the clipboard path itself.
    let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
    ensure!(
        matches!(kind, DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_RAMDISK),
        "Pro síťový disk použij tlačítko + a vyber soubor ručně."
    );
    Ok(path)
}

fn local_image(bytes: Vec<u8>) -> Result<(Vec<u8>, picture::Picture)> {
    let pic = picture::decode(&bytes)?;
    Ok((bytes, pic))
}

fn prepare(content: Content) -> Result<Selected> {
    let giphy = matches!(content, Content::Giphy(_));
    let (bytes, pic) = match content {
        Content::Giphy(gif) => gif.load()?,
        Content::File(path) => return Selected::read(local_file(path)?),
        Content::Encoded(bytes) => local_image(picture::import(&bytes)?)?,
        Content::Png(bytes) => local_image(picture::clipboard_image(&bytes, false)?)?,
        Content::Dib(bytes) => local_image(picture::clipboard_image(&bytes, true)?)?,
    };
    let name = if giphy {
        "GIF z GIPHY"
    } else if pic.frames.len() > 1 {
        "GIF ze schránky"
    } else {
        "Obrázek ze schránky"
    };
    Ok(Selected::Image {
        item: Rendered::new(Arc::new(bytes), Some(pic)),
        from_pixels: true,
        name: name.into(),
    })
}

pub(in crate::app) fn read(sequence: u32, capacity: usize) -> Result<Vec<Selected>> {
    super::prepare_many(snapshot(sequence)?, capacity, prepare)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::BitWave;
    use eframe::egui::{CentralPanel, Context, Event, Pos2, RawInput, Rect, vec2};
    use std::{io::Cursor, time::Duration};

    // Simulated Explorer data, not the desktop clipboard.
    fn file_list(names: &[&str]) -> Result<Vec<PathBuf>> {
        use windows_sys::Win32::{
            Foundation::GlobalFree,
            System::Memory::{GMEM_MOVEABLE, GlobalAlloc},
        };
        let mut block = vec![0u8; 20]; // DROPFILES with fWide=TRUE
        block[0] = 20;
        block[16] = 1;
        for name in names {
            for c in name.encode_utf16().chain([0]) {
                block.extend(c.to_le_bytes());
            }
        }
        block.extend([0; 2]);
        // SAFETY: this test owns a complete double-NUL-terminated HDROP.
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, block.len());
            assert!(!handle.is_null());
            let data = GlobalLock(handle).cast::<u8>();
            assert!(!data.is_null());
            std::ptr::copy_nonoverlapping(block.as_ptr(), data, block.len());
            GlobalUnlock(handle);
            let result = file_paths(handle);
            GlobalFree(handle);
            result
        }
    }

    #[test]
    fn explorer_paths_keep_unicode_order_and_enforce_limit() -> Result<()> {
        let path = r"C:\Data\Výlet na Šumavu 🎥.mp4";
        assert_eq!(file_list(&[path])?, [PathBuf::from(path)]);
        assert_eq!(
            file_list(&[path, r"C:\b.txt"])?,
            [PathBuf::from(path), PathBuf::from(r"C:\b.txt")]
        );
        assert!(file_list(&[path; crate::files::MAX_ATTACHMENTS + 1]).is_err());
        Ok(())
    }

    #[test]
    fn copied_files_videos_and_gifs_use_the_existing_confirmation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for (name, size) in [("Výlet.mp4", 15_000_000u64), ("list.pdf", 128)] {
            let path = dir.path().join(name);
            std::fs::File::create(&path)?.set_len(size)?;
            let selected = prepare(Content::File(
                file_list(&[path.to_str().unwrap()])?.remove(0),
            ))?;
            assert!(matches!(selected, Selected::File {
                size: actual, name: actual_name, lifetime: crate::files::Lifetime::Day, ..
            } if size == actual && actual_name == name));
        }
        let gif = dir.path().join("Animace.gif");
        std::fs::write(&gif, picture::fixture(true))?;
        let Selected::Image {
            item,
            from_pixels: false,
            ..
        } = prepare(Content::File(gif))?
        else {
            panic!("missing GIF");
        };
        assert_eq!(item.pic.unwrap().frames.len(), 2);
        for p in [
            dir.path().to_owned(),
            PathBuf::from(r"\\server\share\a.png"),
            PathBuf::from(r"\\.\NUL"),
            PathBuf::from("a.txt"),
            dir.path().join("BitWave.bwupdate"),
            dir.path().join("BitWave.bwkeys"),
        ] {
            assert!(prepare(Content::File(p)).is_err());
        }
        Ok(())
    }

    #[test]
    fn pasted_png_keeps_alpha_and_strips_unrelated_data() -> Result<()> {
        let pixels = image::RgbaImage::from_pixel(15, 20, image::Rgba([1, 150, 25, 100]));
        let mut png = Vec::new();
        pixels.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)?;
        png.extend(b"unrelated data");
        let Selected::Image {
            item,
            from_pixels: true,
            ..
        } = prepare(Content::Png(png))?
        else {
            panic!("no pasted image");
        };
        assert!(!item.bytes.ends_with(b"unrelated data"));
        assert_eq!(&item.pic.unwrap().frames[0].pixels[..4], &[1, 150, 25, 100]);
        assert!(prepare(Content::Png(b"not an image".to_vec())).is_err());
        Ok(())
    }

    #[test]
    fn windows_gif_html_takes_priority_over_the_bitmap_poster() -> Result<()> {
        let expected = giphy::parse("https://giphy.com/embed/ABC123").unwrap();
        let image = format!(
            "<DIV><span><IMG\n width=100 SRC=\"https://media3.giphy.com/media/v1.{}==/ABC123/200.gif?cid=1&amp;rid=200.gif\" alt=\"A &gt; B\"></span><br></DIV>",
            "x".repeat(155)
        );
        let header = |a, b| {
            format!("Version:1.0\r\nStartFragment:{a:010}\r\nEndFragment:{b:010}\r\n<html><body>Ž")
        };
        let start = header(0, 0).len();
        for html in [
            format!(
                "{}{}z</body></html>",
                header(start, start + image.len()),
                image
            ),
            format!("<html><body><!--StartFragment -->{image}<!--EndFragment --></body></html>"),
            format!("<html><body><!--StartFragment-->{image}<!--EndFragment--></body></html>"),
            format!("<html><body>{image}</body></html>"),
        ] {
            let mut padded = html.into_bytes();
            padded.extend([0, 0xff, 0xfa]);
            let Some(Content::Giphy(gif)) = html_gif(&padded, true)? else {
                panic!("fell through to DIB")
            };
            assert_eq!(gif, expected);
        }
        Ok(())
    }

    #[test]
    fn malformed_panel_gifs_are_not_sent_as_bitmaps_and_normal_selections_are_ignored() -> Result<()>
    {
        let one = "<img src='https://media.giphy.com/media/ABC123/giphy.gif'>";
        for markup in [
            format!("{one}{one}"),
            format!("{one} text"),
            format!("<script>1</script>{one}"),
            format!("<span hidden>{one}</span>"),
            format!("<a href='https://example.org'>{one}</a>"),
            "<img src='https://media.giphy.com.example.org/media/ABC123/200.gif'>".into(),
            "<img src='http://media.giphy.com/media/ABC123/giphy.gif'>".into(),
            "<img src='https://media.giphy.com/unknown'>".into(),
        ] {
            assert!(html_gif(markup.as_bytes(), true).is_err());
            assert!(html_gif(markup.as_bytes(), false)?.is_none());
        }
        assert!(html_gif(b"<img src='https://example.org/sample.gif'>", true)?.is_none());
        assert!(html_gif(b"<img src='file:///still.png'>\0giphy.com", true)?.is_none());
        Ok(())
    }

    #[test]
    fn draft_animates_but_stops_after_leaving_view_and_keeps_the_wire_gif() -> Result<()> {
        let Selected::Image { mut item, name, .. } =
            prepare(Content::Encoded(picture::fixture(true)))?.compact()
        else {
            panic!()
        };
        assert_eq!(name, "GIF ze schránky");
        assert_eq!(item.pic.as_ref().unwrap().frames.len(), 2);
        let ctx = Context::default();
        let draw = |item: &mut Rendered, visible: bool| {
            item.next = std::time::Instant::now();
            let _ = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let r = Rect::from_min_size(Pos2::new(30., 30.), vec2(62., 64.));
                    if !visible {
                        ui.set_clip_rect(Rect::from_min_size(Pos2::ZERO, vec2(12., 12.)));
                    }
                    item.paint_draft(ui, r, true);
                });
            });
        };
        draw(&mut item, true);
        assert_eq!(item.frame, 0);
        draw(&mut item, true);
        assert_eq!(item.frame, 1);
        draw(&mut item, false);
        draw(&mut item, true);
        assert!(item.manual);
        assert_eq!(item.frame, 1);
        assert_eq!(picture::decode(&item.bytes)?.frames.len(), 2);
        Ok(())
    }

    #[test]
    fn gif_clipboard_and_local_formats_keep_pixels_without_turning_into_files() -> Result<()> {
        let Selected::Image { item, .. } = prepare(Content::Encoded(picture::fixture(true)))?
        else {
            panic!()
        };
        let frames = item.pic.unwrap().frames;
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].delay, 90);
        assert_ne!(frames[0].pixels, frames[1].pixels);
        for fmt in [
            image::ImageFormat::Bmp,
            image::ImageFormat::WebP,
            image::ImageFormat::Jpeg,
        ] {
            let mut out = Cursor::new(Vec::new());
            image::RgbImage::new(14, 9).write_to(&mut out, fmt)?;
            let Selected::Image { item, .. } = prepare(Content::Encoded(out.into_inner()))? else {
                panic!()
            };
            assert_eq!(item.pic.unwrap().size, [14, 9]);
        }
        assert!(!media_fallback("https://example.com/image.jpg", false));
        assert!(media_fallback(
            "https://media.giphy.com/media/ABC123/giphy.gif",
            false
        ));
        assert!(media_fallback("https://example.com/image.jpg", true));
        assert!(!media_fallback(
            "Běžný text i s odkazem https://giphy.com/gifs/abc",
            true
        ));
        assert!(!media_fallback(r"C:\text.jpg", true));
        Ok(())
    }

    #[test]
    fn long_clipboard_gif_stays_animated_and_preserves_playback_time() -> Result<()> {
        let mut bytes = Vec::new();
        {
            let mut enc = image::codecs::gif::GifEncoder::new(&mut bytes);
            for n in 0..200u8 {
                let pixels = image::RgbaImage::from_pixel(144, 80, image::Rgba([n, 110, 220, 255]));
                enc.encode_frame(image::Frame::from_parts(
                    pixels,
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(90, 1),
                ))?;
            }
        }
        let Selected::Image { item, .. } = prepare(Content::Encoded(bytes))?.compact() else {
            panic!()
        };
        let draft = item.pic.unwrap();
        assert_eq!(draft.size, [72, 40]);
        let frames = draft.frames;
        assert!(frames.iter().all(|f| f.pixels.len() == 72 * 40 * 4));
        let sent = picture::decode(&item.bytes)?;
        assert_eq!(sent.size, [144, 80]);
        assert!(sent.frames.len() > frames.len());
        assert_eq!(sent.frames.iter().map(|f| f.delay).sum::<u64>(), 18000);
        assert!((2..=32).contains(&frames.len()));
        assert_eq!(frames.iter().map(|f| f.delay).sum::<u64>(), 18000);
        Ok(())
    }

    fn bitmap(w: i32, h: i32, bits: u16) -> Vec<u8> {
        let mut d = vec![0u8; 40];
        d[0] = 40;
        d[4..8].copy_from_slice(&w.to_le_bytes());
        d[8..12].copy_from_slice(&h.to_le_bytes());
        d[12] = 1;
        d[14..16].copy_from_slice(&bits.to_le_bytes());
        d
    }

    #[test]
    fn windows_bitmaps_handle_row_order_padding_and_invalid_data() -> Result<()> {
        for (height, bits) in [(2, 24), (-2, 32)] {
            let mut dib = bitmap(1, height, bits);
            let red = [0, 0, 255, 0];
            let blue = [255, 0, 0, 0];
            dib.extend(if height > 0 { blue } else { red });
            dib.extend(if height > 0 { red } else { blue });
            let Selected::Image { item, .. } = prepare(Content::Dib(dib))? else {
                panic!("no bitmap")
            };
            assert_eq!(
                item.pic.unwrap().frames[0].pixels,
                [255, 0, 0, 255, 0, 0, 255, 255]
            );
        }
        for d in [
            bitmap(4097, 1, 24),
            bitmap(4000, 4000, 32),
            bitmap(12, 10, 24),
            vec![0; 10],
        ] {
            assert!(prepare(Content::Dib(d)).is_err());
        }
        Ok(())
    }

    #[test]
    fn noisy_4k_screenshot_stays_within_inline_limit() -> Result<()> {
        let mut dib = bitmap(3840, -2160, 32);
        let mut seed = 41_u32;
        for _ in 0..3840 * 2160 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            dib.extend(seed.to_le_bytes());
        }
        let Selected::Image { item, .. } = prepare(Content::Dib(dib))? else {
            panic!("no 4K bitmap")
        };
        assert_eq!(picture::format(&item.bytes)?, image::ImageFormat::Jpeg);
        assert!(item.bytes.len() <= picture::LIMIT);
        assert_eq!(item.pic.unwrap().size, [1280, 720]);
        Ok(())
    }

    #[test]
    fn shortcut_respects_text_focus_dialogs_lock_and_pending_preview() {
        let ctx = Context::default();
        let mut app = BitWave::default();
        app.alerts.focused = true;
        let check = |app: &mut BitWave, target: &str, events: Vec<Event>, expected: bool| {
            let _ = ctx.run(
                RawInput {
                    focused: true,
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let id = ui.make_persistent_id(target);
                        ui.memory_mut(|m| m.request_focus(id));
                        assert_eq!(app.accepts_attachment_shortcut(ui), expected);
                        if !expected {
                            app.paste_shortcut(ui, 123);
                        }
                    });
                },
            );
            assert!(app.media.opening.is_none());
        };
        let draft = "Napiš zprávu…";
        check(&mut app, draft, vec![], true);
        check(
            &mut app,
            draft,
            vec![Event::Paste(r"C:\text.jpg".into())],
            false,
        );
        check(&mut app, "Hledat", vec![], false);
        app.media.search.open = true;
        check(&mut app, draft, vec![], false);
        app.media.search.open = false;
        app.hub.silent_before_lock = Some(false);
        check(&mut app, draft, vec![], false);
        app.hub.silent_before_lock = None;
        app.alerts.focused = false;
        check(&mut app, draft, vec![], false);
        app.alerts.focused = true;
        app.media
            .pending
            .push_back(prepare(Content::Png(picture::fixture(false))).unwrap());
        check(&mut app, draft, vec![], true);
    }

    #[test]
    fn chat_pastes_plain_text_and_offers_explicit_attachment_menu() {
        use eframe::egui::{Modifiers, PointerButton, epaint::Shape};
        let ctx = Context::default();
        let mut app = BitWave::default();
        app.alerts.focused = true;
        let mut frame = |events: Vec<Event>, focus: bool| {
            ctx.run(
                RawInput {
                    focused: true,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920., 680.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        if focus {
                            let draft = ui.make_persistent_id("Napiš zprávu…");
                            ui.memory_mut(|m| m.request_focus(draft));
                        }
                        app.conversation(ui, ui.max_rect());
                    });
                },
            )
        };
        let _ = frame(vec![], true);
        let _ = frame(vec![Event::Paste("Příloha.txt".into())], true);
        let pos = Pos2::new(300., 625.);
        for pressed in [true, false] {
            let _ = frame(
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Secondary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
                false,
            );
        }
        let out = frame(vec![], false);
        assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Vložit přílohu ze schránky")));
        assert_eq!(app.draft, "Příloha.txt");
        assert!(!app.media.preview_open());
    }

    #[test]
    fn staged_preview_keeps_reply_and_caption_until_confirmation() {
        let ctx = Context::default();
        let mut app = BitWave {
            draft: "Popisek".into(),
            ..Default::default()
        };
        app.media.reply = Some([9; 32]);
        app.media.stage(&ctx, |_| {
            Ok(vec![prepare(Content::Png(picture::fixture(false)))?])
        });
        app.media.stage(&ctx, |_| panic!("duplicate paste"));
        let start = std::time::Instant::now();
        while app.media.pending.is_empty() {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920., 680.))),
                    ..Default::default()
                },
                |ctx| app.media_dialogs(ctx),
            );
            assert!(app.error.is_empty(), "{}", app.error);
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(
            app.media.pending.front(),
            Some(Selected::Image {
                from_pixels: true,
                ..
            })
        ));
        assert!(app.media.upload_job.is_none());
        app.media.cancel_files();
        assert_eq!(app.draft, "Popisek");
        assert_eq!(app.media.reply, Some([9; 32]));
    }
}
