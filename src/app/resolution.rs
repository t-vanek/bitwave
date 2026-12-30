//! User-selectable AV1 ceilings. The capture pipeline can still follow
//! arbitrary window sizes below the selected limit.
use super::*;
use crate::video::{self, MIN_HEIGHT, Quality, negotiation::Offer};

pub(crate) fn presets(native: (u32, u32)) -> Vec<u32> {
    let top = native.1 & !1;
    let mut heights = Vec::with_capacity(6);
    for height in [MIN_HEIGHT, 1440, 2160, 2880, 4320, top] {
        if height < MIN_HEIGHT || height > top || heights.last() == Some(&height) {
            continue;
        }
        let q = Quality {
            height,
            ..Default::default()
        };
        if Offer::new(native, q).valid() {
            heights.push(height);
        }
    }
    heights
}

// The driver supplies desktop modes. Take only the vertical steps close to
// this display's aspect ratio (including slightly different ultrawide timings).
// The encoder always derives the exact width from the captured content.
pub(crate) fn mode_height(
    native: (u32, u32),
    mode: &crate::display::Mode,
) -> Result<u32, &'static str> {
    let height = mode.height;
    if height < MIN_HEIGHT {
        return Err("Pod 1080p");
    }
    if height > (native.1 & !1) || mode.width > native.0 {
        return Err("Větší než plocha");
    }
    if !height.is_multiple_of(2) {
        return Err("Lichá výška");
    }
    let scaled = video::fit(native.0, native.1, height).0;
    if scaled.abs_diff(mode.width) as u64 * 100 > scaled as u64 * 3 {
        return Err("Poměr stran mimo toleranci 3 %");
    }
    if !Offer::new(
        native,
        Quality {
            height,
            ..Default::default()
        },
    )
    .valid()
    {
        return Err("Mimo limity obrazu");
    }
    Ok(height)
}

pub(crate) fn monitor_steps(m: &crate::display::Display) -> Vec<u32> {
    let native = m.current.size();
    let top = native.1 & !1;
    let mut steps: Vec<_> = m
        .modes
        .iter()
        .filter_map(|m| mode_height(native, m).ok())
        .collect();
    if steps.is_empty() {
        return presets(native);
    }
    steps.extend(
        presets(native)
            .into_iter()
            .filter(|&h| h == MIN_HEIGHT || h == top),
    );
    steps.sort_unstable();
    steps.dedup();
    steps
}

fn label(native: (u32, u32), height: u32) -> String {
    let size = video::fit(native.0, native.1, height);
    match size {
        (3840, 2160) => "2160p · 4K".into(),
        (5120, 2880) => "2880p · 5K".into(),
        (7680, 4320) => "4320p · 8K".into(),
        _ if height == native.1 & !1 => format!("{height}p · nativní"),
        _ => format!("{height}p"),
    }
}

