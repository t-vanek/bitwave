//! Shared visual language and navigation for the settings dialog.
use super::*;
pub(super) use crate::design::controls::{choice, choose, combo, primary, slider};

pub(super) fn control_style(ui: &mut Ui) {
    style(ui);
    crate::design::controls::apply(ui.style_mut());
}

pub(super) const PAGES: [(Tab, &str, Icon); 14] = [
    (Tab::Voice, "Zvuk", Icon::Speaker),
    (Tab::Sharing, "Sdílení obrazovky", Icon::Display),
    (Tab::Chat, "Chat a zprávy", Icon::Chat),
    (Tab::Notifications, "Oznámení", Icon::Bell),
    (Tab::Shortcuts, "Klávesové zkratky", Icon::Keyboard),
    (Tab::Identity, "Identita", Icon::Person),
    (Tab::Security, "Zabezpečení", Icon::Lock),
    (Tab::General, "Obecné", Icon::AppSettings),
    (Tab::Network, "Síť a připojení", Icon::Network),
    (Tab::Storage, "Úložiště", Icon::Storage),
    (Tab::Updates, "Aktualizace", Icon::Update),
    (Tab::Look, "Vzhled", Icon::Image),
    (Tab::Performance, "Výkon videa", Icon::Performance),
    (Tab::Logging, "Logování", Icon::History),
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
    heading_label(ui, title);
}
pub(super) fn heading_label(ui: &mut Ui, title: &str) -> Id {
    let r = ui.label(RichText::new(title).color(swatch().text).size(16.).strong());
    settings_nav::anchor(ui, title, r.rect);
    r.id
}

/// Reserve the same width for the editable value regardless of the number of
/// digits. Call inside the row so the spacing doesn't leak to other controls.
pub(super) fn fit_slider(ui: &mut Ui, value_width: f32, action_width: f32) {
    let remaining = ui.available_width();
    let spacing = ui.spacing_mut();
    let gaps = if action_width > 0. { 2. } else { 1. };
    spacing.interact_size.x = value_width;
    spacing.slider_width =
        (remaining - value_width - action_width - gaps * spacing.item_spacing.x).max(48.);
}

/// Keep captions on the same side of both narrow and full-width sliders.
pub(super) fn slider_row(ui: &mut Ui, title: &str, value: Slider<'_>) -> Response {
    ui.horizontal(|ui| {
        let w = ui.available_width();
        let label_width = if w < 400. { 74. } else { 158. };
        let caption = ui
            .allocate_ui_with_layout(
                vec2(label_width, TEXT_BOX_HEIGHT),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_min_width(label_width);
                    ui.label(RichText::new(title).color(swatch().sub))
                },
            )
            .inner;
        settings_nav::anchor(ui, title, caption.rect);
        fit_slider(ui, if w < 400. { 64. } else { 86. }, 0.);
        ui.add(slider(value)).labelled_by(caption.id)
    })
    .inner
}

/// Separate adjacent switch groups by more than the gap inside a switch.
pub(super) fn switch_columns(ui: &mut Ui, draw: impl FnOnce(&mut [Ui])) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 36.;
        ui.columns(2, draw);
    });
}
pub(super) fn hint(ui: &mut Ui, description: &str) {
    ui.label(RichText::new(description).size(13.).color(swatch().sub));
}
pub(super) fn control_help(hit: Response, detail: &str) {
    if hit.has_focus() {
        hit.show_tooltip_text(detail);
    } else {
        hit.on_hover_text(detail);
    }
}
pub(super) fn password(ui: &mut Ui, value: &mut String, label: &str, hint: &str) -> Response {
    let label = ui.label(label);
    ui.add(TextBox::secret(value, 256).hint(hint))
        .labelled_by(label.id)
}
pub(super) fn switch(ui: &mut Ui, value: &mut bool, label: &str) -> Response {
    toggle(
        ui,
        value,
        label,
        ui.available_width(),
        TEXT_BOX_HEIGHT,
        false,
    )
}

pub(super) fn inline_switch(ui: &mut Ui, value: &mut bool, label: &str) -> Response {
    toggle(
        ui,
        value,
        label,
        ui.max_rect().width(),
        TEXT_BOX_HEIGHT,
        true,
    )
}

