//! The logo settles once while the background continues to move.
use super::*;
use egui::{Painter, Pos2, Rect, Vec2};
use std::f32::consts::{PI, TAU};

const INTRO: Duration = Duration::from_millis(1850);
const CHECK_START: f32 = 0.23;

// Same 24 kHz mono PCM16 format and peak level as the in-app notifications.
// The 250 ms lead-in puts the resolving note at ~490 ms, on the rising check.
const CHIME: &[u8] = include_bytes!("welcome.pcm");
const LEAD_BYTES: usize = 24_000 * 2 / 4;

unsafe extern "C" {
    fn wr_play(pcm: *const u8, bytes: u32, volume: u32) -> i32;
}

fn samples(motion: bool) -> &'static [u8] {
    if motion { CHIME } else { &CHIME[LEAD_BYTES..] }
}

pub(super) fn play(motion: bool) {
    let clip = samples(motion);
    // SAFETY: UI thread only. wr_play copies these static samples before
    // requesting asynchronous playback. Missing audio must not block setup.
    unsafe {
        wr_play(clip.as_ptr(), clip.len() as u32, 100);
    }
}

fn progress(elapsed: Duration, motion: bool) -> f32 {
    if motion {
        (elapsed.as_secs_f32() / INTRO.as_secs_f32()).min(1.)
    } else {
        1.
    }
}

