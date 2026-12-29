use super::aurora::{Waveform, smooth};
use eframe::egui::{Rect, Shape, Ui, vec2};

#[derive(Clone, Copy)]
pub(super) enum View {
    Header,
    Welcome,
}

pub(super) fn paint(ui: &Ui, rect: Rect, view: View, phase: f32) {
    let dark = ui.visuals().dark_mode;
    let header = matches!(view, View::Header);
    let area = if header {
        // Fade behind the title and settings even on the minimum-width layout.
        Rect::from_center_size(
            rect.center() - vec2(5., 0.),
            vec2((rect.width() - 205.).max(1.), rect.height()),
        )
    } else {
        rect
    };
    let clear = ((rect.width() - 390.) * 0.5).max(10.);
    let gain = match (dark, header) {
        (true, false) => 1.,
        (true, true) => 0.87,
        (false, false) => 0.64,
        (false, true) => 0.52,
    };
    let wave = Waveform {
        phase,
        gain,
        amplitude: 1.,
        dark,
        accent: None,
    };
    let cols = (area.width() * 0.84).clamp(288., 512.) as u32;
    let mesh = wave.mesh(area, cols, |px, _| {
        if header {
            let distance = (px - 0.5).abs() * area.width();
            smooth((clear + 54. - distance) / 83.)
        } else {
            1.
        }
    });
    ui.painter().with_clip_rect(rect).add(Shape::mesh(mesh));
}
