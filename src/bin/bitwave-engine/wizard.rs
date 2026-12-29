use super::*;
pub(super) use diagnostics::inspect;
use diagnostics::{Report, Scan, VERSION};
use eframe::egui::{self, Color32, RichText, Stroke, pos2, vec2};
use std::os::windows::ffi::OsStringExt;
use std::sync::{Arc, mpsc};
#[path = "../../fluent_colors.rs"]
mod fluent_colors;
use fluent_colors::{ACCENT, BG, BORDER, FIELD, INK, PANEL, SUB, TEXT};
#[path = "../../app_icon.rs"]
mod app_icon;
#[path = "../../aurora.rs"]
mod aurora;
#[path = "setup_aurora.rs"]
mod setup_aurora;
#[path = "setup_remove_ui.rs"]
mod setup_remove_ui;
use setup_remove_ui::Removal;
pub(crate) use setup_remove_ui::uninstall;
#[path = "setup_icons.rs"]
mod setup_icons;
#[path = "setup_welcome.rs"]
mod setup_welcome;
use setup_icons::{Hint, Icon};
unsafe extern "C" {
    fn bue_choose(out: *mut u16, len: u32) -> i32;
    fn bue_preferences() -> i32;
}
fn choose() -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    let n = unsafe { bue_choose(buf.as_mut_ptr(), buf.len() as u32) };
    (n > 0).then(|| PathBuf::from(std::ffi::OsString::from_wide(&buf[..n as usize])))
}

enum Event {
    Checked(Result<Report>),
    Scanned(u64, Result<Scan>),
    Step(u8),
    Finished(Result<()>),
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Action {
    Install,
    Portable,
    Repair,
    Update,
}
impl Action {
    fn for_target(state: Option<&State>, portable: bool) -> Self {
        match state {
            Some(s) if s.current.version == VERSION => Self::Repair,
            Some(_) => Self::Update,
            None if portable => Self::Portable,
            None => Self::Install,
        }
    }
    fn text(self, en: bool) -> [&'static str; 3] {
        match (self, en) {
            (Self::Install, false) => [
                "Instalace BitWave",
                "Nainstalovat BitWave",
                "Instalace dokončena",
            ],
            (Self::Portable, false) => [
                "Přenosná kopie",
                "Vytvořit přenosnou kopii",
                "Přenosná kopie je připravena",
            ],
            (Self::Repair, false) => ["Oprava BitWave", "Opravit BitWave", "Oprava dokončena"],
            (Self::Update, false) => [
                "Aktualizace BitWave",
                "Aktualizovat BitWave",
                "Aktualizace je připravena",
            ],
            (Self::Install, true) => [
                "Install BitWave",
                "Install BitWave",
                "Installation complete",
            ],
            (Self::Portable, true) => [
                "Portable copy",
                "Create portable copy",
                "Portable copy is ready",
            ],
            (Self::Repair, true) => ["Repair BitWave", "Repair BitWave", "Files restored"],
            (Self::Update, true) => ["Update BitWave", "Update BitWave", "Update prepared"],
        }
    }
}
#[path = "setup_status.rs"]
mod setup_status;
use setup_status::Decision;
struct Wizard {
    removal: Option<Removal>,
    info: bool,
    bundle: Arc<setup::Bundle>,
    rx: mpsc::Receiver<Event>,
    tx: mpsc::Sender<Event>,
    report: Option<Report>,
    scan: Option<Result<Scan, String>>,
    serial: u64,
    deadline: Option<Instant>,
    paths: [String; 2],
    portable: bool,
    desktop: bool,
    startup: bool,
    en: bool,
    motion: bool,
    welcome_sound: bool,
    started: Instant,
    checked: Instant,
    busy: bool,
    step: u8,
    completed_at: Option<Instant>,
    error: String,
    notice: String,
}
impl Wizard {
    fn new(bundle: setup::Bundle, normal: PathBuf, portable: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel();
        let prefs = unsafe { bue_preferences() };
        let use_portable =
            !normal.join(STATE).exists() && setup::detect_mode(&portable) == Some(true);
        Self {
            removal: Removal::detect(),
            bundle: Arc::new(bundle),
            rx,
            tx,
            report: None,
            scan: None,
            serial: 0,
            deadline: None,
            paths: [normal, portable].map(|p| p.to_string_lossy().into_owned()),
            portable: use_portable,
            desktop: false,
            startup: false,
            en: prefs & 1 != 0,
            info: false,
            motion: prefs & 2 != 0,
            welcome_sound: true,
            started: Instant::now(),
            checked: Instant::now(),
            busy: false,
            step: 0,
            completed_at: None,
            error: String::new(),
            notice: String::new(),
        }
    }
    fn inspect(&mut self) {
        self.info = false;
        self.report = None;
        self.invalidate();
        let bundle = self.bundle.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Event::Checked(inspect(&bundle)));
        });
    }
    fn path(&self) -> &str {
        &self.paths[self.portable as usize]
    }
    fn invalidate(&mut self) {
        self.error.clear();
        self.notice.clear();
        self.scan = None;
        self.busy = false;
        self.serial += 1;
        self.deadline = Some(Instant::now() + Duration::from_millis(220));
    }
    fn state(&self) -> Option<&State> {
        self.scan.as_ref()?.as_ref().ok()?.state.as_ref()
    }
    fn action(&self) -> Action {
        Action::for_target(self.state(), self.portable)
    }
    fn ready(&self) -> bool {
        !self.removing()
            && self.decision() == Decision::Ready
            && self.step == 0
            && self.completed_at.is_none()
    }
    fn update_checks(&mut self, play_welcome: impl FnOnce(bool)) {
        if self.removing() || self.completed_at.is_some() {
            return;
        }
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Checked(Ok(r)) => {
                    self.report = Some(r);
                    self.deadline = Some(Instant::now());
                }
                Event::Checked(Err(e)) => {
                    self.error = format!("{e:#}");
                    self.deadline = None;
                }
                Event::Scanned(id, result) if id == self.serial => {
                    self.removal = Removal::detect();
                    self.scan = Some(result.map_err(|e| format!("{e:#}")));
                    self.check_running();
                }
                Event::Scanned(..) => (),
                Event::Step(n) => self.step = n,
                Event::Finished(Ok(())) => {
                    self.step = 0;
                    // Start both timelines here, never from a paint pass or a launch retry.
                    if self.welcome_sound {
                        play_welcome(self.motion);
                    }
                    self.completed_at = Some(Instant::now());
                    return;
                }
                Event::Finished(Err(e)) => {
                    self.step = 0;
                    self.invalidate();
                    self.error = format!("{e:#}");
                }
            }
        }
        if self.step > 0 {
            return;
        }
        if let Some(report) = &self.report
            && self.deadline.is_some_and(|t| Instant::now() >= t)
        {
            self.deadline = None;
            let (id, root, portable, tx, report) = (
                self.serial,
                PathBuf::from(self.path()),
                self.portable,
                self.tx.clone(),
                report.clone(),
            );
            std::thread::spawn(move || {
                let _ = tx.send(Event::Scanned(id, Scan::check(&root, portable, &report)));
            });
        }
        if self.state().is_some() && self.checked.elapsed() >= Duration::from_millis(950) {
            self.check_running();
        }
    }
    fn check_running(&mut self) {
        let previously = self.busy;
        self.busy = self
            .state()
            .is_some_and(|s| diagnostics::busy(Path::new(self.path()), s));
        self.checked = Instant::now();
        if previously && !self.busy {
            self.invalidate();
        }
    }
    fn activate(&mut self) {
        if self.removing() {
            return;
        }
        match self.decision() {
            Decision::Ready => {
                self.info = false;
                self.begin();
            }
            Decision::Blocked => {
                self.info = false;
                if self.report.is_none() || !self.error.is_empty() {
                    self.inspect();
                } else {
                    self.invalidate();
                }
            }
            Decision::Busy => {
                let l = translate(self.en);
                self.info = false;
                if let Some(state) = self.state() {
                    let result = diagnostics::client(Path::new(self.path()), state, true);
                    self.notice = if result == 2 {
                        l(
                            "Potvrď ukončení v BitWave. Hovory a sdílení se ukončí.",
                            "Confirm exit in BitWave. Calls and sharing will end.",
                        )
                    } else {
                        l(
                            "Ukonči BitWave přes ikonu v oznamovací oblasti.",
                            "Exit BitWave from the notification area.",
                        )
                    }
                    .into();
                }
            }
            Decision::Checking => {}
        }
    }

    fn begin(&mut self) {
        if !self.ready() {
            return;
        }
        self.error.clear();
        self.notice.clear();
        self.step = 1;
        let opts = setup::Options {
            path: self.path().into(),
            portable: self.portable,
            desktop: self.desktop,
            startup: self.startup,
        };
        let bundle = self.bundle.clone();
        let tx = self.tx.clone();
        let expected = self.state().cloned();
        std::thread::spawn(move || {
            let result = setup::deploy_checked(&bundle, &opts, expected, |n| {
                let _ = tx.send(Event::Step(n));
            });
            let _ = tx.send(Event::Finished(result));
        });
    }
}

