//! Only in-memory raster previews. Never follow URLs or open received data with the shell.
use anyhow::{Result, bail, ensure};
use image::{
    AnimationDecoder, ImageDecoder, ImageFormat, ImageReader, Limits, codecs::gif::GifDecoder,
    codecs::webp::WebPDecoder,
};
use std::io::Cursor;
pub const LIMIT: usize = 3 * 1024 * 1024;
const PIXELS: u64 = 12_000_000;
pub fn format(bytes: &[u8]) -> Result<ImageFormat> {
    detect(bytes, false)
}
fn detect(bytes: &[u8], local_preview: bool) -> Result<ImageFormat> {
    ensure!(
        !bytes.is_empty() && bytes.len() <= LIMIT,
        "Limit obrázku je 3 MiB."
    );
    match image::guess_format(bytes) {
        Ok(f @ (ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif)) => Ok(f),
        Ok(ImageFormat::WebP) if local_preview => Ok(ImageFormat::WebP),
        _ if local_preview => bail!("Nepodporovaný formát obrázku."),
        _ => bail!("Podporujeme PNG, JPEG a GIF."),
    }
}
pub struct Slide {
    pub pixels: Vec<u8>,
    pub delay: u64,
}
pub struct Picture {
    pub size: [usize; 2],
    pub frames: Vec<Slide>,
}
fn dimensions(w: u32, h: u32) -> Result<u64> {
    let n = u64::from(w) * u64::from(h);
    ensure!(
        w <= 4096 && h <= 4096 && (1..=PIXELS).contains(&n),
        "Obrázek je příliš velký (nejvýše 4096 px na stranu a 12 Mpx)."
    );
    Ok(n)
}
fn size(w: u32, h: u32, side: u32) -> [usize; 2] {
    let max = w.max(h).max(side);
    [
        (w * side / max).max(1) as usize,
        (h * side / max).max(1) as usize,
    ]
}
fn scaled(frame: image::RgbaImage, s: [usize; 2]) -> Vec<u8> {
    if frame.dimensions() == (s[0] as u32, s[1] as u32) {
        frame.into_raw()
    } else {
        image::imageops::thumbnail(&frame, s[0] as u32, s[1] as u32).into_raw()
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Chat,
    Avatar,
    Art,
    Thumbnail,
}

fn raster_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    limits
}

// Decode only pixels from Windows, never pass arbitrary clipboard bytes or
// ancillary PNG chunks into chat history. Use the same limits as received images.
pub(crate) fn clipboard_image(bytes: &[u8], dib: bool) -> Result<Vec<u8>> {
    use image::{
        DynamicImage,
        codecs::{bmp::BmpDecoder, png::PngDecoder},
    };
    let limits = raster_limits();
    let source = Cursor::new(bytes);
    let decoded = if dib {
        let mut decoder = BmpDecoder::new_without_file_header(source)?;
        let (w, h) = decoder.dimensions();
        dimensions(w, h)?;
        decoder.set_limits(limits)?;
        DynamicImage::from_decoder(decoder)?
    } else {
        let decoder = PngDecoder::with_limits(source, limits)?;
        let (w, h) = decoder.dimensions();
        dimensions(w, h)?;
        DynamicImage::from_decoder(decoder)?
    };
    encode_inline(decoded)
}

pub(crate) const IMPORT_LIMIT: usize = 64 * 1024 * 1024;

// Convert local rasters to wire formats already accepted by older peers.
// No EXIF, path, arbitrary chunks or clipboard allocation padding are copied.
pub(crate) fn import(bytes: &[u8]) -> Result<Vec<u8>> {
    ensure!(
        (1..=IMPORT_LIMIT).contains(&bytes.len()),
        "Vstupní obrázek je příliš velký."
    );
    let fmt = image::guess_format(bytes)?;
    match fmt {
        ImageFormat::Gif => return fit_animation(GifDecoder::new(Cursor::new(bytes))?),
        ImageFormat::WebP => {
            let decoder = WebPDecoder::new(Cursor::new(bytes))?;
            if decoder.has_animation() {
                return fit_animation(decoder);
            }
        }
        ImageFormat::Png | ImageFormat::Bmp | ImageFormat::Jpeg => {}
        _ => bail!("Nepodporovaný obrázek."),
    }
    encode_inline(bounded_raster(bytes, fmt)?)
}
pub(crate) fn benchmark_raster(path: &std::path::Path) -> Result<image::RgbaImage> {
    use std::io::Read;
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path)?;
    ensure!(file.metadata()?.is_file(), "Vyber soubor PNG nebo JPEG.");
    file.take(IMPORT_LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= IMPORT_LIMIT, "Limit je 64 MiB.");
    let fmt = image::guess_format(&bytes)?;
    ensure!(
        matches!(fmt, ImageFormat::Png | ImageFormat::Jpeg),
        "Vyber soubor PNG nebo JPEG."
    );
    Ok(bounded_raster(&bytes, fmt)?.into_rgba8())
}
fn bounded_raster(bytes: &[u8], fmt: ImageFormat) -> Result<image::DynamicImage> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), fmt);
    reader.limits(raster_limits());
    let mut decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    dimensions(w, h)?;
    let orientation = decoder.orientation()?;
    let mut img = image::DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    Ok(img)
}

