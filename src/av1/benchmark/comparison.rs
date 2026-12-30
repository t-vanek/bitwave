//! Sparse SDR comparisons plus linear scRGB luminance before tone mapping.
//! Only the local benchmark reads back pixels. No inputs or paths in the report.
use super::{Color, FAST_PATTERN, Progress, TEXT_PATTERN};
use crate::av1::{Surface, api};
use anyhow::{Context, Result, ensure};
use std::sync::atomic::Ordering;
use windows58::core::Interface;

const PATCH: usize = 8;
const COLS: u32 = 32;
const ROWS: u32 = 18;
#[derive(serde::Serialize, Debug)]
pub(super) struct Comparison {
    pub pattern_id: u32,
    pub pixels: usize,
    pub text_pixels: usize,
    pub text_accuracy_percent: Option<f64>,
    pub psnr_db: Option<f64>,
    pub mean_abs_rgb: f64,
    pub tone_mapped: bool,
    pub local_raster: bool,
    pub hdr_luma_mae_nits: Option<f64>,
    pub hdr_peak_nits: Option<f64>,
    pub width: usize,
    pub height: usize,
}

fn source_rgb(
    id: u32,
    w: u32,
    h: u32,
    x: u32,
    y: u32,
    hdr: bool,
    scene: Option<&image::RgbaImage>,
) -> [f64; 3] {
    if let Some(img) = scene {
        let t = id & 0x0fff_ffff;
        let px = img.get_pixel((x + 3 * t) % img.width(), (y + t) % img.height());
        return [0, 1, 2].map(|i| {
            let v = f64::from(px[i]) / 255.;
            if !hdr {
                v
            } else if v < 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
    }
    let boost = if hdr { 7.5 } else { 1. };
    let text = id & 0xf000_0000 == TEXT_PATTERN;
    if text && y >= h - 64 {
        // The small synthetic AV1 label mirrors media/kernels.h.
        const GLYPHS: [[u8; 8]; 3] = [
            [14, 17, 17, 31, 17, 17, 17, 0],
            [17, 17, 17, 17, 10, 10, 4, 0],
            [4, 6, 4, 4, 4, 4, 14, 0],
        ];
        let scale = if y >= h - 32 { 2 } else { 1 };
        let row = GLYPHS[(x / scale / 8 % 3) as usize][((y - (h - 64)) / scale % 8) as usize];
        [if row & (1 << (x / scale % 8)) != 0 {
            0.94
        } else {
            0.015
        }; 3]
    } else if id & 0xf000_0000 == FAST_PATTERN {
        let t = id - FAST_PATTERN;
        let (u, v) = (x + 21 * t, y + 11 * t);
        let light = if ((u / 96) ^ (v / 64)) & 1 != 0 {
            1.
        } else {
            0.55
        };
        let ramp = |value: u32, n: u32| {
            let p = (value % n) as f64 / n as f64;
            (0.05 + 0.85 * (2. * p - 1.).abs()) * light * boost
        };
        [ramp(u, 512), ramp(v, 256), ramp(u + v, 512)]
    } else {
        let t = (id & 0x0fff_ffff) - 4;
        let u = (x + w - (t * 13) % w) % w;
        let v = (y + h - (t * 5) % h) % h;
        if u < w / 4 && v < h / 3 {
            let stripe = if (u / 16 + v / 32) & 1 != 0 {
                [0.98, 0.44, 0.03]
            } else {
                [0.08, 0.92, 0.76]
            };
            stripe.map(|a| a * boost)
        } else {
            let px = x as f64 / w as f64;
            [
                0.05 + 0.35 * px,
                0.12 + 0.5 * y as f64 / h as f64,
                0.66 - 0.30 * px,
            ]
        }
    }
}
#[cfg(test)]
fn reference(id: u32, w: u32, h: u32, x: u32, y: u32, hdr: bool) -> [u8; 3] {
    preview(source_rgb(id, w, h, x, y, hdr, None), hdr)
}
fn preview(mut rgb: [f64; 3], hdr: bool) -> [u8; 3] {
    if hdr {
        let peak = rgb.into_iter().fold(0., f64::max);
        if peak > 0.75 {
            let scale = (1. - 0.25 / (1. + 4. * (peak - 0.75))) / peak;
            rgb = rgb.map(|v| v * scale);
        }
        rgb = rgb.map(|v| {
            if v < 0.0031308 {
                12.92 * v
            } else {
                1.055 * v.powf(1. / 2.4) - 0.055
            }
        });
    }
    rgb.map(|v| (v.clamp(0., 1.) * 255.).round() as u8)
}

fn patches(w: u32, h: u32) -> Vec<[u32; 2]> {
    // One deterministic jittered patch per cell. Uniform grids alias badly
    // with regular AV1 block sizes and the moving stripes in this scene.
    let mut result = Vec::with_capacity((COLS * ROWS) as usize);
    let mut seed = 897u32;
    let mut offset = |span| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) % (span - PATCH as u32 + 1)
    };
    for j in 0..ROWS {
        for i in 0..COLS {
            result.push([
                i * w / COLS + offset(w / COLS),
                j * h / ROWS + offset(h / ROWS),
            ]);
        }
    }
    result
}

