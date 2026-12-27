//! Shared visual language and navigation for the settings dialog.
use super::*;

const PAGES: [(Tab, &str, Icon); 10] = [
    (Tab::Voice, "Zvuk", Icon::Speaker),
    (Tab::Sharing, "Sdílení obrazovky", Icon::Display),
    (Tab::Notifications, "Oznámení a pohyb", Icon::Bell),
    (Tab::Shortcuts, "Klávesové zkratky", Icon::Keyboard),
    (Tab::Identity, "Identita", Icon::Shield),
    (Tab::Security, "Zabezpečení", Icon::Shield),
    (Tab::Network, "Síť uzlů", Icon::Network),
    (Tab::Storage, "Úložiště", Icon::Storage),
    (Tab::Updates, "Aktualizace", Icon::Update),
    (Tab::Look, "Vzhled chatu", Icon::Image),
];

pub(super) fn style(ui: &mut Ui) {
    ui.spacing_mut().item_spacing = vec2(8., 8.);
    ui.spacing_mut().button_padding = vec2(11., 7.);
    ui.spacing_mut().interact_size.y = 22.;
    ui.spacing_mut().slider_width = 220.;
    ui.style_mut()
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(14.));
    ui.style_mut()
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(14.));
    let v = ui.visuals_mut();
    v.widgets.inactive.fg_stroke.color = TEXT;
    v.widgets.noninteractive.fg_stroke.color = SUB;
    v.selection.stroke = Stroke::new(1_f32, MINT);
    v.extreme_bg_color = INPUT;
    v.slider_trailing_fill = true;
    v.selection.bg_fill = Color32::from_rgb(44, 118, 108);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, BORDER);
    v.widgets.noninteractive.bg_fill = INPUT;
    v.widgets.inactive.bg_fill = INPUT;
    v.widgets.inactive.bg_stroke = Stroke::new(1_f32, BORDER);
    v.widgets.inactive.weak_bg_fill = ACTION;
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(53, 63, 88);
    v.widgets.hovered.bg_stroke = Stroke::new(1_f32, MINT);
    v.widgets.active.bg_stroke = Stroke::new(1_f32, MINT);
    v.widgets.active.weak_bg_fill = SELECTED;
    v.widgets.active.fg_stroke.color = MINT;
    v.widgets.inactive.corner_radius = 7.into();
    v.widgets.hovered.corner_radius = 7.into();
    v.widgets.active.corner_radius = 7.into();
    v.handle_shape = style::HandleShape::Circle;
}

