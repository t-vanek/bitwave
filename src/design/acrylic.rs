//! In-app Acrylic. A single blurred aurora layer under translucent tinted glass.
//! No desktop access, frame readbacks, timers or full-window render targets.
use eframe::egui::*;

fn aurora() -> ColorImage {
    let (w, h) = (208, 672);
    let mut image = ColorImage::filled([w, h], Color32::BLACK);
    let mut seed = 0x17b3_ee43_u32;
    for row in 0..h {
        let v = row as f32 / h as f32;
        // The soft bands are the falloff of Gaussian blur, sampled directly.
        let ridge = 0.60 + 0.28 * (v * 8.5 + 0.2).sin() + 0.08 * (v * 28.).sin();
        for col in 0..w {
            let u = col as f32 / w as f32;
            let glow = |x: f32, y: f32, rx: f32, ry: f32| {
                (-((u - x) / rx).powi(2) - ((v - y) / ry).powi(2)).exp()
            };
            let haze = glow(0.13, 0.27, 0.65, 0.34) + 0.73 * glow(0.88, 0.68, 0.67, 0.22);
            let shine = 0.68 * glow(ridge, 0.17, 0.115, 0.16)
                + 0.49 * glow(0.58, 0.21, 0.23, 0.075)
                + 0.76 * glow(ridge, 0.37, 0.18, 0.11)
                + glow(0.39 + (v - 0.65) * 1.8, 0.65, 0.18, 0.068)
                + 0.30 * glow(ridge, 0.53, 0.34, 0.16);
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let grain = ((seed >> 24) as f32 - 128.) * 0.026;
            // Store coverage only. Switching schemes or dragging the accent
            // picker changes vertex colors without uploading another image.
            let coverage = (23. + haze * 58. + shine * 135. + grain * 1.4) as u8;
            image[(col, row)] = Color32::from_white_alpha(coverage);
        }
    }
    image
}

// Only the light moves. The screen-space grid, panel edges and controls are
// fixed. Sampling v in window coordinates joins the caption to the room list.
fn flowing_light(texture: TextureId, r: Rect, uv: Rect, phase: f32) -> Mesh {
    const COLS: u32 = 4;
    let rows = (uv.height() * 32.).ceil().max(1.) as u32;
    let mut mesh = Mesh::with_texture(texture);
    mesh.vertices.reserve(((rows + 1) * (COLS + 1)) as usize);
    mesh.indices.reserve((rows * COLS * 6) as usize);
    for row in 0..=rows {
        let t = row as f32 / rows as f32;
        let v = lerp(uv.y_range(), t);
        let slide = 0.10 * (8. * v + phase).sin() + 0.042 * (16. * v - 2. * phase).sin();
        let lift = 0.022 * (6. * v - phase).sin() * 4. * v * (1. - v);
        for col in 0..=COLS {
            let u = col as f32 / COLS as f32;
            mesh.vertices.push(epaint::Vertex {
                pos: pos2(lerp(r.x_range(), u), lerp(r.y_range(), t)),
                uv: pos2(u + slide * 4. * u * (1. - u), v + lift),
                color: Color32::WHITE,
            });
            if row < rows && col < COLS {
                let i = row * (COLS + 1) + col;
                let below = i + COLS + 1;
                mesh.add_triangle(i, i + 1, below);
                mesh.add_triangle(i + 1, below + 1, below);
            }
        }
    }
    mesh
}

// Modal windows can be drawn from nested editors that do not own the
// application. Publish the desktop clock once, never a timer per dialog.
pub fn set_aurora_phase(ctx: &Context, phase: Option<f32>) {
    ctx.data_mut(|d| {
        let id = Id::new("fluent-phase");
        if let Some(phase) = phase {
            d.insert_temp(id, phase);
        } else {
            d.remove::<f32>(id);
        }
        if !super::swatch().fluent || super::swatch().acrylic == 0 {
            d.remove::<TextureHandle>(Id::new("fluent-aurora"));
        }
    });
}

fn phase(ui: &Ui) -> Option<f32> {
    ui.ctx().data_mut(|d| d.get_temp(Id::new("fluent-phase")))
}

fn texture(ui: &Ui) -> Option<TextureHandle> {
    let id = Id::new("fluent-aurora");
    if super::swatch().acrylic == 0 {
        ui.ctx().data_mut(|d| d.remove::<TextureHandle>(id));
        return None;
    }
    Some(
        ui.ctx()
            .data_mut(|d| d.get_temp::<TextureHandle>(id))
            .unwrap_or_else(|| {
                let t = ui
                    .ctx()
                    .load_texture("Fluent Acrylic", aurora(), TextureOptions::LINEAR);
                ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
                t
            }),
    )
}

