use eframe::egui::*;

mod acrylic;
pub mod controls;
pub use acrylic::{acrylic, acrylic_panel, set_aurora_phase};
pub use controls::FluentButtons;
#[path = "fluent_colors.rs"]
mod fluent_colors;
mod surfaces;
pub use surfaces::*;
mod textbox;
pub use textbox::{TEXT_BOX_HEIGHT, TextBox};
mod theme;
pub use theme::*;

pub const IRIS: Color32 = Color32::from_rgb(167, 156, 255);
pub const AMBER: Color32 = Color32::from_rgb(250, 195, 124);
pub const ROSE: Color32 = Color32::from_rgb(255, 144, 157);

/// Use the same contrast, selection and focus states in custom panels,
/// native egui controls, menus, tooltips and dialogs.
pub fn visuals() -> Visuals {
    let mut v = Visuals::dark();
    v.window_fill = swatch().panel;
    v.panel_fill = swatch().bg;
    v.window_stroke = Stroke::new(1_f32, swatch().border);
    v.window_corner_radius = radius(14).into();
    v.menu_corner_radius = 8.into();
    v.hyperlink_color = swatch().accent;
    v.window_shadow = window_shadow();
    v.popup_shadow = window_shadow();
    v.widgets.noninteractive.fg_stroke.color = swatch().sub;
    v.selection.stroke = Stroke::new(1_f32, swatch().accent);
    v.extreme_bg_color = swatch().input;
    v.slider_trailing_fill = true;
    v.selection.bg_fill = swatch().input.lerp_to_gamma(swatch().accent, 0.34);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, swatch().border);
    v.widgets.noninteractive.bg_fill = swatch().input;
    controls::button_visuals(&mut v);
    if swatch().fluent {
        v.widgets.noninteractive.corner_radius = 2.into();
        v.warn_fg_color = AMBER;
        v.error_fg_color = swatch().danger;
    }
    v.handle_shape = style::HandleShape::Circle;
    v
}