#[test]
fn setup_ignores_stale_path_checks_and_retains_each_destination() {
    let mut wizard = Wizard::new(
        setup::Bundle {
            image: Vec::new(),
            split: 0,
        },
        "C:/account".into(),
        "D:/portable".into(),
    );
    wizard.report = Some(Report::default());
    wizard.portable = true;
    wizard.invalidate();
    wizard
        .tx
        .send(Event::Scanned(0, Ok(Scan::default())))
        .unwrap();
    wizard.update_checks(|_| panic!("No sound during checks"));
    assert!(!wizard.ready());
    assert_eq!(wizard.path(), "D:/portable");
    wizard
        .tx
        .send(Event::Scanned(1, Ok(Scan::default())))
        .unwrap();
    wizard.update_checks(|_| panic!("No sound during checks"));
    assert_eq!(wizard.action(), Action::Portable);
    assert!(wizard.ready());
    wizard.portable = false;
    wizard.invalidate();
    assert_eq!(wizard.path(), "C:/account");
    assert!(!wizard.ready());
}
pub fn show(bundle: setup::Bundle, normal: PathBuf, portable: PathBuf) -> Result<()> {
    let mut ui = Wizard::new(bundle, normal, portable);
    ui.inspect();
    window(ui.en, ui)
}

fn window(en: bool, ui: impl eframe::App + 'static) -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(app_icon::app_icon(INK, ACCENT))
            .with_inner_size([592., 596.])
            .with_min_inner_size([410., 485.]),
        centered: true,
        ..Default::default()
    };
    let title = if en {
        "BitWave · Setup"
    } else {
        "BitWave · Instalace"
    };
    eframe::run_native(
        title,
        options,
        Box::new(move |cc| {
            configure(&cc.egui_ctx);
            Ok(Box::new(ui))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}

// Setup runs before a BitWave profile exists. Use the same defaults as the
// desktop, without opening a profile or loading any client code.
fn configure(ctx: &egui::Context) {
    ctx.all_styles_mut(style);
    ctx.set_theme(egui::ThemePreference::Dark);
    if let Some(root) = std::env::var_os("SystemRoot")
        && let Ok(data) = fs::read(PathBuf::from(root).join("Fonts/segoeui.ttf"))
    {
        let mut fonts = egui::FontDefinitions::default();
        fonts
            .font_data
            .insert("segoe".into(), egui::FontData::from_owned(data).into());
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe".into());
        ctx.set_fonts(fonts);
    }
}

fn style(style: &mut egui::Style) {
    style.spacing.tooltip_width = 280.;
    style.spacing.item_spacing = egui::vec2(8., 7.);
    style.spacing.button_padding = egui::vec2(10., 6.);
    for (role, size) in [
        (egui::TextStyle::Body, 14.),
        (egui::TextStyle::Button, 14.),
        (egui::TextStyle::Heading, 21.),
    ] {
        style
            .text_styles
            .insert(role, egui::FontId::proportional(size));
    }
    let v = &mut style.visuals;
    for state in [
        &mut v.widgets.inactive,
        &mut v.widgets.active,
        &mut v.widgets.hovered,
        &mut v.widgets.noninteractive,
        &mut v.widgets.open,
    ] {
        state.corner_radius = 5.into();
    }
    if v.dark_mode {
        v.panel_fill = BG;
        v.error_fg_color = Color32::from_rgb(255, 146, 153);
        v.window_fill = PANEL;
        v.extreme_bg_color = FIELD;
        v.weak_text_color = Some(SUB);
        v.widgets.noninteractive.fg_stroke.color = TEXT;
        v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1_f32, BORDER);
        v.widgets.inactive.fg_stroke.color = TEXT;
        v.widgets.inactive.weak_bg_fill = FIELD;
        v.widgets.inactive.bg_fill = FIELD;
        v.widgets.inactive.bg_stroke = egui::Stroke::new(1_f32, BORDER);
        v.widgets.hovered.weak_bg_fill = FIELD.lerp_to_gamma(ACCENT, 0.1);
        v.widgets.hovered.bg_stroke = egui::Stroke::new(1_f32, ACCENT);
        v.widgets.active.bg_stroke = egui::Stroke::new(1_f32, ACCENT);
        v.widgets.active.weak_bg_fill = FIELD.lerp_to_gamma(ACCENT, 0.18);
        v.selection.bg_fill = FIELD.lerp_to_gamma(ACCENT, 0.19);
        v.selection.stroke = egui::Stroke::new(1_f32, ACCENT);
    } else {
        v.error_fg_color = Color32::from_rgb(174, 35, 51);
        v.weak_text_color = Some(Color32::from_rgb(74, 89, 102));
        v.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(29, 40, 52);
        v.widgets.inactive.bg_stroke = Stroke::new(1_f32, Color32::from_rgb(161, 172, 184));
    }
}

fn accent(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        ACCENT
    } else {
        Color32::from_rgb(16, 123, 110)
    }
}

