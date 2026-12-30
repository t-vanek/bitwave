//! Pointer-local Fluent light. One small vertex grid on the hovered button,
//! no texture, clock, animation state or repaint requests.
use super::*;

pub fn reveal(p: &Painter, hit: &Response, bounds: Rect) {
    if hit.hovered() {
        p.add(reveal_shape(hit, bounds));
    }
}

pub fn reveal_shape(hit: &Response, bounds: Rect) -> Shape {
    light(hit, bounds, false)
}

pub fn reveal_circle(p: &Painter, hit: &Response, center: Pos2, radius: f32) {
    if hit.hovered() {
        p.add(light(
            hit,
            Rect::from_center_size(center, Vec2::splat(2. * radius)),
            true,
        ));
    }
}

fn light(hit: &Response, bounds: Rect, circle: bool) -> Shape {
    if !hit.enabled() || hit.is_pointer_button_down_on() || hit.clicked() {
        return Shape::Noop;
    }
    let Some(at) = hit.hover_pos() else {
        return Shape::Noop;
    };
    if !bounds.contains(at)
        || !hit.interact_rect.contains(at)
        || hit.ctx.style().animation_time == 0.
    {
        return Shape::Noop;
    }
    // Keep the frame outside the lit area, even when clipped by a scroll view.
    let radius = (bounds.width().min(3. * bounds.height()) * 0.72).clamp(34., 94.);
    let patch = bounds
        .shrink(1.)
        .intersect(hit.interact_rect)
        .intersect(Rect::from_center_size(at, Vec2::splat(2. * radius)));
    if !patch.is_positive() {
        return Shape::Noop;
    }
    let tint = Color32::WHITE.lerp_to_gamma(swatch().accent, 0.18);
    let mut mesh = Mesh::default();
    const N: u32 = 12;
    mesh.vertices.reserve(((N + 1) * (N + 1)) as usize);
    mesh.indices.reserve((6 * N * N) as usize);
    for row in 0..=N {
        let y = lerp(patch.y_range(), row as f32 / N as f32);
        for col in 0..=N {
            let x = lerp(patch.x_range(), col as f32 / N as f32);
            let mut point = pos2(x, y);
            if circle {
                let delta = point - bounds.center();
                let inner = bounds.width() * 0.5 - 1.;
                if delta.length_sq() > inner * inner {
                    point = bounds.center() + delta.normalized() * inner;
                }
            }
            let falloff = (1. - (point - at).length_sq() / (radius * radius)).max(0.);
            mesh.colored_vertex(
                point,
                tint.gamma_multiply(0.15 * falloff * falloff * falloff),
            );
            if row < N && col < N {
                let i = row * (N + 1) + col;
                let below = i + N + 1;
                mesh.add_triangle(i, i + 1, below);
                mesh.add_triangle(i + 1, below + 1, below);
            }
        }
    }
    Shape::mesh(mesh)
}