pub fn acrylic(ui: &Ui, r: Rect, phase: Option<f32>) {
    paint(ui, r, ui.ctx().content_rect(), phase);
}

pub fn acrylic_panel(ui: &Ui, r: Rect) {
    paint(ui, r, r, phase(ui));
}

fn paint(ui: &Ui, r: Rect, screen: Rect, phase: Option<f32>) {
    if !r.is_positive() || !ui.is_rect_visible(r) {
        return;
    }
    let Some(handle) = texture(ui) else {
        ui.painter().rect_filled(r, 0, super::swatch().panel);
        return;
    };
    let c = super::swatch();
    let tint = c.glow.gamma_multiply(f32::from(c.acrylic) / 100.);
    let v = |y: f32| ((y - screen.top()) / screen.height().max(1.)).clamp(0., 1.);
    let uv = Rect::from_min_max(pos2(0., v(r.top())), pos2(1., v(r.bottom())));
    ui.painter().rect_filled(r, 0, c.glass);
    if let Some(phase) = phase {
        let mut mesh = flowing_light(handle.id(), r, uv, phase);
        for vertex in &mut mesh.vertices {
            vertex.color = tint;
        }
        ui.painter().add(Shape::mesh(mesh));
    } else {
        ui.painter().image(handle.id(), r, uv, tint);
    }
}

// A narrow slice of the same light fades into the frame behind the title.
// The frame owns the opaque base so the accent cannot reveal content below.
pub(super) fn header_light(ui: &Ui, r: Rect) -> Shape {
    if !r.is_positive() || !ui.is_rect_visible(r) || !super::swatch().fluent {
        return Shape::Noop;
    }
    let Some(handle) = texture(ui) else {
        return Shape::Noop;
    };
    let uv = Rect::from_min_max(pos2(0., 0.10), pos2(1., 0.38));
    let mut mesh = flowing_light(handle.id(), r, uv, phase(ui).unwrap_or_default());
    let c = super::swatch();
    let intensity = f32::from(c.acrylic) / 100.;
    for v in &mut mesh.vertices {
        let fade = ((r.bottom() - v.pos.y) / r.height()).clamp(0., 1.);
        v.color = c.glow.gamma_multiply(intensity * 0.72 * fade);
    }
    Shape::mesh(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zero_intensity_does_not_allocate_an_aurora() {
        let ctx = Context::default();
        let original = super::super::Appearance {
            scheme: super::super::Scheme::Emerald,
            ..Default::default()
        };
        super::super::activate(super::super::Appearance {
            acrylic: 0,
            ..Default::default()
        });
        let result = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| acrylic(ui, ui.max_rect(), Some(1.)));
        });
        super::super::activate(original);
        assert!(
            result
                .textures_delta
                .set
                .iter()
                .all(|(_, d)| d.image.size() != [208, 672])
        );
    }
    #[test]
    fn acrylic_shares_one_texture_across_static_and_animated_frames() {
        let ctx = Context::default();
        for i in 0..3 {
            let output = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let area = ui.max_rect();
                    let phase = (i != 0).then_some(i as f32);
                    acrylic(ui, area.with_max_y(36.), phase);
                    acrylic(ui, area.with_min_y(36.), phase);
                });
            });
            assert_eq!(
                output
                    .textures_delta
                    .set
                    .iter()
                    .filter(|(_, delta)| delta.image.size() == [208, 672])
                    .count(),
                usize::from(i == 0)
            );
        }
    }

    #[test]
    fn light_moves_continuously_across_the_caption_without_moving_the_panel() {
        let id = TextureId::Managed(1);
        let area = Rect::from_min_size(pos2(60., 0.), vec2(204., 750.));
        let split = 36. / area.height();
        let sheet = |phase| {
            flowing_light(
                id,
                area.with_min_y(36.),
                Rect::from_min_max(pos2(0., split), pos2(1., 1.)),
                phase,
            )
        };
        let start = sheet(0.);
        for step in 0..=36 {
            let phase = std::f32::consts::TAU * step as f32 / 36.;
            let header = flowing_light(
                id,
                area.with_max_y(36.),
                Rect::from_min_max(Pos2::ZERO, pos2(1., split)),
                phase,
            );
            let list = sheet(phase);
            assert_eq!(
                &header.vertices[header.vertices.len() - 5..],
                &list.vertices[..5]
            );
            for (a, b) in list.vertices.iter().zip(&start.vertices) {
                assert_eq!(a.pos, b.pos);
                assert!((0. ..=1.).contains(&a.uv.x) && (0. ..=1.).contains(&a.uv.y));
                if step == 36 {
                    assert!(a.uv.distance(b.uv) < 1e-6);
                }
            }
        }
        assert_ne!(sheet(1.).vertices[2].uv, start.vertices[2].uv);
    }
}