// Keep the decorative loop independent of deployment and the one-shot welcome.
fn glow_phase(ui: &egui::Ui, elapsed: Duration, intro: Duration, motion: bool) -> f32 {
    if !motion {
        return 0.;
    }
    if ui.input(|i| i.focused && !i.viewport().minimized.unwrap_or(false)) {
        let delay = if elapsed < intro { 16 } else { 40 };
        ui.ctx().request_repaint_after(Duration::from_millis(delay));
    }
    // Reduce time before converting to f32, even when setup has been open for hours.
    const CYCLE_SECS: f64 = 5.;
    // Negative phase during the entrance keeps the wave moving through its end.
    let seconds = (elapsed.as_secs_f64() - intro.as_secs_f64()) % CYCLE_SECS;
    (seconds / CYCLE_SECS) as f32 * std::f32::consts::TAU
}

fn header(ui: &mut egui::Ui, en: &mut bool, sound: &mut bool, phase: f32) {
    draw_header(ui, en, Some(sound), phase);
}
fn draw_header(ui: &mut egui::Ui, en: &mut bool, sound: Option<&mut bool>, phase: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 78.), egui::Sense::hover());
    let mint = accent(ui);
    let p = ui.painter().with_clip_rect(r);
    let base = ui.visuals().window_fill;
    p.rect_filled(r, 0, base);
    setup_aurora::paint(ui, r, setup_aurora::View::Header, phase);
    p.hline(
        r.x_range(),
        r.bottom(),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    let at = r.left_center() + vec2(38., 0.);
    for (i, h) in [5., 10., 15., 8., 5.].into_iter().enumerate() {
        p.vline(
            at.x + (i as f32 - 2.) * 6.,
            at.y - h..=at.y + h,
            Stroke::new(3_f32, mint),
        );
    }
    p.text(
        at + vec2(26., -8.),
        egui::Align2::LEFT_CENTER,
        "BitWave",
        egui::FontId::proportional(23.),
        ui.visuals().text_color(),
    );
    p.text(
        at + vec2(26., 14.),
        egui::Align2::LEFT_CENTER,
        format!("{VERSION}  ·  Windows x64"),
        egui::FontId::proportional(12.),
        ui.visuals().weak_text_color(),
    );
    header_controls(ui, en, r, sound);
}

