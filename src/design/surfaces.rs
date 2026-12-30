//! Geometry, focus and elevation shared by the desktop and its dialogs.
use super::*;
use eframe::egui::containers::modal::ModalResponse;

pub fn radius(legacy: u8) -> u8 {
    if swatch().fluent {
        legacy.min(2)
    } else {
        legacy
    }
}

pub fn window_frame() -> Frame {
    let c = swatch();
    Frame::new()
        .fill(if c.fluent { c.bg } else { c.panel })
        .shadow(window_shadow())
        .corner_radius(radius(16))
        .stroke(Stroke::new(1_f32, c.border))
}

pub fn window_modal(id: Id, padding: i8) -> Modal {
    let modal = Modal::new(id).frame(window_frame().inner_margin(padding));
    if swatch().fluent {
        modal.backdrop_color(Color32::from_rgba_unmultiplied(3, 7, 12, 156))
    } else {
        modal
    }
}

pub fn glass_header(ui: &Ui, r: Rect) {
    if swatch().fluent {
        ui.painter().add(acrylic::header_light(ui, r));
    }
}

pub fn navigation_row(p: &Painter, r: Rect, hit: &Response, selected: bool) {
    let c = swatch();
    let base = if selected {
        Color32::from_white_alpha(31)
    } else {
        Color32::TRANSPARENT
    };
    let (fill, edge) = controls::interaction(hit, base, Color32::TRANSPARENT);
    panel(p, r, 1, fill, edge);
    controls::reveal(p, hit, r);
    if selected {
        p.rect_filled(
            rect(r.left(), r.top() + 2., 3., r.height() - 4.),
            0,
            c.accent,
        );
    }
}

/// Keep egui's backdrop, Escape handling, focus and modal stacking intact.
pub struct Dialog(pub Id);
impl Dialog {
    pub fn show<R>(self, ctx: &Context, body: impl FnOnce(&mut Ui) -> R) -> ModalResponse<R> {
        const PAD: i8 = 22;
        window_modal(self.0, PAD).show(ctx, |ui| {
            if !swatch().fluent {
                return body(ui);
            }
            // The final width depends on the contents. Reserve the paint
            // order before laying them out so the light stays behind text.
            let painter = ui.painter().clone();
            let light = painter.add(Shape::Noop);
            let result = body(ui);
            let r = ui.min_rect().expand(f32::from(PAD) - 1.);
            let header = r.with_max_y((r.top() + 94.).min(r.bottom()));
            painter.set(light, acrylic::header_light(ui, header));
            painter.rect_filled(rect(r.left(), r.top(), r.width(), 2.), 0, swatch().accent);
            result
        })
    }
}

pub fn fluent_tab(ui: &mut Ui, r: Rect, label: &str, active: bool) -> Response {
    let hit = ui.allocate_rect(r, Sense::click());
    paint_tab(ui, r, hit, label, active, None)
}

fn paint_tab(
    ui: &Ui,
    r: Rect,
    hit: Response,
    label: &str,
    active: bool,
    glyph: Option<Icon>,
) -> Response {
    let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
    hit.widget_info(|| {
        WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), active, label)
    });
    let c = swatch();
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let (fill, edge) = controls::interaction(&hit, Color32::TRANSPARENT, Color32::TRANSPARENT);
    panel(&p, r, 2, fill, edge);
    controls::reveal(&p, &hit, r);
    let color = if active {
        c.accent
    } else if hit.hovered() {
        c.text
    } else {
        c.sub
    };
    let galley = p.layout_no_wrap(label.to_owned(), display_font(&p, 15.), color);
    // Drop the decorative icon before clipping a label at larger text scales.
    let glyph = glyph.filter(|_| galley.size().x + 33. <= r.width());
    let gap = if glyph.is_some() { 25. } else { 0. };
    let width = galley.size().x + gap;
    let left = r.center().x - width * 0.5;
    if let Some(g) = glyph {
        icon(&p, pos2(left + 9., r.center().y), g, color);
    }
    p.galley(
        pos2(left + gap, r.center().y - galley.size().y * 0.5 - 1.),
        galley,
        color,
    );
    if active {
        let w = (width + 14.).min(r.width() - 6.).max(1.);
        p.rect_filled(
            rect(r.center().x - w / 2., r.bottom() - 3., w, 3.),
            0,
            c.accent,
        );
    }
    hit
}

pub fn icon_tab_button(
    ui: &mut Ui,
    width: f32,
    label: &str,
    glyph: Icon,
    active: bool,
) -> Response {
    if !swatch().fluent {
        return tab_button(ui, width, label, active);
    }
    let (r, hit) = ui.allocate_exact_size(vec2(width, 34.), Sense::click());
    paint_tab(ui, r, hit, label, active, Some(glyph))
}

pub fn tab_button(ui: &mut Ui, width: f32, label: &str, active: bool) -> Response {
    let c = swatch();
    if c.fluent {
        let (r, hit) = ui.allocate_exact_size(vec2(width, 34.), Sense::click());
        paint_tab(ui, r, hit, label, active, None)
    } else {
        ui.add_sized([width, 34.], controls::choice(label, active))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fluent_windows_share_the_backdrop_and_release_it_when_disabled() {
        let ctx = Context::default();
        let draw = |scheme, intensity, phase| {
            activate(Appearance {
                scheme,
                acrylic: intensity,
                ..Default::default()
            });
            ctx.run(RawInput::default(), |ctx| {
                set_aurora_phase(ctx, phase);
                CentralPanel::default().show(ctx, |ui| {
                    if swatch().fluent {
                        acrylic_panel(ui, rect(0., 0., 180., 510.));
                    }
                    glass_header(ui, rect(200., 0., 460., 82.));
                });
                Dialog(Id::new("test-modal")).show(ctx, |ui| {
                    ui.set_min_size(vec2(300., 200.));
                    ui.heading("Dialog");
                });
            })
        };
        let first = draw(Scheme::Fluent, 80, Some(0.));
        let textures = |out: &FullOutput| {
            out.textures_delta
                .set
                .iter()
                .filter(|(_, delta)| delta.image.size() == [208, 672])
                .map(|(id, _)| *id)
                .collect::<Vec<_>>()
        };
        let ids = textures(&first);
        assert_eq!(ids.len(), 1);
        let next = draw(Scheme::Fluent, 80, Some(1.));
        assert!(textures(&next).is_empty());
        assert!(
            next.shapes
                .iter()
                .filter(|s| matches!(&s.shape, Shape::Mesh(m) if m.texture_id==ids[0]))
                .count()
                >= 3
        );
        // The tint changes on a live palette switch without replacing the
        // mask, including transitions between static and moving backgrounds.
        for scheme in Scheme::ALL {
            for phase in [None, Some(1.5)] {
                let frame = draw(scheme, 80, phase);
                let tint = swatch().glow.gamma_multiply(0.8);
                assert!(textures(&frame).is_empty());
                assert!(!frame.textures_delta.free.contains(&ids[0]));
                assert!(
                    frame.shapes.iter().any(|s| match &s.shape {
                        Shape::Mesh(m) =>
                            m.texture_id == ids[0] && m.vertices.iter().all(|v| v.color == tint),
                        _ => false,
                    }),
                    "{scheme:?}, {phase:?}"
                );
            }
        }
        let off = draw(Scheme::Fluent, 0, None);
        assert!(textures(&off).is_empty());
        assert!(off.textures_delta.free.contains(&ids[0]));
        assert_eq!(radius(16), 2);
        assert_eq!(textures(&draw(Scheme::Emerald, 80, None)).len(), 1);
        assert_eq!(radius(16), 2);
    }
}