fn toggle(
    ui: &mut Ui,
    value: &mut bool,
    label: &str,
    width: f32,
    height: f32,
    compact: bool,
) -> Response {
    const TRACK: f32 = 38.;
    const GAP: f32 = 12.;
    let c = swatch();
    let font = FontId::proportional(14.);
    let galley = ui.painter().layout(
        label.to_owned(),
        font,
        c.text,
        (width - TRACK - GAP).max(1.),
    );
    let need = galley.size().x + TRACK + GAP;
    let size = vec2(
        if compact { need.min(width) } else { width },
        height.max(galley.size().y + 4.),
    );
    let (r, mut response) = ui.allocate_exact_size(size, Sense::click());
    settings_nav::anchor(ui, label, r);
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
    let p = ui.painter();
    let top = r.center().y - galley.size().y * 0.5;
    p.galley(pos2(r.left(), top), galley, c.text);
    let at = r.right_center() - vec2(TRACK * 0.5, 0.);
    let track = Rect::from_center_size(at, vec2(TRACK, 20.));
    let (fill, edge) = controls::interaction(
        &response,
        c.input.lerp_to_gamma(c.accent, t),
        c.control_border().lerp_to_gamma(c.accent, t),
    );
    p.rect(
        track,
        10,
        fill,
        Stroke::new(1_f32, edge),
        StrokeKind::Inside,
    );
    if response.has_focus() {
        p.rect_stroke(
            track.expand(3.),
            14,
            Stroke::new(1.5_f32, c.accent),
            StrokeKind::Outside,
        );
    }
    p.circle_filled(
        at + vec2(18. * t - 9., 0.),
        if response.hovered() { 7. } else { 6. },
        c.text.lerp_to_gamma(c.ink, t),
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub(super) fn switch_at(ui: &mut Ui, r: Rect, value: &mut bool, label: &str) -> Response {
    let mut row = ui.new_child(UiBuilder::new().max_rect(r).id_salt(label));
    toggle(&mut row, value, label, r.width(), r.height(), false)
}

pub(super) fn error_link(ui: &mut Ui, size: [f32; 2], text: RichText) -> Response {
    controls::flat_button(ui, false, |ui| {
        ui.add_sized(size, Label::new(text).truncate().sense(Sense::click()))
            .on_hover_cursor(CursorIcon::PointingHand)
    })
}

pub(super) fn save_error(ui: &mut Ui, size: [f32; 2], summary: &str, detail: &str) {
    let hit = error_link(ui, size, RichText::new(summary).color(ROSE));
    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Label, hit.enabled(), detail));
    if hit.has_focus() || hit.clicked() {
        hit.show_tooltip_text(detail);
    } else {
        hit.on_hover_text(detail);
    }
}

pub(super) fn title(tab: Tab) -> &'static str {
    PAGES
        .iter()
        .find(|p| p.0 == tab)
        .map_or("Místnost", |p| p.1)
}
pub(super) fn page_icon(tab: Tab) -> Icon {
    PAGES
        .iter()
        .find(|p| p.0 == tab)
        .map_or(Icon::Settings, |p| p.2)
}
pub(super) fn app_shell(ui: &mut Ui, tab: &mut Tab, query: &mut String) -> (Rect, Rect, bool) {
    control_style(ui);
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
    let spacing = ((size.y - 171.) / PAGES.len() as f32).clamp(24., 42.);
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
            if *tab == page {
                query.clear();
            }
            *tab = page;
        }
        let active = *tab == page;
        response.widget_info(|| {
            WidgetInfo::selected(
                WidgetType::SelectableLabel,
                response.enabled(),
                active,
                name,
            )
        });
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
        } else {
            let base = if active {
                c.selected
            } else {
                Color32::TRANSPARENT
            };
            let (fill, edge) = controls::interaction(&response, base, Color32::TRANSPARENT);
            panel(&p, r, 9, fill, edge);
            controls::reveal(&p, &response, r);
        }
        let at = r.left_center() + vec2(20., 0.);
        let glyph_color = if c.fluent && active { c.accent } else { color };
        icon(&p, at, glyph, glyph_color);
        text(&p, r.left() + 39., r.center().y, name, 14., color);
        y += spacing;
        if i == 4 || i == 6 {
            y += 18.;
        }
    }
    let pad = if size.x < 880. { 18. } else { 26. };
    let start = side.right() + pad;
    let title = if query.trim().is_empty() {
        title(*tab)
    } else {
        "Hledání"
    };
    text(
        &p,
        start,
        all.top() + 35.,
        title,
        if c.fluent { 28. } else { 24. },
        c.text,
    );
    settings_nav::search_input(
        ui,
        rect(
            all.right() - 295.,
            all.top() + 35. - TEXT_BOX_HEIGHT * 0.5,
            230.,
            TEXT_BOX_HEIGHT,
        ),
        query,
    );
    regions(ui, all.with_min_x(side.right()), pad, 70.)
}