fn header_controls(ui: &mut egui::Ui, en: &mut bool, r: egui::Rect, sound: Option<&mut bool>) {
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(r.shrink2(vec2(22., 0.)))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            if Icon::Globe
                .button(ui, if *en { "English" } else { "Čeština" }, vec2(0., 32.))
                .hint(if *en {
                    "Switch setup to Czech"
                } else {
                    "Přepnout instalátor do angličtiny"
                })
                .clicked()
            {
                *en = !*en;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(
                    if *en {
                        "BitWave · Setup"
                    } else {
                        "BitWave · Instalace"
                    }
                    .into(),
                ));
            }
            let dark = ui.visuals().dark_mode;
            let response = ui.add_sized([34., 32.], egui::Button::new(""));
            let c = response.rect.center();
            let stroke = Stroke::new(1.35_f32, ui.visuals().text_color());
            let p = ui.painter();
            if dark {
                p.circle_stroke(c, 4., stroke);
                for i in 0..8 {
                    let dir = egui::Vec2::angled(std::f32::consts::TAU * i as f32 / 8.);
                    p.line_segment([c + dir * 6., c + dir * 9.], stroke);
                }
            } else {
                let arc =
                    (0..=20).map(|i| c + egui::Vec2::angled(0.13 + 4.46 * i as f32 / 20.) * 8.);
                let inner = (0..=16).map(|i| {
                    c + vec2(6., -6.) + egui::Vec2::angled(3.43 - 2.15 * i as f32 / 16.) * 7.5
                });
                p.add(egui::Shape::closed_line(arc.chain(inner).collect(), stroke));
            }
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    true,
                    if *en { "Change theme" } else { "Změnit motiv" },
                )
            });
            if response
                .hint(match (*en, dark) {
                    (true, true) => "Light theme",
                    (true, false) => "Dark theme",
                    (false, true) => "Světlý motiv",
                    (false, false) => "Tmavý motiv",
                })
                .clicked()
            {
                ui.ctx().set_theme(if dark {
                    egui::ThemePreference::Light
                } else {
                    egui::ThemePreference::Dark
                });
            }
            if let Some(enabled) = sound {
                setup_icons::sound_toggle(ui, enabled, *en);
            }
        },
    );
}
fn choice(ui: &mut egui::Ui, width: f32, portable: bool, selected: bool, en: bool) -> bool {
    let (title, note) = match (portable, en) {
        (false, false) => (
            "Pro můj účet",
            "Přidá BitWave do nabídky Start bez oprávnění správce.",
        ),
        (true, false) => (
            "Přenosná kopie",
            "Spouštění ze složky nebo USB bez registrace aplikace ve Windows.",
        ),
        (false, true) => (
            "For my account",
            "Adds BitWave to Start without requiring administrator rights.",
        ),
        (true, true) => (
            "Portable copy",
            "Run from a folder or USB drive without registering the app.",
        ),
    };
    let mint = accent(ui);
    let text = ui.visuals().text_color();
    let caption = ui.painter().layout(
        note.into(),
        egui::FontId::proportional(13.),
        ui.visuals().weak_text_color(),
        width - 28.,
    );
    let (r, response) = ui.allocate_exact_size(
        vec2(width, 53. + caption.size().y.max(36.)),
        egui::Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::RadioButton,
            ui.is_enabled(),
            selected,
            title,
        )
    });
    let p = ui.painter();
    let hover = response.hovered() || response.has_focus();
    let line = if selected || hover {
        mint
    } else {
        ui.visuals().widgets.noninteractive.bg_stroke.color
    };
    p.rect(
        r,
        6,
        ui.visuals().window_fill.lerp_to_gamma(
            mint,
            if selected {
                0.09
            } else if hover {
                0.04
            } else {
                0.
            },
        ),
        Stroke::new(if response.has_focus() { 2_f32 } else { 1_f32 }, line),
        egui::StrokeKind::Inside,
    );
    let c = r.min + vec2(23., 23.);
    let icon = if portable {
        Icon::Folder
    } else {
        Icon::Desktop
    };
    icon.draw(ui, c, if selected { mint } else { text });
    let dot = r.right_top() + vec2(-20., 23.);
    p.circle_stroke(
        dot,
        7.,
        Stroke::new(
            1.2_f32,
            if selected {
                mint
            } else {
                ui.visuals().weak_text_color()
            },
        ),
    );
    if selected {
        p.circle_filled(dot, 4., mint);
    }
    p.text(
        c + vec2(19., 0.),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(16.),
        text,
    );
    p.galley(r.min + vec2(14., 39.), caption, text);
    response
        .mode_hint(en, portable)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
const ACTION_HEIGHT: f32 = 44.;
fn tick(ui: &mut egui::Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(16., 18.), egui::Sense::hover());
    let c = r.center();
    ui.painter().add(egui::Shape::line(
        vec![c + vec2(-6., 0.), c + vec2(-2., 4.), c + vec2(6., -5.)],
        Stroke::new(1.9_f32, color),
    ));
}
fn translate(en: bool) -> impl Fn(&'static str, &'static str) -> &'static str {
    move |cz, english| if en { english } else { cz }
}
fn localized_error(s: &str, en: bool) -> String {
    s.split(": ")
        .map(|part| {
            part.split_once(" / ")
                .map_or(part, |(cz, english)| if en { english } else { cz })
        })
        .collect::<Vec<_>>()
        .join(": ")
}

