//! Shared interaction colors for native widgets and custom-painted controls.
use super::*;
mod light;
pub use light::{reveal, reveal_circle, reveal_shape};

#[derive(Clone, Copy)]
enum State {
    Idle,
    Focused,
    Hovered,
    Active,
}

fn colors(state: State, fill: Color32, edge: Color32, tint: Color32) -> (Color32, Color32) {
    let solid = fill == tint && fill.is_opaque();
    match state {
        State::Idle => (fill, edge),
        // Keep the existing border: a pointer landing on an option must
        // never look like a second selection. The moving light is local.
        State::Hovered => {
            let target = if solid && fill.r().min(fill.g()).min(fill.b()) > 215 {
                Color32::BLACK
            } else {
                Color32::WHITE
            };
            (
                fill.lerp_to_gamma(target, if solid { 0.06 } else { 0.035 }),
                edge,
            )
        }
        State::Focused if solid => (fill.lerp_to_gamma(Color32::BLACK, 0.03), Color32::WHITE),
        State::Focused => (fill, if edge == tint { Color32::WHITE } else { tint }),
        State::Active if solid => (fill.lerp_to_gamma(Color32::BLACK, 0.16), edge),
        State::Active => (fill.lerp_to_gamma(tint, 0.14), tint),
    }
}

pub fn interaction_tinted(
    hit: &Response,
    fill: Color32,
    edge: Color32,
    tint: Color32,
) -> (Color32, Color32) {
    let state = if !hit.enabled() {
        State::Idle
    } else if hit.is_pointer_button_down_on() || hit.clicked() {
        State::Active
    } else if hit.hovered() {
        State::Hovered
    } else if hit.has_focus() {
        State::Focused
    } else {
        State::Idle
    };
    let result = colors(state, fill, edge, tint);
    if matches!(state, State::Hovered | State::Active) && hit.has_focus() {
        (result.0, colors(State::Focused, fill, edge, tint).1)
    } else {
        result
    }
}

pub fn interaction(hit: &Response, fill: Color32, edge: Color32) -> (Color32, Color32) {
    interaction_tinted(hit, fill, edge, swatch().accent)
}

pub fn primary_colors(hit: &Response) -> (Color32, Color32) {
    let accent = swatch().accent;
    interaction(hit, accent, accent)
}

pub(super) fn button_visuals(v: &mut Visuals) {
    let c = swatch();
    let widgets = &mut v.widgets;
    for (widget, state) in [
        (&mut widgets.inactive, State::Idle),
        (&mut widgets.hovered, State::Hovered),
        (&mut widgets.active, State::Active),
        (&mut widgets.open, State::Active),
    ] {
        let (fill, edge) = colors(state, c.field, c.control_border(), c.accent);
        widget.corner_radius = radius(8).into();
        widget.expansion = 0.;
        widget.weak_bg_fill = fill;
        widget.bg_fill = c.input;
        widget.bg_stroke = Stroke::new(1_f32, edge);
        widget.fg_stroke = Stroke::new(1.5_f32, c.text);
    }
}

pub fn apply(style: &mut Style) {
    let c = swatch();
    let spacing = &mut style.spacing;
    spacing.interact_size.y = TEXT_BOX_HEIGHT;
    spacing.button_padding = vec2(10., 7.);
    spacing.combo_height = 260.;
    spacing.icon_width = 16.;
    spacing.icon_spacing = 8.;
    let v = &mut style.visuals;
    v.disabled_alpha = 0.62;
    v.selection.bg_fill = c.input.lerp_to_gamma(c.accent, 0.20);
    v.selection.stroke = Stroke::new(1_f32, c.accent);
    v.menu_corner_radius = radius(8).into();
    button_visuals(v);
}

pub struct ActionButton {
    button: Button<'static>,
    fill: Color32,
    edge: Color32,
    tint: Color32,
}

impl ActionButton {
    pub fn min_size(mut self, size: Vec2) -> Self {
        self.button = self.button.min_size(size);
        self
    }

    pub fn fill(mut self, color: Color32) -> Self {
        self.fill = color;
        self.edge = color;
        self.tint = color;
        self
    }

    pub fn border(mut self, color: Color32) -> Self {
        self.edge = color;
        self
    }
}

// A fixed Button::fill or selected background masks native hover. Place the
// frame behind the native widget so it retains layout and keyboard handling.
fn button_frame(
    ui: &mut Ui,
    fill: Color32,
    edge: Color32,
    tint: Color32,
    draw: impl FnOnce(&mut Ui) -> Response,
) -> Response {
    let frame = ui.painter().add(Shape::Noop);
    let light = ui.painter().add(Shape::Noop);
    let hit = draw(ui);
    if ui.is_rect_visible(hit.rect) {
        let (fill, edge) = interaction_tinted(&hit, fill, edge, tint);
        ui.painter().set(
            frame,
            epaint::RectShape::new(
                hit.rect,
                radius(8),
                fill,
                Stroke::new(1_f32, edge),
                StrokeKind::Inside,
            ),
        );
        if hit.hovered() {
            ui.painter().set(light, reveal_shape(&hit, hit.rect));
        }
    }
    hit
}

pub fn flat_button(
    ui: &mut Ui,
    selected: bool,
    draw: impl FnOnce(&mut Ui) -> Response,
) -> Response {
    let c = swatch();
    let fill = if selected {
        c.selected
    } else {
        Color32::TRANSPARENT
    };
    button_frame(ui, fill, Color32::TRANSPARENT, c.accent, draw)
}