pub fn window_shadow() -> epaint::Shadow {
    epaint::Shadow {
        offset: [0, 6],
        blur: 23,
        spread: 1,
        color: Color32::from_black_alpha(95),
    }
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn text(p: &Painter, x: f32, y: f32, s: &str, size: f32, color: Color32) {
    p.text(
        pos2(x, y),
        Align2::LEFT_CENTER,
        s,
        display_font(p, size),
        color,
    );
}
pub fn center(p: &Painter, at: Pos2, s: &str, size: f32, color: Color32) {
    p.text(at, Align2::CENTER_CENTER, s, display_font(p, size), color);
}
pub fn panel(p: &Painter, r: Rect, rad: u8, bg: Color32, border: Color32) {
    p.rect(
        r,
        radius(rad),
        bg,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
}

fn waveform(p: &Painter, at: Pos2, u: f32, c: Color32) {
    for (i, h) in [5., 12., 20., 10., 6.].iter().enumerate() {
        let x = at.x + (i as f32 - 2.) * 4.1 * u;
        p.rect_filled(rect(x - 1.3 * u, at.y - h * u / 2., 2.6 * u, h * u), 30, c);
    }
}
pub fn brand_mark(p: &Painter, x: f32, y: f32) {
    p.rect_filled(rect(x, y - 16., 32., 32.), radius(10), swatch().accent);
    waveform(p, pos2(x + 16., y), 1., swatch().ink);
}
pub fn brand(p: &Painter, x: f32, y: f32) {
    brand_mark(p, x, y);
    text(p, x + 40., y - 1., "BitWave", 18., swatch().text);
}
pub fn color(id: u32) -> Color32 {
    [
        swatch().accent,
        IRIS,
        AMBER,
        ROSE,
        Color32::from_rgb(133, 199, 255),
    ][id as usize % 5]
}
pub fn avatar(p: &Painter, at: Pos2, name: &str, id: u32) {
    avatar_sized(p, at, name, id, 34.);
}

pub fn avatar_sized(p: &Painter, at: Pos2, name: &str, id: u32, side: f32) {
    let c = color(id);
    if swatch().fluent {
        let r = Rect::from_center_size(at, Vec2::splat(side));
        p.rect_filled(r, 3, swatch().bg.lerp_to_gamma(c, 0.24));
    } else {
        p.circle_filled(at, side / 2., c.gamma_multiply(0.17));
    }
    let letter = name
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    center(p, at, &letter, side * 0.5, c);
}

#[derive(Clone, Copy)]
pub enum Icon {
    Sidebar,
    Members,
    Person,
    Lock,
    Wave,
    Spelling,
    Format,
    Table,
    ClearSearch,
    Close,
    Shield,
    Speaker,
    Headphones,
    Silent,
    Keyboard,
    Bell,
    Network,
    Update,
    Download,
    Push,
    Settings,
    AppSettings,
    Back,
    Arrow,
    ArrowUp,
    ArrowDown,
    Copy,
    Mic,
    Mute,
    Display,
    Performance,
    Phone,
    Exit,
    Image,
    Smile,
    Reply,
    Edit,
    Trash,
    Search,
    Folder,
    Home,
    Star,
    WindowTop,
    Pin,
    History,
    Storage,
    Send,
    Chat,
    Stop,
    Plus,
    Check,
    Expand,
    More,
    Link,
}
pub fn icon(p: &Painter, at: Pos2, kind: Icon, c: Color32) {
    let stroke = Stroke::new(if swatch().fluent { 1.4_f32 } else { 1.7_f32 }, c);
    let path = |pts: &[(f32, f32)]| {
        p.add(Shape::line(
            pts.iter().map(|(x, y)| at + vec2(*x, *y)).collect(),
            stroke,
        ));
    };
    let outline = |x, y, w, h, r| {
        p.rect_stroke(
            rect(at.x + x, at.y + y, w, h),
            r,
            stroke,
            StrokeKind::Middle,
        );
    };
    match kind {
        Icon::Table => {
            outline(-8., -7., 16., 14., 2);
            path(&[(-8., -2.), (8., -2.)]);
            path(&[(-8., 2.5), (8., 2.5)]);
            path(&[(-2., -7.), (-2., 7.)]);
        }
        Icon::Person => {
            p.circle_stroke(at + vec2(0., -4.), 4., stroke);
            path(&[
                (-8., 8.),
                (-8., 6.),
                (-6., 3.),
                (-3., 2.),
                (3., 2.),
                (6., 3.),
                (8., 6.),
                (8., 8.),
            ]);
        }
        Icon::Lock => {
            outline(-7., -1., 14., 10., 2);
            path(&[
                (-4., -1.),
                (-4., -5.),
                (-3., -7.),
                (-1., -8.),
                (1., -8.),
                (3., -7.),
                (4., -5.),
                (4., -1.),
            ]);
            path(&[(0., 3.), (0., 5.)]);
        }
        Icon::Wave => {
            for (x, h) in [(-8., 2.), (-4., 5.), (0., 8.), (4., 4.), (8., 2.)] {
                path(&[(x, -h), (x, h)]);
            }
        }
        Icon::Spelling => {
            path(&[(-8., 4.), (-3., -8.), (2., 4.)]);
            path(&[(-6., 0.), (0., 0.)]);
            path(&[(1., 6.), (4., 8.), (9., 2.)]);
        }
        Icon::Format => {
            path(&[(-8., -4.), (-8., -7.), (8., -7.), (8., -4.)]);
            path(&[(0., -7.), (0., 5.)]);
            path(&[(-4., 5.), (4., 5.)]);
            path(&[(-8., 9.), (8., 9.)]);
        }
        Icon::ClearSearch => {
            p.circle_stroke(at, 7.5, stroke);
            path(&[(-2.5, -2.5), (2.5, 2.5)]);
            path(&[(-2.5, 2.5), (2.5, -2.5)]);
        }
        Icon::More => {
            for dx in [-6., 0., 6.] {
                p.circle_filled(at + vec2(dx, 0.), 1.65, c);
            }
        }
        Icon::Link => {
            path(&[
                (-5., -1.),
                (-8., 2.),
                (-8., 5.),
                (-5., 8.),
                (-2., 8.),
                (1., 5.),
            ]);
            path(&[
                (5., 1.),
                (8., -2.),
                (8., -5.),
                (5., -8.),
                (2., -8.),
                (-1., -5.),
            ]);
            path(&[(-3., 3.), (3., -3.)]);
        }
        Icon::Download => {
            path(&[(0., -9.), (0., 3.)]);
            path(&[(-5., -2.), (0., 3.), (5., -2.)]);
            path(&[(-8., 4.), (-8., 8.), (8., 8.), (8., 4.)]);
        }
        Icon::Sidebar => {
            outline(-9., -7., 18., 14., 2);
            path(&[(-3., -7.), (-3., 7.)]);
        }
        Icon::Members => {
            p.circle_stroke(at + vec2(-3., -4.), 3.2, stroke);
            path(&[
                (-9., 7.),
                (-9., 5.),
                (-7., 2.),
                (1., 2.),
                (3., 5.),
                (3., 7.),
            ]);
            path(&[(4., -7.), (6., -6.), (7., -4.), (6., -2.), (4., -1.)]);
            path(&[(6., 2.), (8., 4.), (9., 7.)]);
        }
        Icon::Close => {
            path(&[(-5., -5.), (5., 5.)]);
            path(&[(-5., 5.), (5., -5.)]);
        }
        Icon::Folder => {
            path(&[
                (-9., -5.),
                (-8., -7.),
                (-3., -7.),
                (0., -4.),
                (8., -4.),
                (9., -3.),
                (9., 6.),
                (8., 7.),
                (-8., 7.),
                (-9., 6.),
                (-9., -5.),
            ]);
            path(&[(-9., -1.), (9., -1.)]);
        }
        Icon::Storage => {
            outline(-8., -7., 16., 6., 2);
            outline(-8., 1., 16., 6., 2);
            for y in [-4., 4.] {
                p.circle_filled(at + vec2(4., y), 1., c);
            }
        }
        Icon::Shield => {
            path(&[
                (0., -8.),
                (7., -5.),
                (6., 2.),
                (4., 5.),
                (0., 8.),
                (-4., 5.),
                (-6., 2.),
                (-7., -5.),
                (0., -8.),
            ]);
            path(&[(-3., 0.), (-1., 2.), (3., -2.)]);
        }
        Icon::Headphones => {
            p.add(Shape::line(
                (0..=18)
                    .map(|i| {
                        let a = i as f32 * std::f32::consts::PI / 18.;
                        at + vec2(a.cos() * 8.5, -a.sin() * 8.5)
                    })
                    .collect(),
                stroke,
            ));
            for offset in [-6.6, 6.6] {
                outline(offset - 2., 0., 4., 8., 1);
            }
        }
        Icon::Speaker | Icon::Silent => {
            path(&[
                (-9., -3.),
                (-5., -3.),
                (0., -7.),
                (0., 7.),
                (-5., 3.),
                (-9., 3.),
                (-9., -3.),
            ]);
            if matches!(kind, Icon::Silent) {
                path(&[(4., -3.), (9., 3.)]);
                path(&[(9., -3.), (4., 3.)]);
            } else {
                path(&[(3., -3.), (4., -1.), (4., 1.), (3., 3.)]);
                path(&[(6., -6.), (8., -3.), (8., 3.), (6., 6.)]);
            }
        }
        Icon::Push | Icon::Keyboard => {
            outline(-9., -6., 18., 12., 3);
            if matches!(kind, Icon::Push) {
                path(&[(-4., -1.), (-4., 2.), (4., 2.), (4., -1.)]);
            } else {
                for x in [-5., -1.6, 1.6, 5.] {
                    p.circle_filled(at + vec2(x, -2.), 0.95, c);
                }
                path(&[(-4., 2.), (4., 2.)]);
            }
        }
        Icon::Bell => {
            path(&[
                (-8., 5.),
                (-6., 2.),
                (-6., -2.),
                (-5., -5.),
                (-3., -7.),
                (0., -8.),
                (3., -7.),
                (5., -5.),
                (6., -2.),
                (6., 2.),
                (8., 5.),
                (-8., 5.),
            ]);
            path(&[(-2., 7.), (0., 8.), (2., 7.)]);
        }
        Icon::Update => {
            path(&[
                (-7., -1.),
                (-6., -4.),
                (-3., -7.),
                (2., -7.),
                (7., -3.),
                (7., -7.),
            ]);
            path(&[(7., -3.), (3., -3.)]);
            path(&[
                (7., 1.),
                (6., 4.),
                (3., 7.),
                (-2., 7.),
                (-7., 3.),
                (-7., 7.),
            ]);
            path(&[(-7., 3.), (-3., 3.)]);
        }
        Icon::Network => {
            for (x, y) in [(0., -6.), (-6., 5.), (6., 5.)] {
                p.circle_stroke(at + vec2(x, y), 2.6, stroke);
            }
            path(&[(-1., -3.5), (-5., 2.5)]);
            path(&[(1., -3.5), (5., 2.5)]);
            path(&[(-3., 5.), (3., 5.)]);
        }
        Icon::AppSettings => {
            p.circle_stroke(at, 6.4, stroke);
            p.circle_stroke(at, 2.5, stroke);
            for i in 0..8 {
                let ray = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                p.line_segment([at + ray * 6.5, at + ray * 9.8], Stroke::new(2.6_f32, c));
            }
        }
        Icon::Settings => {
            for (y, x) in [(-6., -3.), (0., 4.), (6., -1.)] {
                path(&[(-9., y), (x - 2., y)]);
                path(&[(x + 2., y), (9., y)]);
                p.circle_stroke(at + vec2(x, y), 2.3, stroke);
            }
        }
        Icon::Back => {
            path(&[(8., 0.), (-8., 0.)]);
            path(&[(-2., -6.), (-8., 0.), (-2., 6.)]);
        }
        Icon::Arrow => {
            path(&[(-8., 0.), (8., 0.)]);
            path(&[(2., -6.), (8., 0.), (2., 6.)]);
        }
        Icon::ArrowUp | Icon::ArrowDown => {
            let d = if matches!(kind, Icon::ArrowUp) {
                -1.
            } else {
                1.
            };
            path(&[(0., -8. * d), (0., 8. * d)]);
            path(&[(-6., 2. * d), (0., 8. * d), (6., 2. * d)]);
        }
        Icon::Plus => {
            path(&[(-7., 0.), (7., 0.)]);
            path(&[(0., -7.), (0., 7.)]);
        }
        Icon::Copy => {
            outline(-4., -4., 12., 13., 2);
            path(&[(-7., 4.), (-8., 4.), (-8., -8.), (3., -8.), (3., -7.)]);
        }
        Icon::Check => path(&[(-7., 0.), (-2., 5.), (8., -6.)]),
        Icon::Performance => path(&[
            (-9., 1.),
            (-5., 1.),
            (-2., -7.),
            (2., 7.),
            (5., 1.),
            (9., 1.),
        ]),
        Icon::Display => {
            outline(-9., -7., 18., 12., 2);
            path(&[(0., 5.), (0., 8.)]);
            path(&[(-5., 8.), (5., 8.)]);
        }
        Icon::Mic | Icon::Mute => {
            outline(-3., -9., 6., 12., 3);
            path(&[
                (-7., -1.),
                (-6., 3.),
                (-3., 6.),
                (3., 6.),
                (6., 3.),
                (7., -1.),
            ]);
            path(&[(0., 6.), (0., 9.)]);
            if matches!(kind, Icon::Mute) {
                path(&[(-9., -9.), (9., 9.)]);
            }
        }
        Icon::Phone => {
            path(&[
                (-8., -6.),
                (-5., -9.),
                (-1., -4.),
                (-3., -1.),
                (1., 3.),
                (4., 1.),
                (9., 5.),
                (6., 8.),
                (2., 8.),
                (-4., 4.),
                (-8., -2.),
                (-8., -6.),
            ]);
        }
        Icon::Image => {
            outline(-9., -8., 18., 16., 3);
            p.circle_filled(at + vec2(-4., -3.), 1.8, c);
            path(&[(-8., 5.), (-4., 1.), (-1., 4.), (4., -2.), (9., 3.)]);
        }
        Icon::History => {
            p.circle_stroke(at, 8.5, stroke);
            path(&[(0., -5.), (0., 0.), (4., 2.)]);
        }
        Icon::Reply => {
            path(&[(-2., -7.), (-8., -1.), (-2., 5.)]);
            path(&[
                (-8., -1.),
                (1., -1.),
                (4., 0.),
                (6., 2.),
                (7., 5.),
                (7., 7.),
            ]);
        }
        Icon::Edit => {
            path(&[
                (-7., 7.),
                (-6., 2.),
                (4., -8.),
                (8., -4.),
                (-2., 6.),
                (-7., 7.),
            ]);
            path(&[(1., -5.), (5., -1.)]);
        }
        Icon::Search => {
            p.circle_stroke(at + vec2(-2., -2.), 6., stroke);
            path(&[(2.5, 2.5), (8., 8.)]);
        }
        Icon::Home => path(&[
            (-9., 0.),
            (0., -8.),
            (9., 0.),
            (7., 0.),
            (7., 7.),
            (2., 7.),
            (2., 2.),
            (-2., 2.),
            (-2., 7.),
            (-7., 7.),
            (-7., 0.),
            (-9., 0.),
        ]),
        Icon::Star => {
            let points = (0..10)
                .map(|i| {
                    let angle = i as f32 * std::f32::consts::PI / 5. - std::f32::consts::FRAC_PI_2;
                    at + Vec2::angled(angle) * if i % 2 == 0 { 10. } else { 4.8 }
                })
                .collect();
            p.add(Shape::closed_line(points, stroke));
        }
        Icon::WindowTop => {
            outline(-9., -7., 18., 14., 2);
            path(&[(-9., -3.), (9., -3.)]);
            path(&[(-3., 3.), (0., 0.), (3., 3.)]);
        }
        Icon::Pin => {
            path(&[(1., -8.), (8., -1.)]);
            path(&[
                (2., -7.),
                (-3., -2.),
                (-7., -2.),
                (2., 7.),
                (2., 3.),
                (7., -2.),
            ]);
            path(&[(-2.5, 2.5), (-8., 8.)]);
        }
        Icon::Trash => {
            path(&[(-8., -5.), (8., -5.)]);
            path(&[(-3., -5.), (-2., -8.), (2., -8.), (3., -5.)]);
            path(&[(-6., -5.), (-5., 7.), (5., 7.), (6., -5.)]);
            for x in [-2., 2.] {
                path(&[(x, -2.), (x, 4.)]);
            }
        }
        Icon::Smile => {
            p.circle_stroke(at, 9., stroke);
            for x in [-3., 3.] {
                p.circle_filled(at + vec2(x, -2.), 1.2, c);
            }
            path(&[(-4., 2.), (-2., 4.), (0., 4.5), (2., 4.), (4., 2.)]);
        }
        Icon::Send => {
            path(&[(-8., -7.), (9., 0.), (-8., 7.), (-5., 0.), (-8., -7.)]);
            path(&[(-6., 0.), (2., 0.)]);
        }
        Icon::Exit => {
            path(&[(0., -8.), (-8., -8.), (-8., 8.), (0., 8.)]);
            path(&[(-3., 0.), (9., 0.)]);
            path(&[(4., -5.), (9., 0.), (4., 5.)]);
        }
        Icon::Chat => {
            path(&[
                (-9., -7.),
                (9., -7.),
                (9., 5.),
                (-2., 5.),
                (-7., 9.),
                (-7., 5.),
                (-9., 5.),
                (-9., -7.),
            ]);
            path(&[(-5., -1.), (5., -1.)]);
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_center_size(at, vec2(13., 13.)), 3, c);
        }
        Icon::Expand => {
            path(&[(-8., -1.), (-8., -7.), (-2., -7.)]);
            path(&[(8., 1.), (8., 7.), (2., 7.)]);
        }
    }
}
pub fn button(
    ui: &mut Ui,
    r: Rect,
    label: &str,
    glyph: Option<Icon>,
    bg: Color32,
    fg: Color32,
) -> bool {
    let response = button_response(ui, r, label, glyph, bg, fg);
    if !label.is_empty() {
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    }
    response.clicked()
}

pub fn icon_button(
    ui: &mut Ui,
    r: Rect,
    glyph: Icon,
    hint: &str,
    bg: Color32,
    fg: Color32,
) -> bool {
    let response = button_response(ui, r, "", Some(glyph), bg, fg);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), hint));
    response.on_hover_text(hint).clicked()
}