fn glow(p: &Painter, center: Pos2, radius: Vec2, color: Color32) {
    // Smooth elliptical falloff without a blurred texture or a GPU filter.
    const N: u32 = 48;
    let mut mesh = egui::Mesh::default();
    for ring in 0..=8 {
        let t = ring as f32 / 8.;
        let tint = color.gamma_multiply((1. - t * t).powi(3));
        for i in 0..N {
            let dir = Vec2::angled(TAU * i as f32 / N as f32);
            mesh.colored_vertex(center + dir * radius * t, tint);
            if ring > 0 {
                let a = ring * N + i;
                let b = ring * N + (i + 1) % N;
                mesh.add_triangle(a - N, a, b);
                mesh.add_triangle(b, b - N, a - N);
            }
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

fn emblem(p: &Painter, center: Pos2, size: f32, mint: Color32, dark: bool, t: f32) {
    let unit = size / 100.;
    let square = Rect::from_center_size(center, Vec2::splat(size));
    let radius = (size * 0.245) as u8;
    let glass = if dark {
        Color32::from_rgb(10, 31, 40)
    } else {
        Color32::from_rgb(247, 255, 255)
    };
    for i in (1..=8).rev() {
        p.rect_filled(
            square.translate(vec2(0., 5.)).expand(i as f32 * 1.9),
            radius + i * 2,
            Color32::from_black_alpha(6),
        );
    }
    p.rect(
        square,
        radius,
        glass,
        Stroke::new(1.6_f32, mint),
        egui::StrokeKind::Inside,
    );
    p.rect_stroke(
        square.shrink(4.),
        radius - 3,
        Stroke::new(1_f32, mint.gamma_multiply(0.19)),
        egui::StrokeKind::Inside,
    );
    glow(
        p,
        center - vec2(0., size * 0.19),
        vec2(size * 0.59, size * 0.40),
        mint.gamma_multiply(0.19),
    );
    let beat = (t * PI).sin().powi(2);
    for (i, h) in [10., 22., 32., 18., 11.].into_iter().enumerate() {
        let x = i as f32 - 2.;
        let h = h + beat * 8. * (t * TAU * 2. + x * 1.65).sin();
        let bar = Rect::from_center_size(
            center + vec2(x * 13. * unit, 0.),
            vec2(7. * unit, h * 2. * unit),
        );
        p.rect_filled(bar.expand(3.), 6, mint.gamma_multiply(0.06));
        p.rect_filled(bar, 4, mint);
    }
    let arrival = ((t - CHECK_START) * 4.).clamp(0., 1.);
    let r = unit * (1. - (1. - arrival).powi(3) + 0.13 * (arrival * PI).sin());
    if r > 0. {
        let at = center + Vec2::splat(size * 0.42);
        let ink = if dark { INK } else { Color32::WHITE };
        p.circle_filled(at, 22. * r, glass);
        p.circle_filled(at, 19. * r, mint);
        p.add(egui::Shape::line(
            vec![
                at + vec2(-9., 0.) * r,
                at + vec2(-2.5, 6.) * r,
                at + vec2(9., -6.) * r,
            ],
            Stroke::new(3.1 * r, ink),
        ));
    }
}

fn scene(ui: &egui::Ui, canvas: Rect, t: f32, phase: f32) {
    let p = ui.painter();
    let dark = ui.visuals().dark_mode;
    let mint = accent(ui);
    let blue = if dark {
        Color32::from_rgb(108, 158, 255)
    } else {
        Color32::from_rgb(74, 108, 196)
    };
    let c = canvas.center();
    let h = canvas.height();
    let tail = (1. - t).powi(2);
    let pulse = (PI * t).sin().powi(2);
    let light = (1. - phase.cos()) * 0.5;
    let drift = phase.sin() * light;
    glow(
        p,
        c + vec2((0.30 + 0.32 * drift) * h, 0.),
        vec2(1.86 * h, 0.82 * h),
        blue.gamma_multiply(0.14 + 0.067 * light),
    );
    glow(
        p,
        c - vec2((0.16 + 0.25 * drift) * h, 0.),
        vec2(h * 1.12, h * 0.75),
        mint.gamma_multiply(0.13 + 0.12 * pulse + 0.08 * light),
    );
    // Stable positions and independent variations in luminosity.
    for i in 1..=90 {
        let u = (i * 73 % 97) as f32 / 97.;
        let v = (i * i * 19 % 101) as f32 / 101.;
        let at = canvas.lerp_inside(vec2(u, v * 0.90));
        let shine = (i as f32 * 1.47 + phase).sin();
        let opacity = (0.44 + 0.24 * shine) * (1. - v * 0.68);
        let color = blue
            .lerp_to_gamma(if dark { Color32::WHITE } else { mint }, u)
            .gamma_multiply(opacity);
        p.circle_filled(at, 0.65 + 0.35 * (i % 3) as f32, color);
    }
    setup_aurora::paint(ui, canvas, setup_aurora::View::Welcome, phase);
    emblem(
        p,
        c,
        h * 0.47 * (1. - 0.15 * tail + 0.04 * pulse),
        mint,
        dark,
        t,
    );
}

impl Wizard {
    fn greeting(&self) -> (&'static str, &'static str) {
        let l = translate(self.en);
        if !self.error.is_empty() {
            return (
                l("BitWave se nepodařilo spustit", "BitWave could not start"),
                l(
                    "Zkus to znovu nebo otevři aplikaci později.",
                    "Try again or open the app later.",
                ),
            );
        }
        let welcome = l("Vítej v BitWave", "Welcome to BitWave");
        let back = l("Vítej zpátky", "Welcome back");
        match self.action() {
            Action::Install => (
                welcome,
                l(
                    "Vytvoř si místnost nebo se připoj k přátelům.",
                    "Create a room or join your friends.",
                ),
            ),
            Action::Portable => (
                welcome,
                l(
                    "BitWave teď můžeš spouštět přímo ze zvolené složky.",
                    "You can now run BitWave directly from your chosen folder.",
                ),
            ),
            Action::Repair => (
                back,
                l(
                    "Tvůj profil i historie zůstaly zachované.",
                    "Files restored. Your profile and history are intact.",
                ),
            ),
            Action::Update => (
                back,
                l(
                    "Nová verze se aktivuje při příštím spuštění.",
                    "The new version will be activated on the next launch.",
                ),
            ),
        }
    }

    pub(super) fn welcome(&mut self, ui: &mut egui::Ui, elapsed: Duration) {
        let window = ui.max_rect();
        let base = ui.visuals().panel_fill;
        ui.painter().rect_filled(
            window,
            0,
            if ui.visuals().dark_mode {
                base.lerp_to_gamma(INK, 0.52)
            } else {
                base
            },
        );
        let compact = window.height() < 568. || window.width() < 490.;
        let t = progress(elapsed, self.motion);
        let phase = glow_phase(ui, elapsed, INTRO, self.motion);
        let top = Rect::from_min_size(window.min, vec2(window.width(), 64.));
        let height = (window.height() * 0.37).clamp(155., 270.);
        let y = top.bottom() + (window.height() - 660.).max(0.) * 0.36;
        let art = Rect::from_min_size(pos2(window.left(), y), vec2(window.width(), height));
        scene(ui, art, t, phase);
        header_controls(ui, &mut self.en, top, None);
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(top.shrink2(vec2(22., 0.)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                let muted = ui.visuals().weak_text_color();
                let version = RichText::new(format!("BitWave  {VERSION}"))
                    .color(muted)
                    .size(14.);
                let label = ui
                    .add(egui::Label::new(version).sense(egui::Sense::focusable_noninteractive()));
                let (r, info) = ui.allocate_exact_size(Vec2::splat(18.), egui::Sense::hover());
                Icon::Info.draw(ui, r.center(), muted);
                label.union(info).hint(self.path());
            },
        );
        let mut body = window.shrink2(vec2(22., 0.));
        body.min.y = art.bottom();
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(body)
                .layout(egui::Layout::top_down(egui::Align::Center)),
            |ui| {
                let l = translate(self.en);
                let mint = accent(ui);
                let error = !self.error.is_empty();
                let (title, subtitle) = self.greeting();
                ui.spacing_mut().item_spacing.y = 0.;
                ui.add_space(if compact { 0. } else { 14. });
                let status = self.action().text(self.en)[2].to_uppercase();
                ui.label(
                    RichText::new(status)
                        .size(12.)
                        .extra_letter_spacing(1.7)
                        .color(mint)
                        .strong(),
                );
                ui.add_space(if compact { 5. } else { 8. });
                let size = if error {
                    if compact { 23. } else { 30. }
                } else if compact {
                    31.
                } else {
                    37.
                };
                ui.label(RichText::new(title).size(size).strong());
                ui.add_space(7.);
                let muted = ui.visuals().weak_text_color();
                let response = ui.label(
                    RichText::new(subtitle)
                        .size(if compact { 15. } else { 16. })
                        .color(muted),
                );
                if error {
                    response.hint(&self.error);
                } else if self.action() == Action::Update {
                    response.hint(l(
                        "Když start selže, BitWave se pokusí obnovit poslední funkční verzi.",
                        "If startup fails, BitWave will attempt to restore the previous version.",
                    ));
                }
                ui.add_space(if compact { 22. } else { 36. });
                let label = if error {
                    l("Zkusit znovu", "Try again")
                } else {
                    l("Spustit BitWave", "Open BitWave")
                };
                let width = ui.available_width().min(284.);
                let icon = if error { Icon::Retry } else { Icon::Play };
                let primary = ui
                    .allocate_ui_with_layout(
                        vec2(width, 50.),
                        egui::Layout::top_down(egui::Align::Center),
                        |ui| {
                            ui.set_width(width);
                            let center = ui.next_widget_position() + vec2(0., 25.);
                            glow(
                                ui.painter(),
                                center,
                                vec2(width * 0.8, 60.),
                                mint.gamma_multiply(0.17),
                            );
                            icon.primary_sized(ui, label, true, 50., 17.)
                        },
                    )
                    .inner
                    .hint(l(
                        "Otevře BitWave z vybrané složky a zavře instalátor.",
                        "Open BitWave from the selected folder and close setup.",
                    ));
                if primary.clicked() {
                    match Command::new(Path::new(self.path()).join(APP)).spawn() {
                        Ok(_) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(e) => self.error = e.to_string(),
                    }
                }
                ui.add_space(12.);
                let close =
                    egui::Button::new(RichText::new(l("Zavřít", "Close")).size(15.).color(muted))
                        .frame_when_inactive(false);
                if ui
                    .add_sized([128., 36.], close)
                    .hint(l(
                        "Zavře instalátor bez spuštění BitWave.",
                        "Close setup without opening BitWave.",
                    ))
                    .clicked()
                {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wizard() -> Wizard {
        Wizard::new(
            setup::Bundle {
                image: vec![],
                split: 0,
            },
            "C:/account".into(),
            "D:/portable".into(),
        )
    }

    #[test]
    fn welcome_begins_only_on_success_and_respects_reduced_motion() {
        let mut wizard = wizard();
        wizard.step = 3;
        wizard
            .tx
            .send(Event::Finished(Err(anyhow::anyhow!("disk full"))))
            .unwrap();
        wizard.update_checks(|_| panic!("No sound after a failed deployment"));
        assert!(wizard.completed_at.is_none());
        assert!(!wizard.error.is_empty());
        wizard.error.clear();
        wizard.step = 4;
        let before = Instant::now();
        wizard.tx.send(Event::Finished(Ok(()))).unwrap();
        let mut played = None;
        wizard.update_checks(|motion| played = Some(motion));
        assert_eq!(played, Some(wizard.motion));
        assert!(wizard.completed_at.unwrap() >= before);
        wizard.update_checks(|_| panic!("No replay on the next frame"));
        assert_eq!(wizard.step, 0);
        assert!(!wizard.ready());
        assert_eq!(progress(Duration::ZERO, true), 0.);
        assert_eq!(progress(Duration::ZERO, false), 1.);
        assert_eq!(progress(Duration::from_secs(2), true), 1.);
    }

    #[test]
    fn muted_setup_and_launch_retries_do_not_play_a_chime() {
        let mut wizard = wizard();
        wizard.welcome_sound = false;
        wizard.tx.send(Event::Finished(Ok(()))).unwrap();
        wizard.update_checks(|_| panic!("Muted setup played a sound"));
        assert!(wizard.completed_at.is_some());
        wizard.welcome_sound = true;
        wizard.error = "Unable to start".into();
        wizard.update_checks(|_| panic!("Launch error replayed the chime"));
    }

    #[test]
    fn welcome_pcm_fits_the_player_and_check_animation() {
        let animated = samples(true);
        assert!(animated.len() <= 2 * 24_000 * 2);
        assert_eq!(animated.len() % 2, 0);
        assert!(animated[..LEAD_BYTES].iter().all(|&b| b == 0));
        assert_eq!(samples(false), &animated[LEAD_BYTES..]);
        let has_audio = |pcm: &[u8]| {
            pcm.as_chunks::<2>()
                .0
                .iter()
                .any(|s| i16::from_le_bytes(*s).unsigned_abs() > 512)
        };
        assert!(has_audio(&samples(false)[..48 * 60]));
        let check_ms = (CHECK_START * INTRO.as_secs_f32() * 1000.) as usize;
        assert!(has_audio(&animated[check_ms * 48..(check_ms + 120) * 48]));
        assert!(animated.len() as f32 / 48_000. <= INTRO.as_secs_f32());
    }

    #[test]
    fn header_and_welcome_loop_without_restarting_the_intro() {
        let ctx = egui::Context::default();
        configure(&ctx);
        let mut wizard = wizard();
        wizard.en = false;
        for (welcome, width) in [(false, 410.), (false, 592.), (true, 592.)] {
            let mut draw = |ms, motion, focused| {
                wizard.motion = motion;
                let elapsed = Duration::from_millis(ms);
                let mut out = egui::FullOutput::default();
                // Let initial layout and repaint requests from the last frame settle.
                for _ in 0..4 {
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 596.))),
                        focused,
                        ..Default::default()
                    };
                    out = ctx.run(input, |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                if welcome {
                                    wizard.welcome(ui, elapsed);
                                } else {
                                    let phase = glow_phase(ui, elapsed, Duration::ZERO, motion);
                                    header(ui, &mut wizard.en, &mut wizard.welcome_sound, phase);
                                }
                            });
                    });
                }
                (
                    out.shapes,
                    out.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
                )
            };
            let (start, delay) = draw(3500, true, true);
            assert!(delay <= Duration::from_millis(40));
            assert!(start != draw(4700, true, true).0);
            assert!(start == draw(8500, true, true).0);
            assert!(draw(8500, true, false).1 > Duration::from_millis(40));
            let (still, delay) = draw(3500, false, true);
            assert!(delay > Duration::from_millis(40));
            assert!(still == draw(4700, false, true).0);
        }
    }

    #[test]
    fn welcome_keeps_launch_and_close_visible_and_still() {
        for (en, theme) in [
            (false, egui::ThemePreference::Dark),
            (true, egui::ThemePreference::Light),
        ] {
            let ctx = egui::Context::default();
            configure(&ctx);
            ctx.set_theme(theme);
            let mut wizard = wizard();
            wizard.en = en;
            wizard.motion = true;
            wizard.completed_at = Some(Instant::now());
            let l = translate(en);
            for size in [vec2(410., 485.), vec2(490., 540.), vec2(592., 596.)] {
                let screen = Rect::from_min_size(Pos2::ZERO, size);
                for (portable, failed) in [(false, false), (true, false), (false, true)] {
                    wizard.portable = portable;
                    wizard.error = if failed {
                        "Launch failure".into()
                    } else {
                        String::new()
                    };
                    let label = if failed {
                        l("Zkusit znovu", "Try again")
                    } else {
                        l("Spustit BitWave", "Open BitWave")
                    };
                    let mut previous = None;
                    for millis in [0, 650, 2100] {
                        let output = ctx.run(
                            egui::RawInput {
                                screen_rect: Some(screen),
                                ..Default::default()
                            },
                            |ctx| {
                                egui::CentralPanel::default().frame(egui::Frame::NONE).show(
                                    ctx,
                                    |ui| {
                                        wizard.welcome(ui, Duration::from_millis(millis));
                                    },
                                );
                            },
                        );
                        let text_y = |label: &str| {
                            output
                                .shapes
                                .iter()
                                .find_map(|s| match &s.shape {
                                    egui::Shape::Text(t) if t.galley.text() == label => {
                                        Some(t.pos.y)
                                    }
                                    _ => None,
                                })
                                .unwrap_or_else(|| panic!("Missing {label} at {size:?}"))
                        };
                        let launch = text_y(label);
                        let close = text_y(l("Zavřít", "Close"));
                        assert!(
                            launch > screen.center().y
                                && close > launch + 32.
                                && close + 24. <= size.y
                        );
                        if let Some(y) = previous {
                            assert_eq!((launch, close), y);
                        }
                        previous = Some((launch, close));
                    }
                }
            }
        }
    }
}