impl Widget for ActionButton {
    fn ui(self, ui: &mut Ui) -> Response {
        button_frame(ui, self.fill, self.edge, self.tint, |ui| {
            self.button
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::NONE)
                .ui(ui)
        })
    }
}

pub fn primary(label: &str) -> ActionButton {
    let c = swatch();
    ActionButton {
        button: Button::new(RichText::new(label).size(15.).color(c.ink))
            .min_size(vec2(0., TEXT_BOX_HEIGHT)),
        fill: c.accent,
        edge: c.accent,
        tint: c.accent,
    }
}

pub fn secondary(label: impl Into<WidgetText>) -> ActionButton {
    choice(label, false)
}

/// Fluent equivalent of Ui::button. The native widget still owns input.
pub trait FluentButtons {
    fn action_button(&mut self, label: impl Into<WidgetText>) -> Response;
}

impl FluentButtons for Ui {
    fn action_button(&mut self, label: impl Into<WidgetText>) -> Response {
        self.add(secondary(label))
    }
}

pub fn choice(label: impl Into<WidgetText>, selected: bool) -> ActionButton {
    let c = swatch();
    let text: WidgetText = label.into();
    ActionButton {
        button: Button::new(text).selected(selected),
        fill: if selected {
            c.input.lerp_to_gamma(c.accent, 0.20)
        } else {
            c.field
        },
        edge: if selected {
            c.accent
        } else {
            c.control_border()
        },
        tint: c.accent,
    }
}

pub fn choose<T: PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    option: T,
    label: impl Into<WidgetText>,
) -> Response {
    let selected = *current == option;
    let mut response = ui.add(choice(label, selected));
    if response.clicked() && !selected {
        *current = option;
        response.mark_changed();
    }
    response
}

pub fn combo(salt: impl std::hash::Hash) -> ComboBox {
    ComboBox::from_id_salt(salt)
        .truncate()
        .icon(|ui, rect, visuals, open| {
            let at = rect.center();
            let dy = if open { -2.5 } else { 2.5 };
            ui.painter().add(Shape::line(
                vec![at + vec2(-5., -dy), at + vec2(0., dy), at + vec2(5., -dy)],
                Stroke::new(
                    1.6_f32,
                    if open {
                        swatch().accent
                    } else {
                        visuals.fg_stroke.color
                    },
                ),
            ));
        })
        .popup_style(style::StyleModifier::new(|style| {
            apply(style);
            style.spacing.item_spacing.y = 2.;
            style.spacing.menu_margin = Margin::same(5);
            style.visuals.window_fill = swatch().panel;
        }))
}

/// Keep thumb and rail colors local to the slider. In particular, text
/// selection in nearby editors should never use an opaque accent fill.
pub fn slider(slider: Slider<'_>) -> impl Widget + '_ {
    move |ui: &mut Ui| {
        ui.scope(|ui| {
            let c = swatch();
            let style = ui.style_mut();
            style.spacing.slider_rail_height = 4.;
            let v = &mut style.visuals;
            v.slider_trailing_fill = true;
            v.selection.bg_fill = c.accent;
            v.handle_shape = style::HandleShape::Rect { aspect_ratio: 0.38 };
            v.override_text_color = Some(c.text);
            v.widgets.inactive.bg_fill = c.control_border();
            v.widgets.inactive.fg_stroke = Stroke::new(2_f32, c.accent);
            v.widgets.hovered.bg_fill = c.selected;
            v.widgets.hovered.fg_stroke = Stroke::new(2_f32, c.accent);
            v.widgets.active.bg_fill = c.accent;
            v.widgets.active.fg_stroke = Stroke::new(2_f32, c.text);
            ui.add(slider)
        })
        .inner
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_matches_settings_and_preserves_solid_actions_in_every_theme() {
        for scheme in Scheme::ALL {
            preview_palette(
                Appearance {
                    scheme,
                    ..Default::default()
                },
                || {
                    let c = swatch();
                    let mut style = Style::default();
                    apply(&mut style);
                    let global = visuals().widgets.hovered;
                    let settings = style.visuals.widgets.hovered;
                    assert_eq!(global, settings);
                    assert_eq!(global.expansion, 0.);
                    assert_eq!(global.bg_stroke.color, c.control_border());
                    for tint in [c.accent, ROSE, Color32::WHITE] {
                        let states = [State::Idle, State::Focused, State::Hovered, State::Active]
                            .map(|state| colors(state, tint, tint, tint).0);
                        for (i, fill) in states.iter().enumerate() {
                            assert!(!states[..i].contains(fill));
                        }
                    }
                },
            );
        }
    }

    #[test]
    fn disabled_primary_ignores_pointer_and_keyboard_focus() {
        let ctx = Context::default();
        let mut at = Pos2::ZERO;
        for enabled in [true, false] {
            let _ = ctx.run(
                RawInput {
                    events: vec![Event::PointerMoved(at)],
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let hit = ui.add_enabled(enabled, primary("Hotovo"));
                        if enabled {
                            at = hit.rect.center();
                            hit.request_focus();
                            assert_ne!(primary_colors(&hit).0, swatch().accent);
                        } else {
                            assert!(hit.rect.contains(at));
                            assert_eq!(primary_colors(&hit), (swatch().accent, swatch().accent));
                            assert!(matches!(reveal_shape(&hit, hit.rect), Shape::Noop));
                        }
                    });
                },
            );
        }
    }
}