pub fn labeled_button_response(
    ui: &mut Ui, r: Rect, label: &str, glyph: Option<Icon>, bg: Color32, fg: Color32, name: &str,
) -> Response {
    let hit = button_response(ui, r, label, glyph, bg, fg);
    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
    hit
}

pub fn button_response(
    ui: &mut Ui,
    r: Rect,
    label: &str,
    glyph: Option<Icon>,
    bg: Color32,
    fg: Color32,
) -> Response {
    let response = ui
        .allocate_rect(r, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let c = swatch();
    let tint = if [ROSE, c.danger].contains(&bg) {
        bg
    } else if [ROSE, c.danger].contains(&fg) {
        fg
    } else {
        c.accent
    };
    let (fill, edge) = controls::interaction_tinted(&response, bg, bg, tint);
    panel(p, r, 8, fill, edge);
    controls::reveal(p, &response, r);
    let p = &p.with_clip_rect(r.intersect(ui.clip_rect()));
    let galley = p.layout_no_wrap(label.to_owned(), FontId::proportional(15.), fg);
    let gap = if glyph.is_some() && !label.is_empty() {
        28.
    } else {
        0.
    };
    let left = r.center().x - (galley.size().x + gap) / 2.;
    if let Some(g) = glyph {
        icon(
            p,
            pos2(
                if label.is_empty() {
                    r.center().x
                } else {
                    left + 9.
                },
                r.center().y,
            ),
            g,
            fg,
        );
    }
    p.galley(
        pos2(left + gap, r.center().y - galley.size().y / 2.),
        galley,
        fg,
    );
    response
}
/// Single-line search with fixed edges. Typing swaps the shortcut for the
/// clear action without moving the caret, the left inset or the outer frame.
pub fn search_field(
    ui: &mut Ui,
    bounds: Rect,
    value: &mut String,
    hint: &str,
    limit: usize,
    shortcut: Option<&str>,
) -> Response {
    let c = swatch();
    let id = ui.make_persistent_id(hint);
    let focus = ui.memory(|m| m.has_focus(id));
    let mut row = ui.new_child(UiBuilder::new().max_rect(bounds).id_salt(id));
    let p = row
        .painter()
        .with_clip_rect(bounds.intersect(row.clip_rect()));
    let hovered = row.rect_contains_pointer(bounds);
    p.add(textbox::input_frame(bounds, focus, hovered));
    let magnifier = bounds.width() >= 100.;
    let left = if magnifier { 34. } else { 7. };
    if magnifier {
        let lens = bounds.with_max_x(bounds.left() + left);
        icon(
            &p,
            lens.center(),
            Icon::Search,
            if focus { c.accent } else { c.sub },
        );
        // The lens and shortcut focus the editor without adding extra Tab stops.
        if row
            .interact(lens, id.with("lens"), Sense::CLICK)
            .on_hover_cursor(CursorIcon::Text)
            .clicked()
        {
            row.memory_mut(|m| m.request_focus(id));
        }
    }
    let empty = value.is_empty();
    let shortcut = shortcut.filter(|_| empty && !focus && bounds.width() >= 225.);
    let right = if shortcut.is_some() {
        62.
    } else if !empty && bounds.width() >= 80. {
        34.
    } else {
        8.
    };
    let text_area = rect(
        bounds.left() + left,
        bounds.top(),
        (bounds.width() - left - right).max(1.),
        bounds.height(),
    );
    let mut response = row.place(
        text_area,
        TextEdit::singleline(value)
            .id(id)
            .frame(false)
            .margin(0)
            .font(FontId::proportional(if bounds.height() >= 40. {
                16.
            } else {
                14.
            }))
            .vertical_align(Align::Center)
            .desired_width(text_area.width())
            .text_color(c.text)
            .hint_text(RichText::new(hint).color(c.sub))
            .char_limit(limit),
    );
    if !value.is_empty() && bounds.width() >= 80. {
        let clear = bounds.with_min_x(bounds.right() - 34.);
        let button = row
            .interact(clear, id.with("clear"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        button.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, row.is_enabled(), "Vymazat hledání")
        });
        let hot = button.hovered() || button.has_focus();
        let (fill, edge) =
            controls::interaction(&button, Color32::TRANSPARENT, Color32::TRANSPARENT);
        panel(&p, clear.shrink(4.), 6, fill, edge);
        controls::reveal(&p, &button, clear.shrink(4.));
        icon(
            &p,
            clear.center(),
            Icon::ClearSearch,
            if hot { c.accent } else { c.sub },
        );
        if button.on_hover_text("Vymazat hledání").clicked() {
            value.clear();
            response.mark_changed();
            response.request_focus();
        }
    } else if let Some(key) = shortcut {
        let chip = Rect::from_center_size(bounds.right_center() - vec2(31., 0.), vec2(48., 21.));
        panel(&p, chip, 5, c.panel, c.border);
        center(&p, chip.center(), key, 12., c.sub);
        if row
            .interact(
                bounds.with_min_x(text_area.right()),
                id.with("focus"),
                Sense::CLICK,
            )
            .on_hover_cursor(CursorIcon::Text)
            .clicked()
        {
            response.request_focus();
        }
    }
    response
}

