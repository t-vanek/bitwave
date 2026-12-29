//! Setup uses vector artwork so it doesn't depend on a particular Windows icon font.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Globe,
    Folder,
    Desktop,
    Disk,
    Shield,
    Chip,
    Install,
    Repair,
    Remove,
    Update,
    Retry,
    Exit,
    Play,
    Back,
    Export,
    Info,
}

impl Icon {
    fn paint(self, ui: &egui::Ui, placed: &egui::AtomLayoutResponse, color: Color32) {
        let Some(rect) = placed.rect(egui::Id::new("setup-symbol")) else {
            return;
        };
        self.draw(ui, rect.center(), color);
    }
    pub(super) fn draw(self, ui: &egui::Ui, c: egui::Pos2, color: Color32) {
        let p = ui.painter();
        let stroke = Stroke::new(1.4_f32, color);
        let path = |points: &[(f32, f32)]| {
            p.add(egui::Shape::line(
                points.iter().map(|(x, y)| c + vec2(*x, *y)).collect(),
                stroke,
            ));
        };
        let outline = |y, width, height| {
            p.rect_stroke(
                egui::Rect::from_center_size(c + vec2(0., y), vec2(width, height)),
                2,
                stroke,
                egui::StrokeKind::Middle,
            );
        };
        match self {
            Self::Globe => {
                p.circle_stroke(c, 7.3, stroke);
                path(&[(-7., 0.), (7., 0.)]);
                for sign in [-1., 1.] {
                    path(&[
                        (0., -7.),
                        (sign * 2.2, -4.),
                        (sign * 3., 0.),
                        (sign * 2.2, 4.),
                        (0., 7.),
                    ]);
                }
            }
            Self::Folder => {
                path(&[
                    (-8., 6.),
                    (-8., -6.),
                    (-2., -6.),
                    (0., -4.),
                    (8., -4.),
                    (8., 6.),
                    (-8., 6.),
                ]);
                path(&[(-8., -1.), (8., -1.)]);
            }
            Self::Desktop => {
                outline(-1.5, 15., 11.);
                path(&[(0., 4.), (0., 7.)]);
                path(&[(-4., 7.), (4., 7.)]);
            }
            Self::Disk => {
                outline(3., 16., 6.);
                path(&[(-8., 1.), (-5., -6.), (5., -6.), (8., 1.)]);
                p.circle_filled(c + vec2(4.5, 3.), 1., color);
            }
            Self::Shield => {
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
            Self::Chip => {
                outline(0., 11., 11.);
                outline(0., 5., 5.);
                for x in [-3., 0., 3.] {
                    for y in [-1., 1.] {
                        path(&[(x, y * 5.5), (x, y * 8.)]);
                        path(&[(y * 5.5, x), (y * 8., x)]);
                    }
                }
            }
            Self::Install | Self::Export => {
                let sign = if matches!(self, Self::Install) {
                    1.
                } else {
                    -1.
                };
                path(&[(0., -2. - sign * 6.), (0., -2. + sign * 5.)]);
                path(&[
                    (-4.5, -2. + sign * 0.5),
                    (0., -2. + sign * 5.),
                    (4.5, -2. + sign * 0.5),
                ]);
                path(&[(-7., 3.), (-7., 7.), (7., 7.), (7., 3.)]);
            }
            Self::Repair => {
                path(&[
                    (7., -3.),
                    (4., 0.),
                    (1., -1.),
                    (0., -4.),
                    (3., -7.),
                    (-1., -7.),
                    (-4., -4.),
                    (-4., 0.),
                    (-8., 4.),
                    (-5., 7.),
                    (0., 2.),
                    (4., 2.),
                    (7., -1.),
                    (7., -3.),
                ]);
            }
            Self::Retry | Self::Update => {
                let arc =
                    (0..=26).map(|i| c + egui::Vec2::angled(0.35 + 5.25 * i as f32 / 26.) * 7.);
                p.add(egui::Shape::line(arc.collect(), stroke));
                path(&[(1., -4.), (6., -4.), (6., -9.)]);
            }
            Self::Remove => {
                path(&[(-7., -5.), (7., -5.)]);
                path(&[(-3., -5.), (-3., -8.), (3., -8.), (3., -5.)]);
                path(&[(-5.5, -5.), (-4.5, 7.), (4.5, 7.), (5.5, -5.)]);
                for x in [-1.6, 1.6] {
                    path(&[(x, -2.), (x, 4.)]);
                }
            }
            Self::Exit => {
                path(&[(1., -7.), (-7., -7.), (-7., 7.), (1., 7.)]);
                path(&[(-2., 0.), (8., 0.)]);
                path(&[(4., -4.), (8., 0.), (4., 4.)]);
            }
            Self::Play => {
                path(&[(-5., -7.), (7., 0.), (-5., 7.), (-5., -7.)]);
            }
            Self::Back => {
                path(&[(7., 0.), (-7., 0.)]);
                path(&[(-1., -6.), (-7., 0.), (-1., 6.)]);
            }
            Self::Info => {
                p.circle_stroke(c, 7.5, stroke);
                p.circle_filled(c - vec2(0., 3.5), 1., color);
                path(&[(0., -1.), (0., 4.)]);
            }
        }
    }

    fn slot() -> egui::Atom<'static> {
        egui::Atom::custom(egui::Id::new("setup-symbol"), vec2(18., 18.))
    }