// Bound work on large animations. Thin the frames in pairs, preserving their
// aggregate time. Never silently turn a multi-frame GIF into a static image.
fn fit_animation<'a>(mut decoder: impl ImageDecoder + AnimationDecoder<'a>) -> Result<Vec<u8>> {
    use image::codecs::gif::{GifEncoder, Repeat};
    let (w, h) = decoder.dimensions();
    let pixels = dimensions(w, h)?;
    decoder.set_limits(raster_limits())?;
    let [tw, th] = size(w, h, 420);
    let mut frames = Vec::<(image::RgbaImage, u32)>::new();
    let mut step = 1usize;
    for (index, frame) in decoder.into_frames().enumerate() {
        ensure!(
            index < 540 && pixels * (index as u64 + 1) <= 120_000_000,
            "Animace je příliš velká. Odešli ji jako soubor."
        );
        let frame = frame?;
        let (n, d) = frame.delay().numer_denom_ms();
        let ms = (n / d.max(1)).clamp(35, 10000);
        if index % step == 0 {
            let rgba = frame.into_buffer();
            let thumb = if rgba.dimensions() == (tw as u32, th as u32) {
                rgba
            } else {
                image::imageops::thumbnail(&rgba, tw as u32, th as u32)
            };
            frames.push((thumb, ms));
        } else if let Some((_, delay)) = frames.last_mut() {
            *delay += ms;
        }
        if frames.len() > 180 || frames.len() * tw * th > 6_000_000 {
            for i in (0..frames.len() - 1).step_by(2) {
                frames[i].1 += frames[i + 1].1;
            }
            frames = frames.into_iter().step_by(2).collect();
            step *= 2;
        }
    }
    ensure!(!frames.is_empty(), "Prázdná animace.");
    for side in [420, 320, 240, 160, 120] {
        let mut out = Vec::new();
        {
            let mut enc = GifEncoder::new_with_speed(&mut out, 20);
            enc.set_repeat(Repeat::Infinite)?;
            for (rgba, ms) in &frames {
                let [x, y] = size(tw as u32, th as u32, side);
                let frame = if [x, y] == [tw, th] {
                    rgba.clone()
                } else {
                    image::imageops::thumbnail(rgba, x as u32, y as u32)
                };
                enc.encode_frame(image::Frame::from_parts(
                    frame,
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(*ms, 1),
                ))?;
            }
        }
        if out.len() <= LIMIT {
            return Ok(out);
        }
    }
    bail!("GIF se nevejde do 3 MiB. Odešli ho jako soubor.")
}

fn encode_inline(decoded: image::DynamicImage) -> Result<Vec<u8>> {
    use image::{DynamicImage, codecs::jpeg::JpegEncoder};
    let rgba = decoded.into_rgba8();
    let transparent = rgba.pixels().any(|p| p[3] != 255);
    let image = if transparent {
        DynamicImage::ImageRgba8(rgba)
    } else {
        DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(rgba).into_rgb8())
    };
    let mut out = Vec::new();
    image.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)?;
    if out.len() <= LIMIT {
        return Ok(out);
    }
    // A noisy 4K screenshot can exceed the inline limit. Keep the resolution
    // for opaque images when possible. Never flatten a transparent screenshot.
    if !transparent {
        out.clear();
        JpegEncoder::new_with_quality(&mut out, 88).encode_image(&image)?;
    }
    // Always sample the original. Repeated resizes compound rounding and blur text.
    for side in [2560, 1920, 1600, 1280, 960, 768] {
        if out.len() <= LIMIT {
            break;
        }
        if side >= image.width().max(image.height()) {
            continue;
        }
        let scaled = image.thumbnail(side, side);
        out.clear();
        if transparent {
            scaled.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)?;
        } else {
            JpegEncoder::new_with_quality(&mut out, 88).encode_image(&scaled)?;
        }
    }
    ensure!(
        out.len() <= LIMIT,
        "Obrázek je příliš velký. Vlož ho jako soubor."
    );
    out.shrink_to_fit();
    Ok(out)
}

