//! Shared Fluent action menus. Callers own the anchor, commands and permission checks.
use super::*;

pub(super) const WIDTH: f32 = 212.;
const HEIGHT: f32 = 31.;
const LABEL_X: f32 = 36.;

pub(super) fn open_at(ui: &Ui, popup: Id, pos: Pos2) {
    ui.data_mut(|d| d.insert_temp(popup.with("anchor"), pos));
    Popup::open_id(ui.ctx(), popup);
}

// Position beside the target when possible, keeping its highlight and text visible.
pub(super) fn show(ui: &Ui, popup: Id, area: Rect, body: impl FnOnce(&mut Ui)) {
    if ui.is_enabled()
        && ui.rect_contains_pointer(area)
        && ui.input(|i| i.pointer.secondary_clicked())
    {
        let pointer = ui
            .input(|i| i.pointer.interact_pos())
            .unwrap_or(area.center());
        let screen = ui.ctx().content_rect();
        let x = if screen.right() - area.right() >= WIDTH + 24. {
            area.right() + 4.
        } else if area.left() - screen.left() >= WIDTH + 24. {
            area.left() - WIDTH - 20.
        } else {
            pointer.x
        };
        open_at(ui, popup, pos2(x, pointer.y));
    }
    if !Popup::is_id_open(ui.ctx(), popup) {
        return;
    }
    if !ui.is_enabled() {
        Popup::close_id(ui.ctx(), popup);
        return;
    }
    let pos = ui
        .data(|d| d.get_temp::<Pos2>(popup.with("anchor")))
        .unwrap_or(area.center());
    let menu = Popup::new(popup, ui.ctx().clone(), pos, ui.layer_id())
        .open_memory(None)
        .layout(Layout::top_down_justified(Align::Min));
    surface(ui, menu, WIDTH, body);
}

pub(super) fn background() -> Color32 {
    swatch().panel.lerp_to_gamma(swatch().accent, 0.027)
}

pub(super) fn frame(ui: &Ui) -> Frame {
    Frame::popup(ui.style()).corner_radius(8).fill(background())
}

pub(super) fn layout(ui: &mut Ui, width: f32) {
    ui.set_width(width);
    ui.spacing_mut().item_spacing.y = 2.;
    // egui constructs child menus from their parent's visuals.
    ui.visuals_mut().menu_corner_radius = 8.into();
    ui.visuals_mut().window_fill = background();
}

pub(super) fn surface(ui: &Ui, popup: Popup<'_>, width: f32, body: impl FnOnce(&mut Ui)) {
    let width = width.min((ui.ctx().content_rect().width() - 24.).max(1.));
    popup.width(width).frame(frame(ui)).show(|ui| {
        layout(ui, width);
        body(ui);
    });
}

pub(super) fn row(ui: &mut Ui, glyph: Icon, label: &str, danger: bool) -> Response {
    draw_row(ui, glyph, label, danger, false, Some(""))
}

pub(super) fn action_row(
    ui: &mut Ui,
    glyph: Icon,
    label: &str,
    selected: bool,
    hint: &str,
) -> Response {
    draw_row(ui, glyph, label, false, selected, Some(hint))
}

// A submenu reserves the trailing slot for its direction indicator.
fn draw_row(
    ui: &mut Ui,
    glyph: Icon,
    label: &str,
    danger: bool,
    selected: bool,
    hint: Option<&str>,
) -> Response {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::click());
    let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    let s = swatch();
    let accent = if danger { ROSE } else { s.accent };
    let base = if selected {
        s.selected
    } else {
        Color32::TRANSPARENT
    };
    let (fill, border) = controls::interaction_tinted(&hit, base, Color32::TRANSPARENT, accent);
    ui.painter()
        .rect(r, 5, fill, Stroke::new(1_f32, border), StrokeKind::Inside);
    controls::reveal(ui.painter(), &hit, r);
    let ink =
        if danger || selected || hit.hovered() || hit.has_focus() || matches!(glyph, Icon::Check) {
            accent
        } else {
            s.text
        };
    icon(ui.painter(), r.left_center() + vec2(17., 0.), glyph, accent);
    let mut job = epaint::text::LayoutJob::simple_singleline(
        label.to_owned(),
        FontId::proportional(14.),
        ink,
    );
    let reserved = match hint {
        None => 18.,
        Some("") => 0.,
        Some(hint) => {
            ui.painter()
                .text(
                    r.right_center() - vec2(7., 0.),
                    Align2::RIGHT_CENTER,
                    hint,
                    FontId::proportional(12.),
                    s.sub,
                )
                .width()
                + 10.
        }
    };
    job.wrap.max_width = (r.width() - LABEL_X - 6. - reserved).max(1.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    let abbreviated = galley.elided;
    ui.painter().galley(
        r.left_center() + vec2(LABEL_X, -galley.size().y / 2.),
        galley,
        ink,
    );
    if abbreviated {
        hit.on_hover_text(label)
    } else {
        hit
    }
}

pub(super) fn item(ui: &mut Ui, glyph: Icon, label: &str) -> bool {
    row(ui, glyph, label, false).clicked()
}

pub(super) fn submenu(
    ui: &mut Ui,
    glyph: Icon,
    label: &str,
    width: f32,
    body: impl FnOnce(&mut Ui),
) {
    let hit = draw_row(ui, glyph, label, false, false, None);
    let child = eframe::egui::containers::menu::SubMenu::new().show(ui, &hit, |ui| {
        layout(ui, width);
        body(ui);
    });
    let left = child.is_some_and(|c| c.response.rect.center().x < hit.rect.center().x);
    let at = hit.rect.right_center() - vec2(13., 0.);
    let dx = if left { -2.5 } else { 2.5 };
    ui.painter().add(Shape::convex_polygon(
        vec![at + vec2(-dx, -4.), at + vec2(dx, 0.), at + vec2(-dx, 4.)],
        swatch().text,
        Stroke::NONE,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_has_its_own_space_even_when_the_label_is_truncated() {
        let ctx = Context::default();
        let label = "Vložit přílohu ze schránky";
        let input = RawInput {
            screen_rect: Some(rect(0., 0., 174., 120.)),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                layout(ui, 174.);
                let paste = action_row(ui, Icon::Image, label, true, "Ctrl+V");
                let remove = row(ui, Icon::Trash, "Smazat", true);
                assert_eq!(paste.rect.width(), 174.);
                assert_eq!(paste.rect.size(), remove.rect.size());
                assert_eq!(paste.rect.height(), HEIGHT);
            });
        });
        let text = |s: &str| {
            output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    Shape::Text(t) if t.galley.text() == s => Some(t),
                    _ => None,
                })
                .unwrap()
        };
        let name = text(label);
        assert!(name.galley.elided);
        assert!(name.pos.x + name.galley.size().x < text("Ctrl+V").pos.x);
        assert_eq!(name.pos.x, text("Smazat").pos.x);
        assert_eq!(text("Smazat").fallback_color, ROSE);
    }
}