// Decode the bounded FP16 scRGB samples without rounding to 8-bit.
fn fp16(p: &[u8]) -> Option<f64> {
    let v = u16::from_le_bytes([p[0], p[1]]);
    let e = i32::from((v >> 10) & 31);
    let m = f64::from(v & 1023);
    let sign = if v & 32768 != 0 { -1. } else { 1. };
    match e {
        31 => None,
        0 => Some(sign * m * 2f64.powi(-24)),
        _ => Some(sign * (1024. + m) * 2f64.powi(e - 25)),
    }
}
fn nits([r, g, b]: [f64; 3]) -> f64 {
    80. * (0.2126 * r + 0.7152 * g + 0.0722 * b)
}
#[cfg(test)]
fn score(id: u32, w: u32, h: u32, hdr: bool, coords: &[[u32; 2]], bytes: &[u8]) -> Comparison {
    measure_pixels(id, [w, h], hdr, coords, bytes, None, None).unwrap()
}
fn measure_pixels(
    id: u32,
    [w, h]: [u32; 2],
    hdr: bool,
    coords: &[[u32; 2]],
    bytes: &[u8],
    native: Option<&[u8]>,
    scene: Option<&image::RgbaImage>,
) -> Result<Comparison> {
    let mut luma_error = 0.;
    let mut peak = 0f64;
    let mut abs = 0u64;
    let mut squared = 0u64;
    let mut text_pixels = 0usize;
    let mut correct = 0usize;
    let pixels = coords.len() * PATCH * PATCH;
    ensure!(
        pixels > 0
            && bytes.len() == pixels * 4
            && native.is_none_or(|b| hdr && b.len() == pixels * 8)
    );
    for (j, (&[x, y], patch)) in coords
        .iter()
        .zip(bytes.as_chunks::<{ 4 * PATCH * PATCH }>().0)
        .enumerate()
    {
        for (i, pixel) in patch.as_chunks::<4>().0.iter().enumerate() {
            let rgb = source_rgb(
                id,
                w,
                h,
                x + (i % PATCH) as u32,
                y + (i / PATCH) as u32,
                hdr,
                scene,
            );
            let expected = preview(rgb, hdr);
            if let Some(data) = native {
                let px = &data[(j * PATCH * PATCH + i) * 8..];
                let decode = |i: usize| fp16(&px[i..]).context("Neplatný vzorek HDR.");
                let seen = nits([decode(0)?, decode(2)?, decode(4)?]);
                peak = peak.max(seen);
                luma_error += (seen - nits(rgb)).abs();
            }
            if id & 0xf000_0000 == TEXT_PATTERN && y + (i / PATCH) as u32 >= h - 64 {
                text_pixels += 1;
                let luminance =
                    (u32::from(pixel[0]) + 2 * u32::from(pixel[1]) + u32::from(pixel[2])) / 4;
                correct += usize::from((expected[1] >= 128) == (luminance >= 128));
            }
            for (a, b) in expected.into_iter().zip(pixel) {
                let d = u64::from(a.abs_diff(*b));
                abs += d;
                squared += d * d;
            }
        }
    }
    let count = (pixels * 3) as f64;
    Ok(Comparison {
        local_raster: scene.is_some(),
        hdr_luma_mae_nits: native.map(|_| luma_error / pixels as f64),
        hdr_peak_nits: native.map(|_| peak),
        pattern_id: id,
        pixels,
        text_pixels,
        text_accuracy_percent: (text_pixels > 0)
            .then(|| 100. * correct as f64 / text_pixels as f64),
        mean_abs_rgb: abs as f64 / count,
        psnr_db: (squared > 0).then(|| 10. * (255. * 255. * count / squared as f64).log10()),
        tone_mapped: hdr,
        width: w as usize,
        height: h as usize,
    })
}