/// Read only metadata. Reserve the same aspect ratio as the downscaled
/// chat decoder, including phone photos with a rotated EXIF orientation.
pub(crate) fn preview_size(bytes: &[u8]) -> Result<[usize; 2]> {
    use image::metadata::Orientation::*;
    let format = format(bytes)?;
    if format == ImageFormat::Gif {
        ensure!(bytes.len() >= 10, "Chybí rozměry GIFu.");
        let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
        let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
        dimensions(w, h)?;
        return Ok(size(w, h, 420));
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(raster_limits());
    let mut decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    dimensions(w, h)?;
    Ok(match decoder.orientation()? {
        Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH => size(h, w, 1280),
        _ => size(w, h, 1280),
    })
}

pub fn decode(bytes: &[u8]) -> Result<Picture> {
    read_picture(bytes, View::Chat)
}

// Art and local imports can decode WebP. The signed wire format stays PNG/JPEG/GIF.
pub(crate) fn art_preview(bytes: &[u8], thumbnail: bool) -> Result<Picture> {
    read_picture(
        bytes,
        if thumbnail {
            View::Thumbnail
        } else {
            View::Art
        },
    )
}

fn read_picture(bytes: &[u8], view: View) -> Result<Picture> {
    let format = detect(bytes, matches!(view, View::Art | View::Thumbnail))?;
    let limits = raster_limits();
    if format == ImageFormat::Gif {
        return animation(GifDecoder::new(Cursor::new(bytes))?, limits, view);
    }
    let image = if format == ImageFormat::WebP {
        let mut decoder = WebPDecoder::new(Cursor::new(bytes))?;
        if decoder.has_animation() {
            return animation(decoder, limits, view);
        }
        let (w, h) = decoder.dimensions();
        dimensions(w, h)?;
        decoder.set_limits(limits)?;
        image::DynamicImage::from_decoder(decoder)?
    } else {
        let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
        reader.limits(limits);
        let mut decoder = reader.into_decoder()?;
        let (w, h) = decoder.dimensions();
        dimensions(w, h)?;
        let orientation = decoder.orientation()?;
        let mut image = image::DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        image
    };
    let side = match view {
        View::Chat | View::Avatar => 1280,
        View::Art => 420,
        View::Thumbnail => 180,
    };
    let size = size(image.width(), image.height(), side);
    Ok(Picture {
        size,
        frames: vec![Slide {
            pixels: scaled(image.into_rgba8(), size),
            delay: 0,
        }],
    })
}

fn animation<'a>(
    mut decoder: impl ImageDecoder + AnimationDecoder<'a>,
    limits: Limits,
    view: View,
) -> Result<Picture> {
    let (w, h) = decoder.dimensions();
    let pixels = dimensions(w, h)?;
    decoder.set_limits(limits)?;
    let size = size(w, h, if view == View::Thumbnail { 180 } else { 420 });
    let mut frames = vec![];
    for frame in decoder.into_frames() {
        let count = frames.len() + 1;
        if count > 180
            || pixels * count as u64 > 36_000_000
            || size[0] * size[1] * count > 6_000_000
        {
            // Only a local art preview may fall back to the already decoded poster.
            ensure!(view == View::Art, "GIF je příliš dlouhý nebo velký.");
            frames.truncate(1);
            break;
        }
        let frame = frame?;
        let (n, d) = frame.delay().numer_denom_ms();
        let delay = (u64::from(n) / u64::from(d.max(1))).clamp(35, 10000);
        frames.push(Slide {
            pixels: scaled(frame.into_buffer(), size),
            delay,
        });
        if matches!(view, View::Avatar | View::Thumbnail) {
            break;
        }
    }
    ensure!(!frames.is_empty(), "Prázdná animace.");
    Ok(Picture { size, frames })
}
#[cfg(test)]
pub fn square_gif() -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut writer = image::codecs::gif::GifEncoder::new(&mut bytes);
        for x in [80, 170] {
            let frame = image::RgbaImage::from_fn(96, 96, |u, v| {
                image::Rgba([x, (u * 2) as u8, (v * 2) as u8, 255])
            });
            writer.encode_frame(image::Frame::new(frame)).unwrap();
        }
    }
    bytes
}