pub(super) fn card<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width();
    Frame::new()
        .fill(CARD)
        .corner_radius(12)
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width((width - 32.).max(1.));
            body(ui)
        })
        .inner
}
pub(super) fn heading(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).color(TEXT).size(16.).strong());
}
pub(super) fn hint(ui: &mut Ui, description: &str) {
    ui.label(RichText::new(description).size(13.).color(SUB));
}
pub(super) fn switch(ui: &mut Ui, value: &mut bool, label: &str) -> Response {
    let w = ui.available_width();
    let (r, mut response) = ui.allocate_exact_size(vec2(w, 30.), Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *value, label));
    let t = if ui.style().animation_time == 0. {
        u8::from(*value) as f32
    } else {
        ui.ctx().animate_bool(response.id, *value)
    };
    let at = r.right_center() - vec2(19., 0.);
    let p = ui.painter();
    text(
        p,
        r.left(),
        r.center().y,
        label,
        15.,
        if response.hovered() { MINT } else { TEXT },
    );
    let track = Rect::from_center_size(at, vec2(38., 22.));
    p.rect_filled(
        track,
        11,
        Color32::from_rgb(70, 80, 103).lerp_to_gamma(MINT, t),
    );
    if response.has_focus() {
        p.rect_stroke(
            track.expand(3.),
            15,
            Stroke::new(1_f32, IRIS),
            StrokeKind::Outside,
        );
    }
    p.circle_filled(at + vec2(16. * t - 8., 0.), 8., TEXT.lerp_to_gamma(INK, t));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub(super) fn switch_at(ui: &mut Ui, r: Rect, value: &mut bool, label: &str) -> Response {
    let mut row = ui.new_child(UiBuilder::new().max_rect(r).id_salt(label));
    switch(&mut row, value, label)
}
pub(super) fn app_shell(ui: &mut Ui, tab: &mut Tab) -> (Rect, Rect, bool) {
    style(ui);
    let bounds = ui.ctx().content_rect().size();
    let size = (bounds - vec2(40., 40.)).min(vec2(980., 704.));
    let (all, _) = ui.allocate_exact_size(size, Sense::hover());
    let left = if size.x < 880. { 188. } else { 210. };
    let side = Rect::from_min_size(all.min, vec2(left, size.y));
    let p = ui.painter().clone();
    p.rect_filled(
        side,
        CornerRadius {
            nw: 16,
            sw: 16,
            ..Default::default()
        },
        INPUT,
    );
    p.vline(side.right(), side.y_range(), Stroke::new(1_f32, BORDER));
    let x = side.left() + 24.;
    icon(&p, pos2(x + 7., side.top() + 36.), Icon::AppSettings, MINT);
    text(&p, x + 27., side.top() + 35., "Nastavení", 20., TEXT);
    let mut y = side.top() + 77.;
    let spacing = ((size.y - 177.) / PAGES.len() as f32).clamp(34., 45.);
    for (i, (page, name, glyph)) in PAGES.iter().copied().enumerate() {
        if let Some(group) = match i {
            0 => Some("KOMUNIKACE"),
            4 => Some("PROFIL"),
            6 => Some("APLIKACE"),
            _ => None,
        } {
            text(&p, x, y, group, 11.5, SUB);
            y += 16.;
        }
        let r = rect(side.left() + 12., y, left - 24., spacing - 3.);
        let response = ui
            .interact(r, ui.id().with(("page", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if response.clicked() {
            *tab = page;
        }
        let active = *tab == page;
        response
            .widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, name));
        let color = if active {
            MINT
        } else if response.hovered() {
            TEXT
        } else {
            Color32::from_rgb(200, 209, 228)
        };
        if active || response.hovered() {
            p.rect_filled(r, 9, if active { SELECTED } else { FIELD });
        }
        if response.has_focus() {
            p.rect_stroke(r, 9, Stroke::new(1_f32, IRIS), StrokeKind::Inside);
        }
        let at = r.left_center() + vec2(20., 0.);
        if page == Tab::Security {
            let line = Stroke::new(1.7_f32, color);
            p.circle_stroke(at - vec2(0., 4.), 4.5, line);
            let lock = Rect::from_center_size(at + vec2(0., 3.), vec2(13., 10.));
            p.rect(
                lock,
                2,
                if active {
                    SELECTED
                } else if response.hovered() {
                    FIELD
                } else {
                    INPUT
                },
                line,
                StrokeKind::Middle,
            );
            p.circle_filled(lock.center(), 1.3, color);
        } else {
            icon(&p, at, glyph, color);
        }
        text(&p, r.left() + 39., r.center().y, name, 14., color);
        y += spacing;
        if i == 3 || i == 5 {
            y += 18.;
        }
    }
    let pad = if size.x < 880. { 18. } else { 26. };
    let start = side.right() + pad;
    let title = PAGES.iter().find(|p| p.0 == *tab).unwrap().1;
    text(&p, start, all.top() + 35., title, 24., TEXT);
    regions(ui, all.with_min_x(side.right()), pad, 70.)
}

pub(super) fn room_shell(ui: &mut Ui, title: &str) -> (Rect, Rect, bool) {
    style(ui);
    let size = (ui.ctx().content_rect().size() - vec2(40., 40.)).min(vec2(760., 704.));
    let (all, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    let x = all.left() + 24.;
    let y = all.top();
    let badge = rect(x, y + 20., 44., 44.);
    p.rect_filled(badge, 12, SELECTED);
    icon(p, badge.center(), Icon::Settings, MINT);
    text(p, x + 58., y + 30., "Nastavení místnosti", 22., TEXT);
    let name = rect(x + 58., y + 44., all.width() - 172., 23.);
    fit_text(
        p,
        name,
        if title.is_empty() {
            "Společný chat"
        } else {
            title
        },
        14.,
        MINT,
    );
    regions(ui, all, 24., 84.)
}

fn regions(ui: &mut Ui, all: Rect, pad: f32, header: f32) -> (Rect, Rect, bool) {
    let p = ui.painter().clone();
    let start = all.left() + pad;
    let end = all.right() - pad;
    let dismiss = rect(end - 32., all.top() + 20., 32., 32.);
    let close = ui
        .interact(dismiss, ui.id().with("close"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Zavřít (Esc)");
    close.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Zavřít"));
    if close.hovered() || close.has_focus() {
        p.rect_filled(dismiss, 9, FIELD);
    }
    center(
        &p,
        dismiss.center(),
        "×",
        23.,
        if close.hovered() { TEXT } else { SUB },
    );
    let body = rect(
        start,
        all.top() + header,
        end - start,
        all.height() - header - 70.,
    );
    p.hline(
        all.x_range(),
        all.bottom() - 64.,
        Stroke::new(1_f32, BORDER),
    );
    let footer = rect(start, all.bottom() - 50., end - start, 36.);
    (body, footer, close.clicked())
}