    pub(super) fn mode(
        self,
        ui: &mut egui::Ui,
        width: f32,
        selected: bool,
        label: &str,
    ) -> egui::Response {
        ui.add_sized([width, 38.], |ui: &mut egui::Ui| {
            let placed = egui::Button::selectable(selected, (Self::slot(), label)).atom_ui(ui);
            self.paint(
                ui,
                &placed,
                ui.style()
                    .interact_selectable(&placed.response, selected)
                    .text_color(),
            );
            placed.response
        })
    }

    pub(super) fn button(
        self,
        ui: &mut egui::Ui,
        label: &str,
        min_size: egui::Vec2,
    ) -> egui::Response {
        let placed = egui::Button::new((Self::slot(), label))
            .min_size(min_size)
            .atom_ui(ui);
        self.paint(
            ui,
            &placed,
            ui.style().interact(&placed.response).text_color(),
        );
        placed.response
    }
    pub(super) fn caption(
        self,
        ui: &mut egui::Ui,
        label: RichText,
        color: Color32,
    ) -> egui::Response {
        let placed = egui::AtomLayout::new((Self::slot(), label))
            .gap(7.)
            .show(ui);
        self.paint(ui, &placed, color);
        placed.response
    }
    pub(super) fn primary(self, ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
        self.primary_sized(ui, label, enabled, ACTION_HEIGHT, 15.)
    }
    pub(super) fn primary_sized(
        self,
        ui: &mut egui::Ui,
        label: &str,
        enabled: bool,
        height: f32,
        font_size: f32,
    ) -> egui::Response {
        let ink = if ui.visuals().dark_mode {
            INK
        } else {
            Color32::WHITE
        };
        let button = egui::Button::new((
            Self::slot(),
            RichText::new(label).size(font_size).strong().color(ink),
        ))
        .fill(accent(ui))
        .corner_radius(5);
        ui.add_sized([ui.available_width(), height], |ui: &mut egui::Ui| {
            if !enabled {
                ui.disable();
            }
            let placed = button.atom_ui(ui);
            self.paint(ui, &placed, ink);
            placed.response
        })
    }
}

#[derive(Clone, Copy, Default)]
enum HintSource {
    #[default]
    Pointer,
    Keyboard,
    Dismissed,
}

pub(super) fn track_input(ctx: &egui::Context) {
    // Esc must also dismiss help under a stationary mouse cursor.
    let source = ctx.input(|i| {
        if i.key_pressed(egui::Key::Tab) {
            Some(HintSource::Keyboard)
        } else if i
            .events
            .iter()
            .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        {
            Some(HintSource::Dismissed)
        } else if i.pointer.any_pressed()
            || i.events
                .iter()
                .any(|e| matches!(e, egui::Event::PointerMoved(_)))
        {
            Some(HintSource::Pointer)
        } else {
            None
        }
    });
    if let Some(value) = source {
        ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, value));
    }
}

