//! Shared visual language and navigation for the settings dialog.
use super::*;

const PAGES: [(Tab, &str, Icon); 12] = [
    (Tab::Voice, "Zvuk", Icon::Speaker),
    (Tab::Sharing, "Sdílení obrazovky", Icon::Display),
    (Tab::Chat, "Chat a zprávy", Icon::Chat),
    (Tab::Notifications, "Oznámení a pohyb", Icon::Bell),
    (Tab::Shortcuts, "Klávesové zkratky", Icon::Keyboard),
    (Tab::Identity, "Identita", Icon::Shield),
    (Tab::Security, "Zabezpečení", Icon::Shield),
    (Tab::Network, "Síť uzlů", Icon::Network),
    (Tab::Storage, "Úložiště", Icon::Storage),
    (Tab::Updates, "Aktualizace", Icon::Update),
    (Tab::Look, "Vzhled", Icon::Image),
    (Tab::Performance, "Výkon videa", Icon::Performance),
];

pub(super) fn style(ui: &mut Ui) {
    ui.spacing_mut().item_spacing = vec2(8., 8.);
    ui.spacing_mut().button_padding = vec2(11., 7.);
    ui.spacing_mut().interact_size.y = 22.;
    ui.spacing_mut().slider_width = 220.;
    let scroll = &mut ui.spacing_mut().scroll;
    scroll.floating_width = 5.;
    scroll.dormant_handle_opacity = 0.78;
    scroll.dormant_background_opacity = 0.15;
    ui.style_mut()
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(14.));
    ui.style_mut()
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(14.));
}