impl Wizard {
    fn device_table(&self, ui: &mut egui::Ui, report: &Report) {
        let en = self.en;
        let l = translate(en);
        let mint = accent(ui);
        Icon::Shield
            .caption(
                ui,
                RichText::new("Ed25519 + ML-DSA-65   ·   Windows 11 24H2+   ·   x64"),
                mint,
            )
            .hint(l(
                "Instalátor ověřil oba podpisy vloženého balíčku.",
                "Setup verified both signatures of the bundled package.",
            ));
        if self.scan.as_ref().is_some_and(Result::is_ok) {
            ui.colored_label(
                mint,
                l(
                    "Dostatek místa a oprávnění k zápisu",
                    "Free space and write access checked",
                ),
            );
        }
        Icon::Chip
            .caption(
                ui,
                RichText::new(if report.model.is_empty() {
                    l("Neznámá grafická karta", "Unknown GPU")
                } else {
                    report.model.as_str()
                })
                .strong(),
                mint,
            )
            .hint(l(
                "Výchozí grafická karta, na které proběhla kontrola videa.",
                "Default graphics adapter used for the video checks.",
            ));
        if report.measured {
            egui::Grid::new("capabilities")
                .min_col_width(68.)
                .spacing(vec2(13., 6.))
                .show(ui, |ui| {
                    ui.weak("AV1");
                    ui.weak(l("Odesílání", "Send")).hint(l(
                        "Jaké video může tento počítač vysílat při sdílení obrazovky.",
                        "Which video modes this PC can send while sharing a screen.",
                    ));
                    ui.weak(l("Příjem", "Receive")).hint(l(
                        "Jaké video může tento počítač přehrát od ostatních.",
                        "Which video modes this PC can play from other members.",
                    ));
                    ui.end_row();
                    for (mode, [tx, rx]) in diagnostics::LABELS.into_iter().zip(report.rates) {
                        ui.label(mode);
                        ui.label(diagnostics::fps(tx));
                        ui.label(diagnostics::fps(rx));
                        ui.end_row();
                    }
                });
            ui.weak(l(
                "Maxima podle ovladače. Skutečné FPS závisí na zátěži.",
                "Driver capabilities. Actual FPS depends on load.",
            ));
        }
        for (i, name) in [
            "DirectX 12",
            l("AV1 vysílání", "AV1 encode"),
            l("AV1 příjem", "AV1 decode"),
            "4K60 AV1 10-bit",
            l("HDR na hlavním monitoru", "Primary HDR display"),
            "TPM 2.0",
            "Windows Hello",
        ]
        .iter()
        .enumerate()
        {
            let value = if !report.measured && (1..=4).contains(&i) {
                l("Neověřeno", "Unknown")
            } else if report.features[i] {
                "OK"
            } else if i == 4 {
                l("Neaktivní", "Off")
            } else {
                l("Nedostupné", "Unavailable")
            };
            ui.label(format!("{name}  ·  {value}"));
        }
        if report.measured && !report.features[4] {
            ui.weak(l(
                "HDR můžeš zapnout ve Windows v Nastavení → Systém → Obrazovka.",
                "Check HDR in Settings → System → Display.",
            ));
        }
        if !report.features[5] || !report.features[6] {
            ui.weak(l("Pro ochranu zařízení zkontroluj TPM 2.0 a přihlášení Windows Hello. Instalace může pokračovat.","For device protection, check TPM 2.0 and Windows Hello. You can continue setup."));
        }
    }
    fn details(&mut self, ui: &mut egui::Ui) {
        let en = self.en;
        let l = translate(en);
        if Icon::Back
            .button(ui, l("Zpět k instalaci", "Back to setup"), vec2(0., 32.))
            .hint(l(
                "Vrátí tě k volbám instalace. Dosavadní výběr zůstane zachovaný.",
                "Return to setup and keep the current selections.",
            ))
            .clicked()
        {
            self.info = false;
            return;
        }
        ui.heading(l("Kontrola instalace", "Installation checks"));
        let error = self
            .scan
            .as_ref()
            .and_then(|r| r.as_ref().err())
            .unwrap_or(&self.error);
        if !error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, localized_error(error, en));
        }
        let Some(report) = &self.report else { return };
        let mint = accent(ui);
        let mut recheck = false;
        let mut saved = None;
        for (ok, caption) in [
            (
                true,
                l(
                    "Instalační balíček je ověřený.",
                    "The installation package is verified.",
                ),
            ),
            (
                true,
                l(
                    "Počítač splňuje požadavky aplikace.",
                    "Your PC meets the app requirements.",
                ),
            ),
            (
                matches!(self.scan, Some(Ok(_))),
                l(
                    "Složka je připravená a má dost místa.",
                    "The folder is writable and has enough space.",
                ),
            ),
        ] {
            if ok {
                ui.horizontal(|ui| {
                    tick(ui, mint);
                    ui.label(caption);
                });
            }
        }
        if self.action() == Action::Repair {
            ui.weak(l(
                "Oprava doplní chybějící soubory a nahradí poškozené soubory původními.",
                "Repair restores missing files and replaces damaged ones.",
            ));
        }
        if let Some(Ok(scan)) = &self.scan
            && !scan.issues.is_empty()
        {
            ui.collapsing(l("Soubory k obnově", "Files to restore"), |ui| {
                for &(file, missing) in &scan.issues {
                    let name = if file == "launcher" {
                        l("Spouštěč", "Launcher")
                    } else {
                        file
                    };
                    ui.label(format!(
                        "{name}  ·  {}",
                        if missing {
                            l("chybí", "missing")
                        } else {
                            l("odlišný nebo nečitelný", "modified or unreadable")
                        }
                    ));
                }
            })
            .header_response
            .hint(l(
                "Zobrazí soubory, které oprava doplní nebo nahradí.",
                "See the files that repair will restore or replace.",
            ));
        }
        ui.separator();
        Icon::Info.caption(ui,RichText::new(l("Volitelné funkce","Optional features")).strong(),mint)
            .hint(l("Tyto funkce ovlivňují video nebo ochranu zařízení. Jejich nedostupnost neblokuje instalaci.","These video or device protection features are optional for installation."));
        ui.label(report.advice(en));
        ui.weak(l(
            "Dostupnost těchto funkcí nemá vliv na instalaci.",
            "These features do not affect installation.",
        ));
        ui.collapsing(l("Technické informace", "Technical information"), |ui| {
            self.device_table(ui, report);
            ui.weak(l(
                "Export neobsahuje jméno, cesty, model GPU ani údaje z profilu.",
                "No name, paths, GPU model or profile data in the report.",
            ));
            if Icon::Export
                .button(
                    ui,
                    l("Uložit anonymní protokol…", "Save anonymous report…"),
                    vec2(0., 32.),
                )
                .hint(l(
                    "Vyber složku pro místní soubor JSON. Nic se neodesílá.",
                    "Choose a folder for a local JSON file. Nothing is sent.",
                ))
                .clicked()
                && let Some(dir) = choose()
            {
                let name = format!("BitWave-{}-{:08x}.json", VERSION, rand::random::<u32>());
                saved = Some(
                    match report
                        .export(self.scan.as_ref().and_then(|s| s.as_ref().ok()))
                        .and_then(|data| write_new(&dir.join(&name), &data))
                    {
                        Ok(()) => format!("{}  ·  {name}", l("Uloženo", "Saved")),
                        Err(_) => l(
                            "Zápis selhal. Zkus jinou složku.",
                            "Save failed. Try another folder.",
                        )
                        .into(),
                    },
                );
            }
            recheck = Icon::Retry
                .button(
                    ui,
                    l("Zopakovat kontrolu zařízení", "Check device again"),
                    vec2(0., 32.),
                )
                .hint(l(
                    "Znovu ověří balíček a možnosti zařízení. Nespustí instalaci.",
                    "Recheck the package and device without starting setup.",
                ))
                .clicked();
        })
        .header_response
        .hint(l(
            "Zobrazí podrobnosti o grafice, videu a ochraně zařízení.",
            "View graphics, video and device protection details.",
        ));
        if let Some(message) = saved {
            self.notice = message;
        }
        if recheck {
            self.inspect();
        }
    }
    fn form(&mut self, ui: &mut egui::Ui) {
        let en = self.en;
        let l = translate(en);
        let mint = accent(ui);
        let action = self.action();
        ui.heading(action.text(en)[0]);
        ui.add_space(4.);
        let width = ui.available_width();
        let mut select = None;
        ui.horizontal_top(|ui| {
            let half = (width - ui.spacing().item_spacing.x) / 2.;
            for portable in [false, true] {
                let selected = self.portable == portable;
                let clicked = if width < 475. {
                    let label = if portable {
                        l("Přenosná kopie", "Portable copy")
                    } else {
                        l("Pro můj účet", "For my account")
                    };
                    let icon = if portable {
                        Icon::Folder
                    } else {
                        Icon::Desktop
                    };
                    icon.mode(ui, half, selected, label)
                        .mode_hint(en, portable)
                        .clicked()
                } else {
                    choice(ui, half, portable, selected, en)
                };
                if clicked {
                    select = Some(portable);
                }
            }
        });
        if let Some(mode) = select
            && mode != self.portable
        {
            self.portable = mode;
            self.invalidate();
        }
        ui.add_space(7.);
        ui.horizontal(|ui| {
            ui.strong(l("Cílová složka", "Destination folder")).hint(l(
                "Vyber prázdnou složku nebo složku stávající instalace BitWave.",
                "Choose an empty folder or an existing BitWave installation.",
            ));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mib = (self.report.as_ref().unwrap().space + (32 << 20)).div_ceil(1 << 20);
                let caption = format!("{mib} MiB  ·  {}", l("včetně rezervy", "incl. reserve"));
                let muted = ui.visuals().weak_text_color();
                Icon::Disk
                    .caption(ui, RichText::new(caption).color(muted), muted)
                    .hint(l(
                        "Potřebné místo pro soubory instalace a 32 MiB rezervy.",
                        "Space required for setup files, including a 32 MiB reserve.",
                    ));
            });
        });
        ui.horizontal(|ui| {
            let i = self.portable as usize;
            let response = ui.add_sized(
                [ui.available_width() - 116., 36.],
                egui::TextEdit::singleline(&mut self.paths[i])
                    .font(egui::FontId::proportional(13.))
                    .margin(egui::Margin::symmetric(10, 9))
                    .desired_width(0.),
            );
            if response.changed() {
                self.invalidate();
            }
            response.hint(self.path());
            if Icon::Folder
                .button(ui, l("Změnit…", "Change…"), vec2(106., 36.))
                .hint(l(
                    "Vyber složku. U existující kopie se režim nastaví automaticky.",
                    "Choose a folder. Setup detects the mode of an existing copy.",
                ))
                .clicked()
                && let Some(dir) = choose()
            {
                let detected = setup::detect_mode(&dir);
                let changed = detected.is_some_and(|mode| mode != self.portable);
                self.portable = detected.unwrap_or(self.portable);
                self.paths[self.portable as usize] = dir.to_string_lossy().into_owned();
                self.invalidate();
                if changed {
                    self.notice = l(
                        "Režim odpovídá nalezené instalaci.",
                        "Mode adjusted to the detected installation.",
                    )
                    .into();
                }
            }
        });
        match &self.scan {
            None | Some(Err(_)) => {}
            Some(Ok(scan)) => {
                if let Some(state) = &scan.state {
                    if action == Action::Repair {
                        ui.colored_label(
                            mint,
                            format!(
                                "BitWave {VERSION}  ·  {} {}  ·  {} {}",
                                l("Zkontrolováno", "Checked"),
                                scan.checked,
                                l("K obnově", "To restore"),
                                scan.issues.len()
                            ),
                        );
                    } else {
                        ui.colored_label(
                            mint,
                            format!(
                                "{}   →   {VERSION}   ·   {}",
                                state.current.version,
                                l("Při příštím spuštění", "On next launch")
                            ),
                        );
                        ui.collapsing(l("Co je nového","What's new"),|ui|{
                            ui.label(l("Instalátor teď umí odebrat BitWave a ponechat tvoji identitu, zprávy i nastavení.",
                               "Setup can now uninstall BitWave and keep your identity, messages and settings."));
                        }).header_response.hint(l("Zobrazí hlavní změny v tomto vydání.","See the highlights of this release."));
                    }
                }
            }
        }
        ui.add_space(5.);
        if self.portable {
            ui.label(l("Přenášejí se jen soubory aplikace. Identita a historie zůstávají pod tvým účtem Windows na tomto počítači.","Only application files are portable. Identity and history stay with your Windows account on this PC."));
        } else {
            let mut options = |ui: &mut egui::Ui| {
                if self.state().is_some() {
                    ui.weak(l(
                        "Nevybrané možnosti zůstanou beze změny.",
                        "Unchecked options keep their existing settings.",
                    ));
                }
                ui.checkbox(
                    &mut self.desktop,
                    l("Vytvořit zástupce na ploše", "Create desktop shortcut"),
                )
                .hint(l(
                    "Přidá ikonu BitWave na plochu tohoto účtu Windows.",
                    "Add a BitWave shortcut to this Windows account’s desktop.",
                ));
                ui.checkbox(
                    &mut self.startup,
                    l(
                        "Po přihlášení spouštět v oznamovací oblasti",
                        "Start in the notification area at sign-in",
                    ),
                )
                .hint(l(
                    "Po přihlášení poběží BitWave na pozadí. Otevřeš ho přes ikonu u hodin.",
                    "BitWave starts in the background. Open it from the icon near the clock.",
                ));
            };
            if width < 475. || matches!(action, Action::Update | Action::Repair) {
                ui.collapsing(
                    l("Zástupce a spuštění po přihlášení", "Shortcut and startup"),
                    options,
                )
                .header_response
                .hint(l(
                    "Nastav zástupce na ploše a spouštění na pozadí.",
                    "Choose desktop shortcut and background startup options.",
                ));
            } else {
                options(ui);
            }
        }
        if !self.notice.is_empty() {
            ui.label(&self.notice);
        }
    }

    fn body(&mut self, ui: &mut egui::Ui) {
        let en = self.en;
        let l = translate(en);
        let mint = accent(ui);
        if self.info {
            self.details(ui);
            if !self.notice.is_empty() {
                ui.label(&self.notice);
            }
            return;
        }
        if self.report.is_none() && !self.error.is_empty() {
            ui.heading(l("Instalace BitWave", "Install BitWave"));
            ui.label(l(
                "Kontrola před instalací se nezdařila. Žádné soubory aplikace se nezměnily.",
                "Pre-installation check failed. No application files were changed.",
            ));
        }
        if self.step > 0 {
            let steps = if en {
                [
                    "Verifying signatures",
                    "Checking destination",
                    "Preparing files",
                    "Finishing setup",
                ]
            } else {
                [
                    "Ověřuji podpisy",
                    "Kontroluji cílovou složku",
                    "Připravuji soubory",
                    "Dokončuji instalaci",
                ]
            };
            ui.heading(self.action().text(en)[0]);
            ui.add_space(12.);
            ui.add(
                egui::ProgressBar::new((self.step - 1) as f32 / 4.)
                    .fill(mint)
                    .animate(self.motion),
            );
            for (i, title) in steps.iter().enumerate() {
                let n = i as u8 + 1;
                ui.horizontal(|ui| {
                    if self.step > n {
                        tick(ui, mint);
                        ui.label(*title);
                    } else if self.step == n {
                        if self.motion {
                            ui.spinner();
                        } else {
                            ui.strong("›");
                        }
                        ui.strong(*title);
                    } else {
                        ui.weak(format!("{n}   {title}"));
                    }
                });
            }
        } else if self.report.is_some() {
            self.form(ui);
        } else if self.error.is_empty() {
            ui.horizontal(|ui| {
                if self.motion {
                    ui.spinner();
                }
                ui.label(l(
                    "Ověřuji balíček a počítač…",
                    "Checking package and device…",
                ));
            });
        }
    }
    fn page(&mut self, ui: &mut egui::Ui) -> Option<egui::Response> {
        setup_icons::track_input(ui.ctx());
        if let Some(start) = self.completed_at {
            self.welcome(ui, start.elapsed());
            return None;
        }
        ui.painter()
            .rect_filled(ui.max_rect(), 0, ui.visuals().panel_fill);
        let phase = glow_phase(ui, self.started.elapsed(), Duration::ZERO, self.motion);
        if let Some(removal) = self.removal.as_mut().filter(|r| r.open()) {
            draw_header(ui, &mut self.en, None, phase);
            if removal.show(ui, self.en, Some(&self.bundle)) {
                self.removal = Removal::detect();
                self.invalidate();
            }
            return None;
        }
        header(ui, &mut self.en, &mut self.welcome_sound, phase);
        let en = self.en;
        let l = translate(en);
        let footer = (self.report.is_some() || !self.error.is_empty()) && self.step == 0;
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(24, 14))
            .show(ui, |ui| {
                let narrow = ui.available_width() < 500.;
                let reserved = if footer {
                    if narrow && self.offer_removal() {
                        200.
                    } else if narrow {
                        184.
                    } else {
                        153.
                    }
                } else {
                    0.
                };
                egui::ScrollArea::vertical()
                    .id_salt((
                        "setup-body",
                        self.info,
                        self.step > 0,
                        !self.error.is_empty(),
                    ))
                    .max_height((ui.available_height() - reserved).max(1.))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.body(ui);
                    });
                if !footer || (self.report.is_none() && self.error.is_empty()) {
                    return None;
                }
                self.banner(ui);
                ui.add_space(6.);
                let caption = l(
                    "Profil a historie zůstanou zachovány.",
                    "Profile and history are preserved.",
                );
                let label = match self.decision() {
                    Decision::Busy => l("Požádat o ukončení", "Request exit"),
                    Decision::Blocked => l("Zopakovat kontrolu", "Check again"),
                    _ => self.action().text(en)[1],
                };
                let enabled = self.decision() != Decision::Checking;
                let (glyph, tip) = self.action_hint();
                let mut secondary = |ui: &mut egui::Ui| {
                    if self.offer_removal() {
                        if Icon::Remove
                            .button(ui, l("Odinstalovat…", "Uninstall…"), vec2(0., 32.))
                            .hint(l(
                                "Zkontroluj instalaci a zvol, zda ponechat osobní data.",
                                "Review the installation and choose whether to keep your data.",
                            ))
                            .clicked()
                            && let Some(removal) = &mut self.removal
                        {
                            removal.review();
                            ui.ctx().request_repaint();
                        }
                        return;
                    }
                    let muted = ui.visuals().weak_text_color();
                    Icon::Shield
                        .caption(ui, RichText::new(caption).color(muted), muted)
                        .hint(l(
                            "Instalátor nemění tvoji identitu, uložené místnosti ani zprávy.",
                            "Setup leaves your identity, saved rooms and messages unchanged.",
                        ));
                };
                if narrow {
                    secondary(ui);
                    Some(glyph.primary(ui, label, enabled).hint(tip))
                } else {
                    Some(
                        ui.horizontal(|ui| {
                            let label_width = ui.available_width() - 232.;
                            ui.allocate_ui_with_layout(
                                vec2(label_width, ACTION_HEIGHT),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_width(label_width);
                                    secondary(ui);
                                },
                            );
                            glyph.primary(ui, label, enabled).hint(tip)
                        })
                        .inner,
                    )
                }
            })
            .inner
    }
}
impl eframe::App for Wizard {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.update_checks(setup_welcome::play);
        if (self.step > 0 || self.removal.as_ref().is_some_and(Removal::running))
            && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                if self.page(ui).is_some_and(|r| r.clicked()) {
                    self.activate();
                }
            });
        if self.removing() {
            return;
        }
        if self.step > 0
            || (self.scan.is_none() && (self.report.is_some() || self.error.is_empty()))
        {
            ctx.request_repaint_after(Duration::from_millis(60));
        } else if self.state().is_some() && self.completed_at.is_none() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
}