pub fn field(
    ui: &mut Ui,
    r: Rect,
    value: &mut String,
    hint: &str,
    limit: usize,
    secret: bool,
) -> Response {
    let id = ui.make_persistent_id(hint);
    let focus = ui.memory(|m| m.has_focus(id));
    panel(
        ui.painter(),
        r,
        9,
        swatch().input,
        if focus {
            swatch().accent
        } else {
            swatch().control_border()
        },
    );
    ui.place(
        r.shrink2(vec2(14., 0.)),
        TextEdit::singleline(value)
            .id(id)
            .frame(false)
            .font(FontId::proportional(16.))
            .text_color(swatch().text)
            .password(secret)
            .margin(0)
            .desired_width(r.width() - 28.)
            .vertical_align(Align::Center)
            .hint_text(RichText::new(hint).color(swatch().sub))
            .char_limit(limit),
    )
}

/// Single-line labels share one truncation rule, including long UTF-8 room names.
pub fn fit_text(p: &Painter, r: Rect, s: &str, size: f32, color: Color32) {
    let mut job =
        epaint::text::LayoutJob::simple_singleline(s.to_owned(), display_font(p, size), color);
    job.wrap.max_width = r.width().max(1.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = p.layout_job(job);
    p.with_clip_rect(r.intersect(p.clip_rect())).galley(
        pos2(r.left(), r.center().y - galley.size().y / 2.),
        galley,
        color,
    );
}

pub fn hero(p: &Painter, r: Rect, phase: f32) {
    let p = &p.with_clip_rect(r);
    let at = r.center() - vec2(0., 42.);
    let unit = (r.width() / 454.)
        .min((r.height() - 94.) / 420.)
        .clamp(0.55, 1.08);
    let base = swatch().input;
    p.rect_filled(r, 0, base);
    for n in (1..=32).rev() {
        let f = n as f32 / 32.;
        p.circle_filled(
            at,
            210. * unit * f,
            base.lerp_to_gamma(swatch().selected, (1. - f).powi(2) * 0.95),
        );
    }
    for i in -12..=12 {
        for j in -9..=9 {
            let pt = at + vec2(i as f32 * 27., j as f32 * 27.);
            if (pt - at).length() > 128. * unit {
                p.circle_filled(pt, 0.9, Color32::from_white_alpha(14));
            }
        }
    }
    for (i, radius) in [83., 120., 160., 203.].iter().enumerate() {
        p.circle_stroke(
            at,
            radius * unit,
            Stroke::new(1.0_f32, Color32::from_white_alpha(52 - i as u8 * 10)),
        );
    }
    for (radius, a, size, c) in [
        (160., 3.68, 8., swatch().accent),
        (120., 5.73, 11., IRIS),
        (160., 1.02, 6., swatch().accent),
        (120., 2.35, 5., IRIS),
        (203., -1.2, 3., swatch().accent),
    ] {
        let pt = at + Vec2::angled(a) * radius * unit;
        p.circle_filled(pt, (size + 7.) * unit, c.gamma_multiply(0.13));
        p.circle_filled(pt, size * unit, c);
    }
    for j in 0..15 {
        let points = (0..180)
            .map(|i| {
                let x = (i as f32 - 90.) * 3.5;
                let y = (x / 39. + j as f32 * 0.117 + phase).sin()
                    * (14. + (x / 70.).cos().abs() * 21.)
                    + j as f32 * 2.
                    - 14.;
                at + vec2(x, y) * unit
            })
            .collect();
        p.add(Shape::line(
            points,
            Stroke::new(
                1.1_f32,
                IRIS.lerp_to_gamma(swatch().accent, j as f32 / 14.)
                    .gamma_multiply(0.53),
            ),
        ));
    }
    p.circle_filled(at, 67. * unit, swatch().panel);
    p.circle_stroke(at, 67. * unit, Stroke::new(1.5_f32, IRIS));
    waveform(p, at, 3.55 * unit, swatch().accent);
    center(
        p,
        pos2(at.x, r.bottom() - 55.),
        "Na jedné vlně",
        26.,
        swatch().text,
    );
    center(
        p,
        pos2(at.x, r.bottom() - 24.),
        "Chat, hlas a sdílení obrazovky",
        16.,
        swatch().sub,
    );
}

/// A short pulse on pointer entry, no animation timer after it settles.
pub fn hover_phase(ui: &Ui, key: &str, r: Rect, moving: bool) -> f32 {
    if !moving || ui.style().animation_time == 0. {
        return 0.;
    }
    let t = ui
        .ctx()
        .animate_bool_with_time(ui.id().with(key), ui.rect_contains_pointer(r), 0.56);
    t * std::f32::consts::TAU
}

pub fn welcome_wave(ui: &Ui, at: Pos2, moving: bool) {
    let p = ui.painter();
    let phase = hover_phase(
        ui,
        "empty-wave",
        Rect::from_center_size(at, vec2(188., 56.)),
        moving,
    );
    for n in 0..=28 {
        let d = n as f32 - 14.;
        let power = 1. - (d.abs() / 15.).powf(1.3);
        let half = 2. + power * (4. + 12. * (d * 0.68 + phase).cos().powi(2));
        let color = swatch()
            .sub
            .lerp_to_gamma(swatch().accent, power)
            .gamma_multiply(0.30 + power * 0.70);
        p.rect_filled(
            rect(at.x + d * 6. - 1.7, at.y - half, 3.4, half * 2.),
            3,
            color,
        );
    }
}

#[path = "app_icon.rs"]
mod shared_icon;
pub fn app_icon() -> IconData {
    let palette = swatch();
    shared_icon::app_icon(palette.ink, palette.accent)
}