// Hold only the sparse readback and native COM references. Referencing the
// decoder's ring slot alone would sample a later frame after reuse.
pub(super) struct Probe {
    api: crate::av1::PatchApi,
    handle: crate::av1::Handle,
    id: u32,
    xy: Vec<[u32; 2]>,
    size: [u32; 2],
    hdr: bool,
    linear: Option<crate::av1::Handle>,
}
impl Drop for Probe {
    fn drop(&mut self) {
        // SAFETY: begin transferred exactly one handle to this owner.
        unsafe {
            (self.api.release)(self.handle);
            if let Some(p) = self.linear {
                (self.api.release)(p);
            }
        }
    }
}
impl Probe {
    pub fn begin(id: u32, image: &Surface) -> Result<Self> {
        let api = api()
            .and_then(|a| a.probes)
            .context("Aktualizuj modul BitWave.Media.dll.")?;
        let [w, h] = image.size.map(|v| v as u32);
        ensure!(
            w >= COLS * 8
                && h >= ROWS * 8
                && matches!(id & 0xf000_0000, TEXT_PATTERN | super::SCENE_PATTERN | FAST_PATTERN)
        );
        let mut xy = patches(w, h);
        if id & 0xf000_0000 == TEXT_PATTERN {
            for i in 0..96 {
                xy.push([8 * ((i * 41) % (w / 8)), h - 64 + 8 * (i % 8)]);
            }
        }
        // SAFETY: begin copies all coordinates before returning and pins
        // the input texture on the same display queue as the decoder.
        let handle =
            unsafe { (api.begin)(image.raw.as_raw(), xy.as_ptr().cast(), xy.len() as u32) };
        ensure!(!handle.is_null(), "Nezdařilo se zadat porovnání detailů.");
        let mut job = Self {
            linear: None,
            api,
            handle,
            id,
            xy,
            size: [w, h],
            hdr: image.color == Color::Hdr10,
        };
        if let Some(hdr) = &image.hdr
            && super::api().is_some_and(|a| a.scene.is_some())
        {
            // SAFETY: the same retained capture format and bounds as the SDR probe.
            let p =
                unsafe { (api.begin)(hdr.as_raw(), job.xy.as_ptr().cast(), job.xy.len() as u32) };
            ensure!(!p.is_null(), "Nezdařilo se zadat porovnání HDR.");
            job.linear = Some(p);
        }
        Ok(job)
    }
    fn read(&self, handle: crate::av1::Handle, bpp: usize, progress: &Progress) -> Result<Vec<u8>> {
        let mut bytes = vec![0; self.xy.len() * PATCH * PATCH * bpp];
        let start = std::time::Instant::now();
        loop {
            ensure!(!progress.stop.load(Ordering::Acquire), "Měření zastaveno.");
            // SAFETY: the live handle stores the exact validated patch count.
            let status = unsafe { (self.api.poll)(handle, bytes.as_mut_ptr(), bytes.len() as u32) };
            if status == 1 {
                break;
            }
            ensure!(
                status == 0 && start.elapsed() < std::time::Duration::from_secs(2),
                "Nezdařilo se přečíst srovnávací snímek."
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        Ok(bytes)
    }
    pub fn finish(
        self,
        progress: &Progress,
        scene: Option<&image::RgbaImage>,
    ) -> Result<Comparison> {
        let rgba = self.read(self.handle, 4, progress)?;
        let linear = self.linear.map(|p| self.read(p, 8, progress)).transpose()?;
        measure_pixels(
            self.id,
            self.size,
            self.hdr,
            &self.xy,
            &rgba,
            linear.as_deref(),
            scene,
        )
    }
}

pub(super) fn compare(
    id: u32,
    image: &Surface,
    progress: &Progress,
    scene: Option<&image::RgbaImage>,
) -> Result<Comparison> {
    ensure!(!progress.stop.load(Ordering::Acquire), "Měření zastaveno.");
    let [w, h] = image.size.map(|v| v as u32);
    ensure!(id >= 4 && w >= COLS * PATCH as u32 && h >= ROWS * PATCH as u32);
    let copy = api()
        .and_then(|a| a.patches)
        .context("Pro porovnání obrazu aktualizuj BitWave.Media.dll.")?;
    let xy = patches(w, h);
    let mut rgba = vec![0u8; xy.len() * PATCH * PATCH * 4];
    // SAFETY: the retained surface and both owned buffers stay alive across
    // the single diagnostic call. The bridge validates the bounds and lengths.
    let ok = unsafe {
        copy(
            image.raw.as_raw(),
            xy.as_ptr().cast(),
            xy.len() as u32,
            rgba.as_mut_ptr(),
            rgba.len() as u32,
        )
    };
    ensure!(ok == 1, "Čtení testovacích vzorků obrazu se nezdařilo.");
    measure_pixels(
        id,
        [w, h],
        image.color == Color::Hdr10,
        &xy,
        &rgba,
        None,
        scene,
    )
}

#[test]
fn fp16_probes_measure_linear_light_and_reject_invalid_values() {
    assert_eq!(fp16(&0x3c00u16.to_le_bytes()), Some(1.));
    assert_eq!(fp16(&0xc000u16.to_le_bytes()), Some(-2.));
    assert_eq!(fp16(&0x7c00u16.to_le_bytes()), None);
    let scene = image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]));
    let samples = 0x3c00u16.to_le_bytes().repeat(4 * 64);
    let m = measure_pixels(
        super::SCENE_PATTERN,
        [1920, 1080],
        true,
        &[[0, 0]],
        &[0; 256],
        Some(&samples),
        Some(&scene),
    )
    .unwrap();
    assert!(m.hdr_luma_mae_nits.unwrap() < 0.00001);
    assert_eq!(m.hdr_peak_nits, Some(80.));
    assert!(m.mean_abs_rgb > 200.);
}