#[test]
fn chat_header_matches_decoded_preview() {
    for data in [fixture(false), fixture(true), square_gif()] {
        assert_eq!(preview_size(&data).unwrap(), decode(&data).unwrap().size);
    }
    assert!(preview_size(b"GIF89a").is_err());
    assert!(preview_size(b"GIF89a\x01\x00\x00\x00").is_err());
}

#[cfg(test)]
pub fn fixture(gif: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    let buffer = |x| image::RgbaImage::from_pixel(8, 5, image::Rgba([x, 150, 240, 255]));
    if gif {
        let mut enc = image::codecs::gif::GifEncoder::new(&mut bytes);
        for x in [80, 170] {
            enc.encode_frame(image::Frame::from_parts(
                buffer(x),
                0,
                0,
                image::Delay::from_numer_denom_ms(90, 1),
            ))
            .unwrap();
        }
    } else {
        buffer(100)
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .unwrap();
    }
    bytes
}
#[test]
fn raster_limits_and_animation() {
    assert!(decode(b"<svg></svg>").is_err());
    assert!(decode(&vec![0; LIMIT + 1]).is_err());
    assert!(dimensions(4096, 4096).is_err());
    let mut gif = fixture(true);
    let pic = decode(&gif).unwrap();
    assert_eq!(pic.frames.len(), 2);
    assert_eq!(pic.frames[0].delay, 90);
    assert_ne!(pic.frames[0].pixels, pic.frames[1].pixels);
    gif[6..10].fill(255);
    assert!(decode(&gif).is_err());
    assert_eq!(decode(&fixture(false)).unwrap().size, [8, 5]);
}

#[test]
fn art_preview_thumbnails_and_frame_budget_do_not_change_attachment_limits() {
    let gif = fixture(true);
    let preview = art_preview(&gif, false).unwrap();
    assert_eq!(preview.frames.len(), 2);
    let thumbnail = art_preview(&gif, true).unwrap();
    assert_eq!(thumbnail.frames.len(), 1);
    assert_eq!(thumbnail.frames[0].pixels, preview.frames[0].pixels);

    let mut long = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut long);
        for i in 0..181 {
            let frame = image::RgbaImage::from_pixel(1, 1, image::Rgba([i, 0, 0, 255]));
            encoder.encode_frame(image::Frame::new(frame)).unwrap();
        }
    }
    assert!(decode(&long).is_err());
    let poster = art_preview(&long, false).unwrap();
    assert_eq!(poster.frames.len(), 1);
    assert_eq!(poster.frames[0].pixels, [0, 0, 0, 255]);
    assert!(art_preview(b"<svg></svg>", true).is_err());
    assert!(art_preview(&vec![0; LIMIT + 1], false).is_err());
}

#[test]
fn art_preview_still_preview_size_and_webp_isolation() {
    let image = image::RgbImage::new(480, 240);
    for kind in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
        let mut bytes = vec![];
        image.write_to(&mut Cursor::new(&mut bytes), kind).unwrap();
        assert_eq!(art_preview(&bytes, false).unwrap().size, [420, 210]);
        assert_eq!(art_preview(&bytes, true).unwrap().size, [180, 90]);
        if kind == ImageFormat::WebP {
            assert!(format(&bytes).is_err());
            assert!(decode(&bytes).is_err());
            assert!(avatar(&bytes).is_err());
        } else {
            assert_eq!(decode(&bytes).unwrap().size, [480, 240]);
        }
    }
}

#[test]
fn art_preview_animated_webp_preserves_timing_and_transparency() {
    // Two 1x1 lossless frames in an extended WebP container.
    let mut webp = b"RIFF\0\0\0\0WEBP".to_vec();
    webp.extend_from_slice(b"VP8X");
    webp.extend(10u32.to_le_bytes());
    webp.push(0x12); // Animation with alpha.
    webp.extend([0; 9]);
    webp.extend_from_slice(b"ANIM");
    webp.extend(6u32.to_le_bytes());
    webp.extend([0; 6]);
    for alpha in [100, 200] {
        let mut frame = vec![];
        image::RgbaImage::from_pixel(1, 1, image::Rgba([45, 80, 120, alpha]))
            .write_to(&mut Cursor::new(&mut frame), ImageFormat::WebP)
            .unwrap();
        let vp8l = &frame[12..];
        webp.extend_from_slice(b"ANMF");
        webp.extend_from_slice(&(16 + vp8l.len() as u32).to_le_bytes());
        webp.extend([0; 12]);
        webp.extend([90, 0, 0, 2]);
        webp.extend_from_slice(vp8l);
    }
    let len = (webp.len() - 8) as u32;
    webp[4..8].copy_from_slice(&len.to_le_bytes());
    let pic = art_preview(&webp, false).unwrap();
    assert_eq!(pic.frames.len(), 2);
    assert_eq!(pic.frames[0].pixels, [45, 80, 120, 100]);
    assert_eq!(pic.frames[1].pixels, [45, 80, 120, 200]);
    assert_eq!(pic.frames[1].delay, 90);
    assert_eq!(art_preview(&webp, true).unwrap().frames.len(), 1);
    assert!(decode(&webp).is_err());
}