#[test]
fn fluent_setup_header_and_actions_fit_the_minimum_width_in_both_languages() {
    let ctx = egui::Context::default();
    configure(&ctx);
    for (theme, english) in [
        (egui::ThemePreference::Dark, false),
        (egui::ThemePreference::Light, true),
    ] {
        ctx.set_theme(theme);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(445., 530.));
        let mut wizard = Wizard::new(
            setup::Bundle {
                image: Vec::new(),
                split: 0,
            },
            "BitWave".into(),
            "Portable".into(),
        );
        wizard.report = Some(Report {
            space: 72 << 20,
            ..Default::default()
        });
        wizard.scan = Some(Ok(Scan::default()));
        wizard.error = "test".repeat(240);
        wizard.en = english;
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    let button = wizard.page(ui).expect("install action");
                    assert_eq!(ui.visuals().dark_mode, theme == egui::ThemePreference::Dark);
                    if ui.visuals().dark_mode {
                        assert_eq!((ui.visuals().panel_fill, accent(ui)), (BG, ACCENT));
                    }
                    assert!(ui.min_rect().width() <= screen.width());
                    assert!(button.rect.height() >= ACTION_HEIGHT - 1.);
                    assert!(button.rect.bottom() <= screen.bottom() - 12.);
                    assert!(button.rect.top() >= 68. && screen.contains_rect(button.rect));
                });
        });
    }
}

#[test]
fn readiness_only_depends_on_mandatory_checks_and_target() {
    let mut wizard = Wizard::new(
        setup::Bundle {
            image: vec![],
            split: 0,
        },
        "C:/account".into(),
        "D:/portable".into(),
    );
    assert_eq!(wizard.decision(), Decision::Checking);
    wizard.report = Some(Report::default());
    wizard.scan = Some(Ok(Scan::default()));
    assert_eq!(wizard.decision(), Decision::Ready);
    wizard.busy = true;
    assert_eq!(wizard.decision(), Decision::Busy);
    wizard.busy = false;
    wizard.scan = Some(Err("Folder not writable".into()));
    assert_eq!(wizard.decision(), Decision::Blocked);
    assert!(!wizard.ready());
    wizard.scan = Some(Ok(Scan::default()));
    wizard.error = "Package invalid".into();
    assert_eq!(wizard.decision(), Decision::Blocked);
}