#[test]
fn text_comparison_detects_erased_strokes() {
    let id = TEXT_PATTERN + 4;
    let coords = [[0, 1016]];
    let mut pixels = Vec::new();
    for y in 1016..1024 {
        for x in 0..8 {
            pixels.extend(reference(id, 1920, 1080, x, y, false));
            pixels.push(255);
        }
    }
    let good = score(id, 1920, 1080, false, &coords, &pixels);
    assert_eq!(good.text_accuracy_percent, Some(100.));
    pixels.fill(0);
    assert!(
        score(id, 1920, 1080, false, &coords, &pixels)
            .text_accuracy_percent
            .unwrap()
            < 80.
    );
}

#[test]
fn patch_reference_and_decibel_scale() {
    let xy = patches(3840, 2160);
    assert_eq!(xy.len(), 576);
    assert!(xy.iter().all(|[x, y]| *x + 8 <= 3840 && *y + 8 <= 2160));
    assert_eq!(reference(4, 3840, 2160, 0, 0, false), [20, 235, 194]);
    assert_eq!(reference(4, 3840, 2160, 16, 0, false), [250, 112, 8]);
    let coords = [[0, 0]];
    let mut patch = [20, 235, 194, 255].repeat(64);
    assert!(
        score(4, 3840, 2160, false, &coords, &patch)
            .psnr_db
            .is_none()
    );
    for x in patch.as_chunks_mut::<4>().0 {
        x[0] += 1;
        x[1] += 1;
        x[2] += 1;
    }
    let s = score(4, 3840, 2160, false, &coords, &patch);
    assert!((s.psnr_db.unwrap() - 48.1308).abs() < 0.001);
    assert_eq!(s.mean_abs_rgb, 1.);
}