pub(super) trait Hint: Sized {
    fn hint(self, text: &str) -> Self {
        self.hint_at(text, egui::RectAlign::BOTTOM_START)
    }

    fn mode_hint(self, en: bool, portable: bool) -> Self {
        // Keep the destination and its Change button visible below the two cards.
        let align = if portable {
            egui::RectAlign::TOP_END
        } else {
            egui::RectAlign::TOP_START
        };
        self.hint_at(mode_hint(en, portable), align)
    }

    fn hint_at(self, text: &str, align: egui::RectAlign) -> Self;
}

impl Hint for egui::Response {
    fn hint_at(self, text: &str, align: egui::RectAlign) -> Self {
        let source = self
            .ctx
            .data(|d| d.get_temp::<HintSource>(egui::Id::NULL).unwrap_or_default());
        let mut tip = match source {
            HintSource::Keyboard if self.has_focus() => egui::Tooltip::for_widget(&self),
            HintSource::Keyboard | HintSource::Dismissed => return self,
            HintSource::Pointer if self.enabled() => egui::Tooltip::for_enabled(&self),
            HintSource::Pointer => egui::Tooltip::for_disabled(&self),
        };
        tip.popup = tip.popup.align(align);
        tip.show(|ui| {
            ui.label(text);
        });
        self
    }
}

pub(super) fn sound_toggle(ui: &mut egui::Ui, enabled: &mut bool, en: bool) {
    let l = translate(en);
    let response = ui.add_sized([34., 32.], egui::Button::new(""));
    if response.clicked() {
        *enabled = !*enabled;
    }
    let label = if *enabled {
        l(
            "Vypnout zvuk po dokončení instalace",
            "Mute the setup completion sound",
        )
    } else {
        l(
            "Zapnout zvuk po dokončení instalace",
            "Enable the setup completion sound",
        )
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let c = response.rect.center();
    let ink = ui.style().interact(&response).text_color();
    let stroke = Stroke::new(1.45_f32, ink);
    let p = ui.painter();
    p.add(egui::Shape::closed_line(
        vec![
            c + vec2(-8., -3.),
            c + vec2(-5., -3.),
            c + vec2(-0.5, -7.),
            c + vec2(-0.5, 7.),
            c + vec2(-5., 3.),
            c + vec2(-8., 3.),
        ],
        stroke,
    ));
    if *enabled {
        for radius in [4., 8.] {
            p.add(egui::Shape::line(
                (0..=10)
                    .map(|k| c + egui::Vec2::angled(k as f32 * 0.15 - 0.75) * radius)
                    .collect(),
                stroke,
            ));
        }
    } else {
        for y in [-2.5, 2.5] {
            p.line_segment([c + vec2(3., y), c + vec2(8., -y)], stroke);
        }
    }
    response.hint(label);
}

fn mode_hint(en: bool, portable: bool) -> &'static str {
    let l = translate(en);
    if portable {
        l(
            "Na USB přeneseš program. Identita a historie zůstanou v účtu Windows na tomto počítači.",
            "You can move the app on a USB drive. Your identity and history stay in your Windows account on this PC.",
        )
    } else {
        l(
            "Instalace i odebrání pro tvůj účet fungují bez práv správce. Odebrat BitWave můžeš i v Nastavení Windows.",
            "Install or uninstall for your account without administrator rights. You can also uninstall from Windows Settings.",
        )
    }
}

