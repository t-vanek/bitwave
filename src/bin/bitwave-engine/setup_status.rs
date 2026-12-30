//! Single installation decision. Optional media and device features never block setup.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Decision {
    Checking,
    Ready,
    Busy,
    Blocked,
}

impl Wizard {
    pub(super) fn decision(&self) -> Decision {
        if !self.error.is_empty() || matches!(self.scan, Some(Err(_))) {
            Decision::Blocked
        } else if self.report.is_none() || self.scan.is_none() {
            Decision::Checking
        } else if self.busy {
            Decision::Busy
        } else {
            Decision::Ready
        }
    }
    fn reason(&self) -> &'static str {
        let l = translate(self.en);
        let reason = self
            .scan
            .as_ref()
            .and_then(|r| r.as_ref().err())
            .unwrap_or(&self.error);
        if reason.contains("24H2") {
            l(
                "Vyžaduje Windows 11 24H2 nebo novější, 64 bitů.",
                "Requires Windows 11 24H2 or newer, 64-bit.",
            )
        } else if reason.contains("volného místa") || reason.contains("os error 112") {
            l(
                "Uvolni místo na disku a zopakuj kontrolu.",
                "Free up disk space and check again.",
            )
        } else if reason.contains("Folder not writable") || reason.contains("os error 5)") {
            l(
                "Vyber složku, do které může tvůj účet zapisovat.",
                "Choose a folder your account can write to.",
            )
        } else if reason.contains("current directory is occupied") {
            l(
                "Složka current je obsazená. Zkontroluj její obsah před aktualizací.",
                "The current folder is occupied. Check its contents before updating.",
            )
        } else if reason.contains("Drive missing") {
            l(
                "Připoj chybějící disk nebo vyber jinou složku.",
                "Connect the missing drive or choose another folder.",
            )
        } else if reason.contains("absolute app directory") {
            l(
                "Vyber úplnou cestu včetně složky aplikace.",
                "Select a full path including the application folder.",
            )
        } else if reason.contains("already installed for this account") {
            l(
                "Spusť už nainstalovanou verzi nebo vyber novější vydání.",
                "Open the installed version or select a newer release.",
            )
        } else if reason.contains("rolled back") {
            l(
                "Změny byly vráceny. Zkontroluj složku a zkus to znovu.",
                "Changes were undone. Check the folder and retry.",
            )
        } else if reason.contains("Incomplete recovery") {
            l(
                "Obnova není úplná. V podrobnostech najdeš zálohu.",
                "Recovery incomplete. See details for the backup.",
            )
        } else if reason.contains("newer installer")
            || reason.contains("starší aktualizaci")
            || reason.contains("novější verz")
        {
            l(
                "Dokonči předchozí spuštění nebo použij novější instalátor.",
                "Finish the previous launch or use newer setup.",
            )
        } else if reason.contains("original installer") || reason.contains("Repair the current") {
            l(
                "Nejdřív spusť instalátor původní verze.",
                "Run the installer for the original version first.",
            )
        } else if reason.contains("Installed copy found") {
            l(
                "Pro tuto složku vyber „Pro můj účet“.",
                "Select “For my account” for this folder.",
            )
        } else if self.report.is_none() {
            l(
                "Kontrola selhala. Ověř původ instalátoru a zkus to znovu.",
                "Checks failed. Verify the installer and try again.",
            )
        } else if !self.error.is_empty() {
            l(
                "Zkontroluj podrobnosti a zopakuj kontrolu.",
                "Review details and run the checks again.",
            )
        } else {
            l(
                "Vyber prázdnou složku, do které můžeš zapisovat.",
                "Choose an empty folder you can write to.",
            )
        }
    }

    pub(super) fn banner(&mut self, ui: &mut egui::Ui) {
        let en = self.en;
        let l = translate(en);
        let dark = ui.visuals().dark_mode;
        let state = self.decision();
        let (color, title, sub) = match state {
            Decision::Ready => {
                let title = match self.action() {
                    Action::Repair => l("BitWave můžeš opravit", "Ready to repair BitWave"),
                    Action::Install => l("BitWave můžeš nainstalovat", "Ready to install BitWave"),
                    Action::Portable => l(
                        "Přenosnou kopii můžeš vytvořit",
                        "Ready to create a portable copy",
                    ),
                    Action::Update => l("BitWave můžeš aktualizovat", "Ready to update BitWave"),
                };
                (
                    accent(ui),
                    title,
                    l(
                        "Všechny požadavky jsou splněny.",
                        "All requirements are met.",
                    ),
                )
            }
            Decision::Blocked => (
                ui.visuals().error_fg_color,
                if self.error.is_empty() || self.report.is_none() {
                    l("BitWave nelze nainstalovat", "Cannot install BitWave")
                } else {
                    l("Instalace se nezdařila", "Setup failed")
                },
                self.reason(),
            ),
            Decision::Busy => (
                if dark {
                    Color32::from_rgb(255, 201, 112)
                } else {
                    Color32::from_rgb(139, 79, 6)
                },
                l("Nejdřív ukonči BitWave", "Close BitWave first"),
                l(
                    "Po ukončení se kontrola sama zopakuje.",
                    "Setup will check again when BitWave exits.",
                ),
            ),
            Decision::Checking => (
                ui.visuals().weak_text_color(),
                l("Kontroluji instalaci…", "Checking setup…"),
                l(
                    "Počkej na dokončení kontroly.",
                    "Please wait while checks finish.",
                ),
            ),
        };
        let narrow = ui.available_width() < 500.;
        let height = if narrow { 88. } else { 72. };
        let (r, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::click());
        let p = ui.painter();
        let hover = response.hovered() || response.has_focus();
        let base = ui.visuals().panel_fill;
        p.rect(
            r,
            6,
            base.lerp_to_gamma(color, if hover { 0.14 } else { 0.08 }),
            Stroke::new(
                1_f32,
                base.lerp_to_gamma(color, if hover { 0.85 } else { 0.35 }),
            ),
            egui::StrokeKind::Inside,
        );
        let c = r.left_center() + vec2(30., 0.);
        let ink = if dark { INK } else { Color32::WHITE };
        p.circle_filled(c, 14., color);
        let stroke = Stroke::new(2.2_f32, ink);
        let line = |from: (f32, f32), to: (f32, f32)| {
            p.line_segment([c + vec2(from.0, from.1), c + vec2(to.0, to.1)], stroke);
        };
        match state {
            Decision::Ready => {
                line((-6., 0.), (-1.5, 4.5));
                line((-1.5, 4.5), (6.5, -4.5));
            }
            Decision::Blocked => {
                line((-4.5, -4.5), (4.5, 4.5));
                line((4.5, -4.5), (-4.5, 4.5));
            }
            Decision::Busy => {
                line((0., -7.), (0., 2.));
                p.circle_filled(c + vec2(0., 6.), 1.4, ink);
            }
            Decision::Checking => {
                line((0., -8.), (0., 0.));
                line((0., 0.), (5., 3.));
            }
        }
        let max_width = r.width() - if narrow { 86. } else { 178. };
        let text = ui.visuals().text_color();
        let muted = ui.visuals().weak_text_color();
        let heading = p.layout(
            title.into(),
            egui::FontId::proportional(if narrow { 15. } else { 17. }),
            text,
            max_width,
        );
        let hint = p.layout(
            sub.into(),
            egui::FontId::proportional(13.),
            muted,
            max_width,
        );
        let start = egui::pos2(
            r.left() + 56.,
            r.center().y - (heading.size().y + hint.size().y + 2.) * 0.5,
        );
        let next = start + vec2(0., heading.size().y + 2.);
        p.galley(start, heading, text);
        p.galley(next, hint, muted);
        let action = if self.info {
            l("Zpět", "Back")
        } else {
            l("Podrobnosti", "Details")
        };
        let edge = r.right_center() - vec2(20., 0.);
        if !narrow {
            p.text(
                edge - vec2(13., 0.),
                egui::Align2::RIGHT_CENTER,
                action,
                egui::FontId::proportional(13.),
                color,
            );
        }
        let offset = if self.info { 3. } else { -3. };
        p.add(egui::Shape::line(
            vec![
                edge + vec2(offset, -5.),
                edge - vec2(offset, 0.),
                edge + vec2(offset, 5.),
            ],
            Stroke::new(1.6_f32, color),
        ));
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                format!("{title}. {sub} {action}"),
            )
        });
        let hint = if self.info {
            l("Zpět k volbám instalace.", "Go back to setup options.")
        } else {
            l(
                "Zobrazí výsledky kontroly počítače, balíčku a složky.",
                "View the computer, package and folder checks.",
            )
        };
        if response
            .hint(hint)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.info = !self.info;
        }
    }
}