pub(crate) fn slider(
    ui: &mut Ui,
    preferred: &mut u32,
    profile: &display_survey::Profile,
) -> Response {
    let native = match profile.source_size() {
        Ok(size) => size,
        Err(prompt) => return ui.label(prompt),
    };
    if profile.window && native.1 < MIN_HEIGHT {
        return ui.label("Automaticky podle velikosti okna");
    }
    let heights = &profile.heights;
    if profile.encoder_failed() {
        return ui.label("Kódování videa není dostupné.");
    }
    if heights.is_empty() {
        return ui.label("Zdroj nemá podporované rozlišení");
    }

    // Only the index belongs to the slider. Never persist it as a pixel
    // height, or lower a saved preference just by inspecting a smaller source.
    let top = native.1 & !1;
    let shown = (*preferred).min(top);
    if heights.len() == 1 && heights[0] != shown {
        let response = ui.action_button(format!("Použít {}p", heights[0]));
        if response.clicked() {
            *preferred = heights[0];
        }
        return response;
    }
    let mut index = heights
        .iter()
        .enumerate()
        .min_by_key(|(_, h)| h.abs_diff(shown))
        .unwrap()
        .0;
    let last = heights.len() - 1;
    let width = ui
        .spacing()
        .slider_width
        .min((ui.available_width() - 112.).max(60.));
    ui.spacing_mut().slider_width = width;
    let response = ui.add_enabled(
        last > 0,
        settings_ui::slider(
            Slider::new(&mut index, 0..=last)
                .step_by(1.)
                .smart_aim(false)
                .show_value(false),
        ),
    );
    // A previous release allowed custom heights. A click on the nearest
    // tick must also select that preset if the handle is already there.
    if response.changed() || response.clicked() || response.dragged() {
        *preferred = heights[index];
    }
    let actual = (*preferred).min(top);
    let selected = heights[index];
    let caption = ui.colored_label(swatch().accent, label(native, actual));
    response.labelled_by(caption.id).on_hover_ui(|ui| {
        ui.strong("Rozlišení výstupu");
        for &h in heights {
            let (w, out) = video::fit(native.0, native.1, h);
            let name = if h == top { " · nativní" } else { "" };
            ui.colored_label(
                if h == actual {
                    swatch().accent
                } else {
                    swatch().text
                },
                format!("{w} × {out}{name}"),
            );
        }
        if actual != selected {
            ui.label("Původní vlastní limit zůstane do změny posuvníku.");
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Event as E;

    #[test]
    fn ultrawide_steps_keep_the_source_aspect_and_explain_excluded_modes() {
        let native = (3440, 1440);
        let step = |width, height| {
            mode_height(
                native,
                &crate::display::Mode {
                    width,
                    height,
                    hz: 60,
                },
            )
        };
        for (width, height, expected) in [(2560, 1080, 2580), (3024, 1296, 3096)] {
            let h = step(width, height).unwrap();
            assert_eq!(video::fit(native.0, native.1, h), (expected, height));
        }
        assert_eq!(step(2560, 1440), Err("Poměr stran mimo toleranci 3 %"));
        assert_eq!(step(1280, 720), Err("Pod 1080p"));
        assert_eq!(step(3440, 1439), Err("Lichá výška"));
        assert_eq!(step(3840, 2160), Err("Větší než plocha"));
    }

    #[test]
    fn standard_steps_include_the_even_native_height_once() {
        for (size, expected) in [
            ((1920, 1080), vec![1080]),
            ((2560, 1440), vec![1080, 1440]),
            ((3840, 2160), vec![1080, 1440, 2160]),
            ((5120, 2880), vec![1080, 1440, 2160, 2880]),
            ((7680, 4320), vec![1080, 1440, 2160, 2880, 4320]),
            ((2560, 1600), vec![1080, 1440, 1600]),
            ((1981, 1217), vec![1080, 1216]),
            ((3440, 1440), vec![1080, 1440]),
            ((1280, 720), vec![]),
            ((16384, 2480), vec![1080]),
        ] {
            assert_eq!(presets(size), expected, "{size:?}");
        }
        assert_eq!(video::fit(3440, 1440, 1080), (2580, 1080));
        assert_eq!(label((3840, 2160), 2160), "2160p · 4K");
        assert!(!label((5120, 2160), 2160).contains("4K"));
    }

    fn draw(ctx: &Context, value: &mut u32, native: (u32, u32), events: Vec<E>) -> Response {
        let mut response = None;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(rect(0., 0., 520., 100.)),
                events,
                focused: true,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.spacing_mut().slider_width = 286.;
                    response = Some(
                        ui.horizontal(|ui| {
                            slider(
                                ui,
                                value,
                                &display_survey::Profile::basic(Some(native), true),
                            )
                        })
                        .inner,
                    );
                });
            },
        );
        response.unwrap()
    }

    #[test]
    fn dragging_across_4k_never_selects_intermediate_pixels() {
        let ctx = Context::default();
        let size = (3840, 2160);
        let mut value = 1080;
        let bar = draw(&ctx, &mut value, size, vec![]).rect;
        let mut selected = Vec::new();
        for step in 0..=32 {
            let at = pos2(
                lerp(bar.x_range(), 0.03 + 0.94 * step as f32 / 32.),
                bar.center().y,
            );
            let mut events = vec![E::PointerMoved(at)];
            if step == 0 || step == 32 {
                events.push(E::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed: step == 0,
                    modifiers: Modifiers::NONE,
                });
            }
            draw(&ctx, &mut value, size, events);
            if selected.last() != Some(&value) {
                selected.push(value);
            }
        }
        assert_eq!(selected, [1080, 1440, 2160]);
    }

    #[test]
    fn keys_step_between_formats_and_resize_keeps_the_preference() {
        let ctx = Context::default();
        let mut value = 1372;
        let size = (2560, 1600);
        let response = draw(&ctx, &mut value, size, vec![]);
        assert_eq!(value, 1372);
        response.request_focus();
        for (key, expected) in [
            (Key::ArrowRight, 1600),
            (Key::ArrowLeft, 1440),
            (Key::ArrowLeft, 1080),
            (Key::ArrowRight, 1440),
        ] {
            let event = |pressed| E::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            draw(&ctx, &mut value, size, vec![event(true), event(false)]);
            assert_eq!(value, expected);
        }
        assert!(!draw(&ctx, &mut value, (1920, 1080), vec![]).enabled());
        draw(&ctx, &mut value, (999, 701), vec![]);
        assert_eq!(value, 1440);
    }
}