impl Wizard {
    pub(super) fn action_hint(&self) -> (Icon, &'static str) {
        let l = translate(self.en);
        match self.decision() {
            Decision::Busy => (
                Icon::Exit,
                l(
                    "Ukončení potvrď v BitWave. Přeruší hlasový hovor a sdílení obrazovky.",
                    "Confirm in BitWave. Exiting ends calls and screen sharing.",
                ),
            ),
            Decision::Blocked => (
                Icon::Retry,
                l(
                    "Po odstranění problému spusť kontrolu znovu. Instalace se sama nespustí.",
                    "Run the checks again after fixing the problem. Installation will not start automatically.",
                ),
            ),
            Decision::Checking => (
                Icon::Retry,
                l(
                    "Počkej, až instalátor dokončí kontrolu.",
                    "Wait for setup to finish checking.",
                ),
            ),
            Decision::Ready => match self.action() {
                Action::Install => (
                    Icon::Install,
                    l(
                        "Nainstaluje BitWave pro aktuální účet Windows do zvolené složky.",
                        "Install BitWave to the selected folder for this Windows account.",
                    ),
                ),
                Action::Portable => (
                    Icon::Folder,
                    l(
                        "Vytvoří samostatnou složku programu bez zástupců a registrace ve Windows.",
                        "Create the app folder without shortcuts or Windows registration.",
                    ),
                ),
                Action::Repair => (
                    Icon::Repair,
                    l(
                        "Doplní chybějící soubory a nahradí poškozené. Osobní data zůstanou zachovaná.",
                        "Restore missing or damaged files and keep your personal data.",
                    ),
                ),
                Action::Update => (
                    Icon::Update,
                    l(
                        "Připraví novou verzi. BitWave ji aktivuje při příštím spuštění.",
                        "Prepare the new version. BitWave activates it on the next launch.",
                    ),
                ),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, RawInput, Rect, pos2};

    #[test]
    fn tab_replaces_hover_help_and_escape_dismisses_it() {
        let ctx = egui::Context::default();
        configure(&ctx);
        for frame in 0..24 {
            let events = match frame {
                1 => vec![Event::PointerMoved(pos2(10., 10.))],
                2 => vec![Event::PointerMoved(pos2(200., 24.))],
                8 | 13 => vec![Event::Key {
                    key: if frame == 8 { Key::Tab } else { Key::Escape },
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                18 => vec![Event::PointerMoved(pos2(210., 24.))],
                _ => vec![],
            };
            let output = ctx.run(
                RawInput {
                    time: Some(frame as f64 / 4.),
                    events,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(410., 485.))),
                    ..Default::default()
                },
                |ctx| {
                    track_input(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            Icon::Desktop
                                .mode(ui, 150., true, "Account")
                                .hint("Keyboard help");
                            Icon::Folder
                                .mode(ui, 150., false, "Portable")
                                .hint("Mouse help");
                        });
                    });
                },
            );
            let has = |label| {
                output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label))
            };
            let visible = (has("Keyboard help"), has("Mouse help"));
            match frame {
                7 | 23 => assert_eq!(visible, (false, true)),
                11 => assert_eq!(visible, (true, false)),
                17 => assert_eq!(visible, (false, false)),
                _ => {}
            }
        }
    }

    #[test]
    fn speaker_toggle_works_at_minimum_width_in_both_languages() {
        let ctx = egui::Context::default();
        configure(&ctx);
        for mut en in [false, true] {
            let mut enabled = true;
            let pos = pos2(234., 39.);
            for frame in 0..5 {
                let mut events = vec![Event::PointerMoved(pos)];
                if frame > 0 {
                    events.push(Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: frame % 2 == 1,
                        modifiers: Modifiers::NONE,
                    });
                }
                let _ = ctx.run(
                    RawInput {
                        events,
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(410., 485.))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                header(ui, &mut en, &mut enabled, 0.);
                            });
                    },
                );
                if frame == 2 {
                    assert!(!enabled);
                }
            }
            assert!(enabled);
        }
    }

    #[test]
    fn primary_hint_tracks_language_destination_and_blockers() {
        let mut wizard = Wizard::new(
            setup::Bundle {
                image: vec![],
                split: 0,
            },
            "C:/account".into(),
            "D:/portable".into(),
        );
        wizard.report = Some(Report::default());
        wizard.scan = Some(Ok(Scan::default()));
        wizard.en = false;
        assert!(matches!(wizard.action_hint().0, Icon::Install));
        let cz = wizard.action_hint().1;
        wizard.en = true;
        assert_ne!(wizard.action_hint().1, cz);
        wizard.portable = true;
        assert!(matches!(wizard.action_hint().0, Icon::Folder));
        wizard.busy = true;
        assert!(matches!(wizard.action_hint().0, Icon::Exit));
        wizard.error = "Unable to write".into();
        assert!(matches!(wizard.action_hint().0, Icon::Retry));
    }
}