pub(super) fn card<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width();
    Frame::new()
        .fill(if swatch().fluent {
            swatch().panel
        } else {
            swatch().card
        })
        .corner_radius(radius(12))
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width((width - 32.).max(1.));
            if ui.layout().horizontal_justify() {
                ui.with_layout(Layout::top_down(Align::Min), body).inner
            } else {
                body(ui)
            }
        })
        .inner
}
pub(super) fn heading(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).color(swatch().text).size(16.).strong());
}
pub(super) fn hint(ui: &mut Ui, description: &str) {
    ui.label(RichText::new(description).size(13.).color(swatch().sub));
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
        if response.hovered() {
            swatch().accent
        } else {
            swatch().text
        },
    );
    let track = Rect::from_center_size(at, vec2(38., 22.));
    p.rect_filled(track, 11, swatch().border.lerp_to_gamma(swatch().accent, t));
    if t < 0.5 {
        p.rect_stroke(
            track,
            11,
            Stroke::new(1_f32, swatch().sub),
            StrokeKind::Inside,
        );
    }
    if response.has_focus() {
        p.rect_stroke(
            track.expand(3.),
            15,
            Stroke::new(1_f32, IRIS),
            StrokeKind::Outside,
        );
    }
    p.circle_filled(
        at + vec2(16. * t - 8., 0.),
        8.,
        swatch().text.lerp_to_gamma(swatch().ink, t),
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub(super) fn switch_at(ui: &mut Ui, r: Rect, value: &mut bool, label: &str) -> Response {
    let mut row = ui.new_child(UiBuilder::new().max_rect(r).id_salt(label));
    switch(&mut row, value, label)
}
pub(super) fn app_shell(ui: &mut Ui, tab: &mut Tab) -> (Rect, Rect, bool) {
    style(ui);
    let bounds = ui.ctx().content_rect().size() - vec2(0., caption::reserved(ui.ctx()));
    let size = (bounds - vec2(40., 40.)).min(vec2(980., 704.));
    let (all, _) = ui.allocate_exact_size(size, Sense::hover());
    let left = if size.x < 880. { 188. } else { 210. };
    let side = Rect::from_min_size(all.min, vec2(left, size.y));
    let p = ui.painter().clone();
    let c = swatch();
    if c.fluent {
        acrylic_panel(ui, side);
        p.rect_filled(side, 0, Color32::from_black_alpha(42));
    } else {
        p.rect_filled(
            side,
            CornerRadius {
                nw: 16,
                sw: 16,
                ..Default::default()
            },
            c.input,
        );
    }
    p.vline(
        side.right(),
        side.y_range(),
        Stroke::new(1_f32, swatch().border),
    );
    let x = side.left() + 24.;
    icon(
        &p,
        pos2(x + 7., side.top() + 36.),
        Icon::AppSettings,
        swatch().accent,
    );
    text(
        &p,
        x + 27.,
        side.top() + 35.,
        "Nastavení",
        20.,
        swatch().text,
    );
    let mut y = side.top() + 77.;
    let spacing = ((size.y - 173.) / PAGES.len() as f32).clamp(26., 45.);
    for (i, (page, name, glyph)) in PAGES.iter().copied().enumerate() {
        if let Some(group) = match i {
            0 => Some("KOMUNIKACE"),
            5 => Some("PROFIL"),
            7 => Some("APLIKACE"),
            _ => None,
        } {
            text(&p, x, y, group, 13., if c.fluent { c.text } else { c.sub });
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
        let color = if c.fluent {
            c.text
        } else if active {
            swatch().accent
        } else if response.hovered() {
            swatch().text
        } else {
            Color32::from_rgb(200, 209, 228)
        };
        if c.fluent {
            navigation_row(&p, r, &response, active);
        } else if active || response.hovered() {
            p.rect_filled(
                r,
                9,
                if active {
                    swatch().selected
                } else {
                    swatch().field
                },
            );
        }
        if !c.fluent && response.has_focus() {
            p.rect_stroke(r, 9, Stroke::new(1_f32, IRIS), StrokeKind::Inside);
        }
        let at = r.left_center() + vec2(20., 0.);
        let glyph_color = if c.fluent && active { c.accent } else { color };
        if page == Tab::Security {
            let line = Stroke::new(1.7_f32, glyph_color);
            p.circle_stroke(at - vec2(0., 4.), 4.5, line);
            let lock = Rect::from_center_size(at + vec2(0., 3.), vec2(13., 10.));
            p.rect(
                lock,
                2,
                if active {
                    swatch().selected
                } else if response.hovered() {
                    swatch().field
                } else {
                    swatch().input
                },
                line,
                StrokeKind::Middle,
            );
            p.circle_filled(lock.center(), 1.3, glyph_color);
        } else {
            icon(&p, at, glyph, glyph_color);
        }
        text(&p, r.left() + 39., r.center().y, name, 14., color);
        y += spacing;
        if i == 4 || i == 6 {
            y += 18.;
        }
    }
    let pad = if size.x < 880. { 18. } else { 26. };
    let start = side.right() + pad;
    let title = PAGES.iter().find(|p| p.0 == *tab).unwrap().1;
    text(
        &p,
        start,
        all.top() + 35.,
        title,
        if c.fluent { 28. } else { 24. },
        c.text,
    );
    regions(ui, all.with_min_x(side.right()), pad, 70.)
}

pub(super) fn room_shell(ui: &mut Ui, title: &str) -> (Rect, Rect, bool) {
    style(ui);
    let size = (ui.ctx().content_rect().size() - vec2(28., caption::reserved(ui.ctx()) + 26.))
        .min(vec2(1100., 788.));
    let (all, _) = ui.allocate_exact_size(size, Sense::hover());
    glass_header(ui, all.with_max_y(all.top() + 62.));
    let p = ui.painter();
    let x = all.left() + 20.;
    let y = all.top() + 31.;
    icon(p, pos2(x + 10., y), Icon::Settings, swatch().accent);
    text(p, x + 32., y, "Nastavení místnosti", 20., swatch().text);
    p.vline(
        x + 232.,
        y - 11. ..=y + 11.,
        Stroke::new(1_f32, swatch().border),
    );
    fit_text(
        p,
        rect(x + 250., y - 13., all.width() - 350., 26.),
        if title.is_empty() {
            "Společný chat"
        } else {
            title
        },
        16.,
        swatch().accent,
    );
    regions(ui, all, 14., 66.)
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
    if swatch().fluent {
        let hot = close.hovered() || close.has_focus();
        if hot {
            p.rect_filled(dismiss, 2, swatch().action);
        }
        icon(
            &p,
            dismiss.center(),
            Icon::Close,
            if hot { swatch().text } else { swatch().sub },
        );
    } else {
        if close.hovered() || close.has_focus() {
            p.rect_filled(dismiss, 9, swatch().field);
        }
        center(
            &p,
            dismiss.center(),
            "×",
            23.,
            if close.hovered() {
                swatch().text
            } else {
                swatch().sub
            },
        );
    }
    let body = rect(
        start,
        all.top() + header,
        end - start,
        all.height() - header - 70.,
    );
    p.hline(
        all.x_range(),
        all.bottom() - 64.,
        Stroke::new(1_f32, swatch().border),
    );
    let footer = rect(start, all.bottom() - 50., end - start, 36.);
    (body, footer, close.clicked())
}
