//! Only in-memory raster previews. Never follow URLs or open received data with the shell.
use anyhow::{Result, bail, ensure};
use image::{
    AnimationDecoder, ImageDecoder, ImageFormat, ImageReader, Limits, codecs::gif::GifDecoder,
};
use std::io::Cursor;
pub const LIMIT: usize = 3 * 1024 * 1024;
const PIXELS: u64 = 12_000_000;
pub fn format(bytes: &[u8]) -> Result<ImageFormat> {
    ensure!(
        !bytes.is_empty() && bytes.len() <= LIMIT,
        "Limit obrázku je 3 MiB."
    );
    match image::guess_format(bytes) {
        Ok(f @ (ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif)) => Ok(f),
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
pub fn decode(bytes: &[u8]) -> Result<Picture> {
    read_picture(bytes, false)
}
fn read_picture(bytes: &[u8], first_only: bool) -> Result<Picture> {
    let format = format(bytes)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    if format == ImageFormat::Gif {
        let mut decoder = GifDecoder::new(Cursor::new(bytes))?;
        let (w, h) = decoder.dimensions();
        let pixels = dimensions(w, h)?;
        decoder.set_limits(limits)?;
        let size = size(w, h, 420);
        let mut frames = vec![];
        for frame in decoder.into_frames() {
            let count = frames.len() + 1;
            ensure!(
                count <= 180
                    && pixels * count as u64 <= 36_000_000
                    && size[0] * size[1] * count <= 6_000_000,
                "GIF je příliš dlouhý nebo velký."
            );
            let frame = frame?;
            let (n, d) = frame.delay().numer_denom_ms();
            let delay = (u64::from(n) / u64::from(d.max(1))).clamp(35, 10000);
            frames.push(Slide {
                pixels: scaled(frame.into_buffer(), size),
                delay,
            });
            if first_only {
                break;
            }
        }
        ensure!(!frames.is_empty(), "Prázdný GIF.");
        Ok(Picture { size, frames })
    } else {
        let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
        reader.limits(limits);
        let mut decoder = reader.into_decoder()?;
        let (w, h) = decoder.dimensions();
        dimensions(w, h)?;
        let orientation = decoder.orientation()?;
        let mut image = image::DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        let size = size(image.width(), image.height(), 1280);
        Ok(Picture {
            size,
            frames: vec![Slide {
                pixels: scaled(image.into_rgba8(), size),
                delay: 0,
            }],
        })
    }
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
    } = read_picture(bytes, true)?;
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