// Only normalized RGB samples inside the visible disc cross the network.
// File headers, EXIF, animation frames and invisible corners stay local.
pub const AVATAR_SIDE: usize = 64;
const fn in_disc(i: usize) -> bool {
    let side = AVATAR_SIDE as i32;
    let x = 2 * (i % AVATAR_SIDE) as i32 + 1 - side;
    let y = 2 * (i / AVATAR_SIDE) as i32 + 1 - side;
    x * x + y * y <= side * side
}
pub const AVATAR_BYTES: usize = {
    let mut i = 0;
    let mut n = 0;
    while i < AVATAR_SIDE * AVATAR_SIDE {
        if in_disc(i) {
            n += 3;
        }
        i += 1;
    }
    n
};
pub fn avatar(bytes: &[u8]) -> Result<Vec<u8>> {
    use image::imageops::{FilterType, crop_imm, resize};
    let Picture {
        size: [w, h],
        frames,
    } = read_picture(bytes, View::Avatar)?;
    let first = frames
        .into_iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("Prázdný obrázek."))?;
    let (w, h) = (w as u32, h as u32);
    let mut rgba = image::RgbaImage::from_raw(w, h, first.pixels)
        .ok_or_else(|| anyhow::anyhow!("Neplatný obrázek."))?;
    // Composite before filtering so hidden RGB values cannot leak.
    for p in rgba.pixels_mut() {
        let a = u16::from(p.0[3]);
        for (c, bg) in p.0[..3].iter_mut().zip([32u16, 40, 55]) {
            *c = ((u16::from(*c) * a + bg * (255 - a) + 127) / 255) as u8;
        }
    }
    let n = w.min(h);
    let square = crop_imm(&rgba, (w - n) / 2, (h - n) / 2, n, n).to_image();
    let side = AVATAR_SIDE as u32;
    let tile = resize(&square, side, side, FilterType::Triangle);
    let mut rgb = Vec::with_capacity(AVATAR_BYTES);
    for (i, p) in tile.pixels().enumerate() {
        if in_disc(i) {
            rgb.extend_from_slice(&p.0[..3]);
        }
    }
    Ok(rgb)
}
pub fn avatar_rgba(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() != AVATAR_BYTES {
        return None;
    }
    let mut rgba = vec![0; 4 * AVATAR_SIDE * AVATAR_SIDE];
    let mut colors = bytes.as_chunks::<3>().0.iter();
    for (i, p) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if !in_disc(i) {
            continue;
        }
        p[..3].copy_from_slice(colors.next()?);
        let x = (i % AVATAR_SIDE) as f32 + 0.5 - AVATAR_SIDE as f32 / 2.;
        let y = (i / AVATAR_SIDE) as f32 + 0.5 - AVATAR_SIDE as f32 / 2.;
        p[3] = ((AVATAR_SIDE as f32 / 2. + 0.5 - x.hypot(y)).clamp(0., 1.) * 255.) as u8;
    }
    Some(rgba)
}

#[test]
fn round_avatar_has_fixed_size_and_uses_only_the_first_frame() {
    let pixels = avatar(&fixture(true)).unwrap();
    assert_eq!(pixels.len(), AVATAR_BYTES);
    assert!(
        pixels
            .as_chunks::<3>()
            .0
            .iter()
            .all(|p| *p == [80, 150, 240])
    );
    assert!(avatar_rgba(&pixels[..pixels.len() - 1]).is_none());
    let rgba = avatar_rgba(&pixels).unwrap();
    assert_eq!(rgba[3], 0);
    assert_eq!(rgba[(32 * 64 + 32) * 4 + 3], 255);
    assert!(avatar(b"not an image").is_err());
}
