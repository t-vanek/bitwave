//! Two translucent curtains of light. No per-frame textures or random flicker.
use eframe::egui::{Color32, Mesh, Rect, pos2};
use std::f32::consts::TAU;

// Height above the lower edge, brightness, and how far the light shifts
// towards the cooler tip. A thin luminous rim dissolves into much taller rays.
const PROFILE: [(f32, f32, f32); 12] = [
    (-0.20, 0., 0.1),
    (-0.08, 0.07, 0.1),
    (-0.028, 0.18, 0.),
    (-0.010, 0.43, 0.),
    (0., 1., 0.),
    (0.014, 0.78, 0.04),
    (0.09, 0.61, 0.11),
    (0.20, 0.44, 0.21),
    (0.36, 0.30, 0.45),
    (0.56, 0.18, 0.77),
    (0.78, 0.068, 1.),
    (1., 0., 1.),
];

pub(super) fn smooth(x: f32) -> f32 {
    let v = x.clamp(0., 1.);
    v * v * (3. - 2. * v)
}

// Keep the luminous edge a true sine. The independent folds and shimmer
// belong to the rays above it, so they cannot make the waveform jitter.
fn sine_edge(x: f32, phase: f32, back: bool) -> f32 {
    if back {
        0.50 + 0.155 * (TAU * 1.65 * (x - 0.5) + 1.25 + 0.86 * phase.sin()).sin()
    } else {
        0.615 + 0.187 * (TAU * 2.12 * (x - 0.5) - phase - 0.45).sin()
    }
}

/// Both binaries share the light profile, fold motion and color interpolation.
/// The caller controls the silhouette's position, palette and text protection.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Waveform {
    pub phase: f32,
    pub gain: f32,
    pub amplitude: f32,
    pub dark: bool,
    pub accent: Option<Color32>,
}

impl Waveform {
    pub fn mesh(self, area: Rect, cols: u32, mask: impl Fn(f32, f32) -> f32) -> Mesh {
        let Self {
            phase,
            gain,
            amplitude,
            dark,
            accent,
        } = self;
        let mut mesh = Mesh::default();
        let rows = PROFILE.len() as u32;
        mesh.vertices.reserve((2 * (cols + 1) * rows) as usize);
        mesh.indices.reserve((12 * cols * (rows - 1)) as usize);
        for back in [true, false] {
            let (rim, middle, sky) = match (dark, back) {
                (true, true) => ([70, 212, 255], [108, 128, 255], [202, 104, 255]),
                (true, false) => ([148, 255, 205], [18, 245, 158], [53, 161, 255]),
                (false, true) => ([24, 138, 182], [76, 111, 200], [153, 93, 207]),
                (false, false) => ([7, 133, 117], [15, 196, 151], [45, 142, 213]),
            };
            let rgb = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
            let (rim, middle, sky) = (rgb(rim), rgb(middle), rgb(sky));
            let (rim, middle, sky) = if let Some(tint) = accent {
                let blend = if back { 0.55 } else { 0.90 };
                (
                    rim.lerp_to_gamma(tint, blend),
                    middle.lerp_to_gamma(tint, blend),
                    sky.lerp_to_gamma(tint, 0.45),
                )
            } else {
                (rim, middle, sky)
            };
            let offset = if back { 2.35 } else { 0. };
            let time = if back { -phase } else { phase };
            for col in 0..=cols {
                // Extend beyond both edges. Each column follows one magnetic ray.
                let x = (col as f32 / cols as f32) * 1.32 - 0.16;
                let sweep = 7.6 * x + offset + 0.72 * (time + offset).sin();
                let fold = 22. * x + 1.3 * (sweep + 0.6).sin() + 0.72 * (time - 0.5).cos();
                let pleat = 39. * x + 1.6 * fold.sin() - 0.68 * (time + sweep).cos();
                let base = if back { 0.50 } else { 0.615 };
                let edge = base + (sine_edge(x, phase, back) - base) * amplitude;
                let current = (12. * x - time + offset).cos();
                let lift = 0.62
                    + 0.15 * current
                    + 0.09 * (fold + time).sin()
                    + 0.05 * (pleat - time).cos();
                let slant = (0.5 - x) * 0.125 + 0.036 * (sweep + time).sin();
                let thread = x + 0.009 * fold.sin() + 0.0025 * pleat.cos();
                let filaments = 0.5
                    + 0.25 * (263. * thread + pleat + time * 2.).sin()
                    + 0.25 * (473. * thread - fold - time).sin();
                let bright = 0.72 + 0.195 * current + 0.077 * (fold - 2. * time).sin();
                let color = middle.lerp_to_gamma(rim, 0.46 + 0.42 * (sweep - time).sin());
                let intensity = gain * bright * if back { 0.78 } else { 1. };
                let first = mesh.vertices.len() as u32;
                for (j, &(z, value, mix)) in PROFILE.iter().enumerate() {
                    let py = edge - z * lift;
                    let px = x + z * lift * slant;
                    let fade = smooth(py / 0.18) * smooth((1. - py) / 0.16) * mask(px, py);
                    let rays = 1. + (filaments - 0.5) * smooth(z * 10.) * 1.05;
                    let tint = if z == 0. && dark {
                        color.lerp_to_gamma(Color32::WHITE, if back { 0.27 } else { 0.55 })
                    } else {
                        color.lerp_to_gamma(sky, mix)
                    };
                    mesh.colored_vertex(
                        pos2(
                            area.left() + area.width() * px,
                            area.top() + area.height() * py,
                        ),
                        tint.gamma_multiply((value * intensity * fade * rays).min(1.)),
                    );
                    if col > 0 && j > 0 {
                        let i = first + j as u32;
                        mesh.add_triangle(i - rows - 1, i - 1, i);
                        mesh.add_triangle(i - rows - 1, i, i - rows);
                    }
                }
            }
        }
        mesh
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave_travels_continuously_and_stays_within_the_sky() {
        for step in 0..=50 {
            let phase = TAU * step as f32 / 50.;
            for column in 0..=64 {
                let x = column as f32 / 64.;
                for back in [false, true] {
                    let y = sine_edge(x, phase, back);
                    assert!((0.3..0.85).contains(&y));
                    assert!((sine_edge(x, phase + TAU, back) - y).abs() < 1e-5);
                }
                // Follow a crest for a quarter period. The shimmer must not displace it.
                let next = sine_edge(x + 0.25 / 2.12, phase + TAU * 0.25, false);
                assert!((next - sine_edge(x, phase, false)).abs() < 1e-5);
            }
        }
    }
}