pub(super) fn room_shell(ui: &mut Ui, title: &str, query: &mut String) -> (Rect, Rect, bool) {
    control_style(ui);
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
        rect(x + 250., y - 13., all.width() - 578., 26.),
        if title.is_empty() {
            "Společný chat"
        } else {
            title
        },
        16.,
        swatch().accent,
    );
    settings_nav::search_input(
        ui,
        rect(
            all.right() - 292.,
            y - TEXT_BOX_HEIGHT * 0.5,
            230.,
            TEXT_BOX_HEIGHT,
        ),
        query,
    );
    regions(ui, all, 14., 66.)
}

fn regions(ui: &mut Ui, all: Rect, pad: f32, header: f32) -> (Rect, Rect, bool) {
    let p = ui.painter().clone();
    let start = all.left() + pad;
    let end = all.right() - pad;
    let dismiss = rect(end - 32., all.top() + header * 0.5 - 16., 32., 32.);
    let close = ui
        .interact(dismiss, ui.id().with("close"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Zavřít (Esc)");
    close.widget_info(|| WidgetInfo::labeled(WidgetType::Button, close.enabled(), "Zavřít"));
    let (fill, edge) = controls::interaction(&close, Color32::TRANSPARENT, Color32::TRANSPARENT);
    panel(&p, dismiss, 9, fill, edge);
    controls::reveal(&p, &close, dismiss);
    let hot = close.hovered() || close.has_focus() || close.is_pointer_button_down_on();
    let color = if hot { swatch().text } else { swatch().sub };
    if swatch().fluent {
        icon(&p, dismiss.center(), Icon::Close, color);
    } else {
        center(&p, dismiss.center(), "×", 23., color);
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

#[test]
fn keyboard_controls_respect_disabled_state_and_local_style() {
    let ctx = Context::default();
    let mut enabled = false;
    let mut level = 50;
    let mut draw = |interactive: bool, key: Option<Key>| {
        let mut output = None;
        let mut input = RawInput {
            screen_rect: Some(rect(0., 0., 320., 300.)),
            ..Default::default()
        };
        if let Some(key) = key {
            for pressed in [true, false] {
                input.events.push(eframe::egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
            }
        }
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let original = ui.spacing().interact_size;
                ui.add_enabled_ui(interactive, |ui| {
                    control_style(ui);
                    let selection = ui.visuals().selection.bg_fill;
                    let toggle = switch(ui, &mut enabled, "Přehrávat upozornění");
                    let bar = slider_row(
                        ui,
                        "Hlasitost",
                        Slider::new(&mut level, 0..=100).suffix(" %"),
                    );
                    assert_eq!(ui.visuals().selection.bg_fill, selection);
                    assert_eq!(toggle.rect.height(), TEXT_BOX_HEIGHT);
                    assert!(bar.rect.right() <= ui.clip_rect().right());
                    output = Some((toggle, bar, enabled, level));
                });
                assert_eq!(ui.spacing().interact_size, original);
            });
        });
        output.unwrap()
    };
    let (toggle, ..) = draw(true, None);
    toggle.request_focus();
    let (toggle, bar, on, _) = draw(true, Some(Key::Space));
    assert!(toggle.changed() && on);
    bar.request_focus();
    let (_, _, _, after) = draw(true, Some(Key::ArrowRight));
    assert!(after > 50);
    let (toggle, bar, on, same) = draw(false, Some(Key::ArrowRight));
    assert!(!toggle.enabled() && !bar.enabled() && on && after == same);
}
