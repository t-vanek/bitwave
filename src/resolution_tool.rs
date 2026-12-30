#![windows_subsystem = "windows"]
#![cfg(not(test))]
#![allow(dead_code, unused_imports)]
// Standalone entry point. Share the actual client implementation of the source
// picker, display survey, slider and AV1 negotiation. Never start the desktop,
// claim its mutex, initialize the account, capture pixels or open a room.
mod app;
mod app_sound;
mod audio;
mod av1;
mod bue_package;
mod design;
mod display;
mod emoji;
mod event_log;
mod files;
use bitwave::journal;
mod metrics;
mod net;
mod picture;
mod preview;
mod room;
mod screen;
mod store;
mod updates;
mod vault;
mod video;

// The client callbacks have no desktop or network loop in this process.
fn first_frame() {}
fn wake_background() {}

use app::{
    display_survey::{Profile, Source},
    resolution,
};
use design::{FluentButtons, controls, swatch};
use eframe::egui;
use screen::Target;
use std::{fmt::Write as _, sync::mpsc, time::Instant};
use video::{Color, Quality, RATES, negotiation::Offer};
use windows_capture::settings::GraphicsCaptureItemType as Item;

fn saved_quality() -> Option<Quality> {
    #[derive(serde::Deserialize)]
    struct VideoOnly {
        quality: Quality,
    }
    let path = vault::root().ok()?.join("media.json");
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > 4 * 1024 * 1024 {
        return None;
    }
    let q = serde_json::from_reader::<_, VideoOnly>(std::io::BufReader::new(file))
        .ok()?
        .quality;
    q.validate().ok()?;
    Some(q)
}

fn pixels((w, h): (u32, u32)) -> String {
    format!("{w} × {h}")
}
fn actual(o: Offer) -> String {
    format!(
        "{} · {} FPS · {} · {}",
        pixels(o.dimensions()),
        o.fps,
        o.codec.label(),
        o.color.label()
    )
}
fn rates(mask: u8) -> String {
    RATES
        .iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .map(|(_, r)| r.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn source_size(target: Target) -> Result<(u32, u32), &'static str> {
    if !target.valid() {
        return Err("Zdroj už není dostupný. Obnov seznam.");
    }
    if target.minimized() {
        return Err("Obnov minimalizované okno a zopakuj měření.");
    }
    // Query only the capture item's dimensions. Never create a frame pool or session.
    let item: Item = match target {
        Target::Window(window, _) => window.try_into().ok(),
        Target::Display(monitor) => monitor.try_into().ok(),
        Target::Unavailable => None,
    }
    .ok_or("Windows neposkytl informace o zdroji.")?;
    let size = match item {
        Item::Monitor((item, _)) | Item::Window((item, _)) => item.Size().ok(),
        _ => None,
    }
    .filter(|s| s.Width > 0 && s.Height > 0)
    .ok_or("Windows nevrátil platný rozměr zdroje.")?;
    Ok((size.Width as u32, size.Height as u32))
}

struct Reading {
    profile: Profile,
    size: (u32, u32),
    fallback: bool,
}
impl Reading {
    fn measure(target: Target, q: Quality) -> Result<Self, &'static str> {
        let captured = if target == Target::Unavailable {
            None
        } else {
            Some(source_size(target)?)
        };
        let profile = Profile::read(Source { target, captured }, q, Profile::default());
        let size = profile
            .native
            .ok_or("Nepodařilo se zjistit velikost plochy.")?;
        if let Some(before) = captured
            && source_size(target)? != before
        {
            return Err("Rozměry se během měření změnily. Zopakuj měření.");
        }
        Ok(Self {
            profile,
            size,
            fallback: target == Target::Unavailable,
        })
    }
    fn kind(&self) -> &'static str {
        if self.fallback {
            "Bez výběru · nejvyšší monitor"
        } else if self.profile.window {
            "Okno · velikost Windows Graphics Capture"
        } else {
            "Monitor · velikost Windows Graphics Capture"
        }
    }
    fn steps(&self) -> Vec<u32> {
        let p = &self.profile;
        if !p.window
            && let Some(m) = &p.monitor
            && m.current.size() == self.size
        {
            return resolution::monitor_steps(m);
        }
        if p.window && self.size.1 < video::MIN_HEIGHT {
            return vec![self.size.1 & !1];
        }
        resolution::presets(self.size)
    }
    fn mode_reason(&self, m: &display::Mode) -> String {
        if self.profile.window {
            return "Okno má vlastní velikost".into();
        }
        if !self
            .profile
            .monitor
            .as_ref()
            .is_some_and(|x| x.current.size() == self.size)
        {
            return "Rozměr zdroje a plochy se liší".into();
        }
        match resolution::mode_height(self.size, m) {
            Err(why) => why.into(),
            Ok(h) if !self.profile.heights.contains(&h) => {
                "Bez společného režimu monitoru a GPU".into()
            }
            Ok(h) => format!(
                "Krok {h}p · {}",
                pixels(video::fit(self.size.0, self.size.1, h))
            ),
        }
    }
    fn summary(&self, q: Quality) -> Vec<String> {
        let p = &self.profile;
        let mut lines = Vec::new();
        if self.fallback {
            lines.push("Bez vybraného zdroje rozhoduje výška plochy, při shodě šířka.".into());
        }
        if p.window && self.size.1 < video::MIN_HEIGHT {
            lines.push("Okno pod 1080p se sdílí bez zvětšení. Posuvník je automatický.".into());
        } else if q.height > self.size.1 {
            lines.push("Zdroj je menší než zvolený limit. BitWave obraz nezvětšuje.".into());
        } else if q.height < self.size.1 {
            lines.push("Limit určuje výšku. Šířka se dopočítá podle poměru stran.".into());
        }
        if !self.size.0.is_multiple_of(2) || !self.size.1.is_multiple_of(2) {
            lines.push("Rozměry výstupu musí být sudé.".into());
        }
        if p.limits().apply(q) != q {
            lines.push("Obnovovací frekvence nebo stav HDR omezují výběr.".into());
        }
        let Ok(request) = Offer::for_source(self.size, p.limits().apply(q), p.window) else {
            return lines;
        };
        if !p.heights.is_empty() && !p.heights.contains(&request.height) {
            lines.push(
                "Limit neleží na kroku posuvníku. Do ruční změny zůstává původní hodnota.".into(),
            );
        }
        if request.choices().any(|(_, v)| p.masks(v.height).is_none()) {
            lines.push("Podpora kodeku není plně ověřena. Výstup je pouze výpočet.".into());
        } else if p
            .output(q)
            .is_ok_and(|o| o.codec == video::VideoCodec::Av1 && p.uses_cpu(o.height, o.color))
        {
            lines.push("AV1 na CPU · záložní režim do 1080p, SDR 8 bitů a 30 FPS.".into());
        } else if p.output(q).is_ok_and(|o| o != request) {
            lines.push("Enkodér zvolil náhradní režim.".into());
        }
        lines
    }
    fn report(&self, q: Quality) -> String {
        let p = &self.profile;
        let mut out = format!(
            "BitWave {} · Diagnostika rozlišení\n{}\nZdroj: {} px\nMonitor: {}\nLimit: {}p · {} FPS · {}\n",
            env!("CARGO_PKG_VERSION"),
            self.kind(),
            pixels(self.size),
            p.monitor_line(),
            q.height,
            q.fps,
            q.color.label()
        );
        let output = p.output(q).map(actual).unwrap_or_else(String::from);
        let _ = writeln!(out, "Místní výstup: {output}");
        if let Ok(o) = p.output(q) {
            let (w, h) = o.dimensions();
            let _ = writeln!(
                out,
                "Zarovnání enkodéru (64 × 16): {} px · viditelný obraz zůstává {} px",
                pixels((w.next_multiple_of(64), h.next_multiple_of(16))),
                pixels((w, h))
            );
        }
        for line in self.summary(q) {
            let _ = writeln!(out, "{line}");
        }
        let steps = if p.window && self.size.1 < video::MIN_HEIGHT {
            "automaticky podle okna".into()
        } else if p.heights.is_empty() {
            "žádný dostupný krok".into()
        } else {
            p.heights
                .iter()
                .map(|h| format!("{h}p"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let _ = writeln!(
            out,
            "Kroky posuvníku: {steps}\nPreferovaný kodek {} · FPS před omezením monitoru",
            q.codec.label()
        );
        for h in self.steps() {
            let size = pixels(video::fit(self.size.0, self.size.1, h));
            let info = match p.masks(h) {
                None => "neověřeno".into(),
                Some(m) => [Color::Sdr8, Color::Sdr10, Color::Hdr10]
                    .map(|c| {
                        let r = rates(m[c as usize]);
                        format!("{}: {}", c.label(), if r.is_empty() { "—" } else { &r })
                    })
                    .join(" | "),
            };
            let codec = p.mask_codec(h).map_or("—", |c| c.label());
            let _ = writeln!(out, "{size} · {codec} · {info}");
        }
        if let Some(monitor) = &p.monitor
            && !p.window
        {
            let _ = writeln!(out, "Režimy Windows (maximum Hz pro dané rozlišení)");
            for mode in &monitor.modes {
                let _ = writeln!(
                    out,
                    "{} · {} Hz · {}",
                    pixels(mode.size()),
                    mode.hz,
                    self.mode_reason(mode)
                );
            }
        }
        out.push_str("Místní odhad. Příjemci, zatížení a síť mohou výsledný přenos změnit.\n");
        out
    }
}

// A broken hardware driver must not take down the inspector or block the
// next adapter. Drain stdout concurrently so a long report can't fill the pipe.
fn probe_child(index: u32) -> std::io::Result<Option<(String, bool)>> {
    use std::{
        io::Read,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        thread,
    };
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--gpu-child", &index.to_string()])
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .spawn()?;
    let pipe = child.stdout.take().unwrap();
    let output = thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.take(65536).read_to_end(&mut bytes)?;
        Ok::<_, std::io::Error>(String::from_utf8_lossy(&bytes).into_owned())
    });
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            let mut s = output
                .join()
                .map_err(|_| std::io::Error::other("Čtení reportu selhalo"))??;
            if status.code() == Some(2) {
                return Ok(None);
            }
            if !status.success() && status.code() != Some(1) {
                s.push_str(&format!("GPU {index} · proces skončil chybou {status}\n"));
            }
            return Ok(Some((s, status.success())));
        }
        if started.elapsed() > Duration::from_secs(60) {
            child.kill()?;
            child.wait()?;
            return Ok(Some((format!("GPU {index} · časový limit 60 s\n"), false)));
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn gpu_report() -> (String, bool) {
    let mut success = true;
    let mut text = format!(
        "BitWave {} · DirectX 12 · AV1 Main, H.264, H.265, VP8, VP9\nenc = spuštění enkodéru, dec = podpora dekodéru\nMaska FPS v hex · bity 0–4 = 15, 24, 30, 45, 60\nObrazové testy používají umělé snímky. FPS je cíl, ne měřená rychlost.\n",
        env!("CARGO_PKG_VERSION")
    );
    for index in 0..32 {
        match probe_child(index) {
            Ok(Some((s, ok))) => {
                success &= ok;
                text.push('\n');
                text.push_str(&s);
            }
            Ok(None) => {
                success &= index > 0;
                break;
            }
            Err(e) => {
                success = false;
                let _ = writeln!(text, "Test GPU se nepodařilo spustit · {e}");
                break;
            }
        }
    }
    if !success {
        text.push_str("\nDiagnostika není úplná. Zkontroluj chyby výše.\n");
    }
    (text, success)
}

fn main() -> eframe::Result<()> {
    let mut args = std::env::args_os().skip(1);
    if let Some(command) = args.next() {
        if command == "--gpu-child" {
            let Some(index) = args.next().and_then(|v| v.to_str()?.parse::<u32>().ok()) else {
                std::process::exit(2)
            };
            let code = match av1::probe::adapter(index) {
                Ok(false) => 2,
                Ok(true) => 0,
                Err(e) => {
                    println!("GPU {index} · {e:#}");
                    1
                }
            };
            std::process::exit(code);
        }
        if command == "--gpu-report" {
            let (report, success) = gpu_report();
            println!("{report}");
            if !success {
                let _ = std::io::Write::flush(&mut std::io::stdout());
                std::process::exit(1);
            }
            return Ok(());
        }
    }
    let saved = saved_quality();
    if std::env::args_os().nth(1).is_some_and(|v| v == "--report") {
        let q = saved.unwrap_or_default();
        let mut ok = true;
        println!(
            "{}\n",
            if saved.is_some() {
                "Použito globální nastavení BitWave pro počítač."
            } else {
                "Použity výchozí hodnoty. Uložené nastavení není dostupné."
            }
        );
        for (index, target) in std::iter::once(Target::Unavailable)
            .chain(screen::monitors().into_iter().map(|s| s.target))
            .enumerate()
        {
            if index != 0 {
                println!("Monitor {index}");
            }
            match Reading::measure(target, q) {
                Ok(data) => println!("{}", data.report(q)),
                Err(msg) => {
                    eprintln!("{msg}");
                    ok = false;
                }
            }
        }
        std::process::exit(i32::from(!ok));
    }
    launch(saved)
}
use egui::{Align, Frame, Layout, RichText, Ui, vec2};
use std::time::Duration;

struct Inspector {
    saved: Option<Quality>,
    q: Quality,
    list: Vec<screen::Source>,
    index: usize,
    pending: Option<mpsc::Receiver<Result<Reading, &'static str>>>,
    data: Option<Reading>,
    error: Option<&'static str>,
    modes: bool,
    copied: Option<Instant>,
    gpu: String,
    gpu_pending: Option<mpsc::Receiver<String>>,
    gpu_text: Option<String>,
    show_gpus: bool,
}

fn sources(windows: bool) -> Vec<screen::Source> {
    let mut list = vec![screen::Source {
        title: "Automaticky · bez vybraného zdroje".into(),
        target: Target::Unavailable,
    }];
    if windows {
        list.extend(screen::sources());
    } else {
        list.extend(screen::monitors());
    }
    list
}

fn card(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(swatch().panel)
        .corner_radius(8)
        .inner_margin(14)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
}

fn stat(ui: &mut Ui, label: &str, value: &str, hint: &str, bright: bool) {
    let c = swatch();
    ui.label(RichText::new(label).size(13.).color(c.sub));
    ui.label(
        RichText::new(value)
            .size(21.)
            .strong()
            .color(if bright { c.accent } else { c.text }),
    );
    ui.label(RichText::new(hint).size(13.).color(c.sub));
}

fn indicator(ui: &mut Ui, mask: Option<u8>) {
    match mask {
        None => {
            ui.weak("Neověřeno");
        }
        Some(0) => {
            ui.colored_label(design::ROSE, "Bez podpory");
        }
        Some(v) => {
            let top = RATES
                .iter()
                .enumerate()
                .rev()
                .find(|(i, _)| v & (1 << i) != 0);
            let text = top.map_or("—".into(), |(_, r)| format!("až {r} FPS"));
            ui.colored_label(swatch().accent, text)
                .on_hover_text(rates(v));
        }
    }
}

impl Inspector {
    fn measure(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() {
            return;
        }
        self.error = None;
        self.data = None;
        self.copied = None;
        let target = self.list[self.index].target;
        if target.is_window() {
            self.modes = false;
        }
        let q = self.q;
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        let result = std::thread::Builder::new()
            .name("resolution-survey".into())
            .spawn(move || {
                let _ = tx.send(Reading::measure(target, q));
                wake.request_repaint();
            });
        if result.is_ok() {
            self.pending = Some(rx);
        } else {
            self.error = Some("Měření se nepodařilo spustit.");
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(Ok(data)) => self.data = Some(data),
                Ok(Err(err)) => self.error = Some(err),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("Kontrola byla přerušena.")
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(150));
                    return;
                }
            }
            self.pending = None;
        }
    }

    fn picker(&mut self, ui: &mut Ui) {
        let before = self.index;
        let mut refresh = None;
        let windows = self.list.iter().filter(|s| s.target.is_window()).count();
        ui.add_enabled_ui(self.pending.is_none(), |ui| {
            ui.horizontal(|ui| {
                controls::combo("source")
                    .width((ui.available_width() - 278.).max(156.))
                    .selected_text(&self.list[self.index].title)
                    .show_ui(ui, |ui| {
                        for (i, s) in self.list.iter().enumerate() {
                            ui.selectable_value(&mut self.index, i, &s.title);
                        }
                    });
                if ui
                    .action_button(if windows == 0 {
                        "Načíst okna".into()
                    } else {
                        format!("Okna v seznamu · {windows}")
                    })
                    .on_hover_text(
                        "Zobrazí seznam oken jen v tomto nástroji. Vyber okno v seznamu vlevo.",
                    )
                    .clicked()
                {
                    refresh = Some(true);
                }
                if ui
                    .action_button("Změřit znovu")
                    .on_hover_text("Aktualizuje rozměry, režimy monitoru a možnosti kodeků.")
                    .clicked()
                {
                    refresh = Some(windows > 0);
                }
            });
        });
        if let Some(include_windows) = refresh {
            let old = self.list[self.index].target;
            self.list = sources(include_windows);
            let Some(index) = self.list.iter().position(|v| v.target == old) else {
                self.index = 0;
                self.data = None;
                self.error =
                    Some("Původní zdroj už není dostupný. Vyber jiný nebo zopakuj měření.");
                return;
            };
            self.index = index;
        }
        if refresh.is_some() || before != self.index {
            self.measure(ui.ctx());
        }
    }

    fn panel(&mut self, ui: &mut Ui) {
        let Some(data) = &self.data else {
            if let Some(error) = self.error {
                ui.colored_label(design::ROSE, error);
            } else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Zjišťuji rozměry a podporu kodeku…");
                });
            }
            return;
        };
        let p = &data.profile;
        let c = swatch();
        let before = self.q;
        ui.colored_label(c.sub, format!("{}  ·  {}", p.monitor_line(), self.gpu));
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Zkušební nastavení").strong().size(16.));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.action_button("Obnovit hodnoty").clicked() {
                        self.q = self.saved.unwrap_or_default();
                    }
                    let original = self.saved.unwrap_or_default();
                    let origin = if self.saved.is_some() {
                        "Uloženo"
                    } else {
                        "Výchozí"
                    };
                    ui.weak(format!(
                        "{origin} · {}p · {} FPS · {}",
                        original.height,
                        original.fps,
                        original.color.label()
                    ));
                });
            });
            ui.horizontal(|ui| {
                ui.label("Kodek");
                for kind in video::VideoCodec::ALL {
                    controls::choose(ui, &mut self.q.codec, kind, kind.label());
                }
            });
            ui.horizontal(|ui| {
                ui.label("Výška");
                ui.spacing_mut().slider_width = (ui.available_width() - 130.).max(120.);
                resolution::slider(ui, &mut self.q.height, p);
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("FPS");
                for fps in RATES {
                    controls::choose(ui, &mut self.q.fps, fps, fps.to_string());
                }
                ui.add_space(10.);
                for color in [Color::Sdr8, Color::Sdr10, Color::Hdr10] {
                    controls::choose(ui, &mut self.q.color, color, color.label());
                }
            });
        });
        if before != self.q {
            self.copied = None;
        }
        if before.codec != self.q.codec {
            self.measure(ui.ctx());
            return;
        }
        let q = self.q;
        let result = p.output(q);
        card(ui, |ui| {
            ui.columns(3, |cols| {
                stat(
                    &mut cols[0],
                    "Zdroj ve Windows",
                    &pixels(data.size),
                    if p.window {
                        "Vybrané okno"
                    } else if data.fallback {
                        "Nejvyšší monitor"
                    } else {
                        "Vybraný monitor"
                    },
                    false,
                );
                match result {
                    Ok(o) => {
                        let (w, h) = o.dimensions();
                        stat(
                            &mut cols[1],
                            "Viditelný výstup",
                            &pixels((w, h)),
                            &format!("{} FPS · {}", o.fps, o.color.label()),
                            true,
                        );
                        stat(
                            &mut cols[2],
                            "Paměť enkodéru AV1",
                            &pixels((w.next_multiple_of(64), h.next_multiple_of(16))),
                            "Zarovnání na 64 × 16 px",
                            false,
                        );
                    }
                    Err(reason) => {
                        cols[1].colored_label(design::ROSE, reason);
                    }
                }
            });
            for line in data.summary(q) {
                ui.colored_label(c.sub, line);
            }
        });
        ui.horizontal(|ui| {
            controls::choose(ui, &mut self.modes, false, "Kroky a podpora kodeků");
            if !p.window {
                controls::choose(ui, &mut self.modes, true, "Režimy Windows");
            }
        });
        if self.modes && !p.window {
            ui.weak("Hz je maximum hlášené ovladačem. BitWave nemění režim plochy.");
            if let Some(m) = &p.monitor {
                egui::Grid::new("driver")
                    .num_columns(3)
                    .striped(true)
                    .spacing([26., 7.])
                    .show(ui, |ui| {
                        for label in ["Rozlišení", "Maximum", "Využití v BitWave"] {
                            ui.strong(label);
                        }
                        ui.end_row();
                        for mode in m.modes.iter().rev() {
                            ui.label(pixels(mode.size()));
                            ui.label(if mode.hz > 1 {
                                format!("{} Hz", mode.hz)
                            } else {
                                "—".into()
                            });
                            let why = data.mode_reason(mode);
                            ui.colored_label(
                                if why.starts_with("Krok") {
                                    c.accent
                                } else {
                                    c.sub
                                },
                                why,
                            );
                            ui.end_row();
                        }
                    });
            } else {
                ui.label("Windows nevrátil režimy monitoru.");
            }
        } else {
            ui.weak(
                "Možnosti enkodéru před omezením monitorem. Přejeď přes FPS pro seznam frekvencí.",
            );
            egui::Grid::new("av1")
                .num_columns(5)
                .striped(true)
                .spacing([22., 8.])
                .show(ui, |ui| {
                    for label in ["Výška", "Obraz", "SDR 8 bitů", "SDR 10 bitů", "HDR 10 bitů"]
                    {
                        ui.strong(label);
                    }
                    ui.end_row();
                    for h in data.steps() {
                        let size = video::fit(data.size.0, data.size.1, h);
                        let active = result.is_ok_and(|o| o.height == h);
                        let color = if active { c.accent } else { c.text };
                        let text = if p.window && h < video::MIN_HEIGHT {
                            "Auto".into()
                        } else if !p.heights.contains(&h) {
                            format!("{h}p · mimo nabídku")
                        } else {
                            format!("{h}p")
                        };
                        ui.colored_label(color, text);
                        let codec = p.mask_codec(h).map_or("—", |c| c.label());
                        ui.colored_label(color, format!("{} · {codec}", pixels(size)));
                        for i in 0..3 {
                            if i == 0 && p.uses_cpu(h, Color::Sdr8) {
                                ui.label("CPU · až 30 FPS");
                            } else {
                                indicator(ui, p.masks(h).map(|v| v[i]));
                            }
                        }
                        ui.end_row();
                    }
                });
        }
    }
}

impl eframe::App for Inspector {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll(ctx);
        if let Some(rx) = &self.gpu_pending {
            match rx.try_recv() {
                Ok(text) => {
                    self.gpu_text = Some(text);
                    self.gpu_pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.gpu_text = Some("Měření bylo přerušeno.".into());
                    self.gpu_pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(300))
                }
            }
        }
        design::apply_heading(ctx);
        let c = swatch();
        egui::TopBottomPanel::bottom("footer")
            .frame(Frame::new().inner_margin(14).fill(c.panel))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let copied = self
                        .copied
                        .is_some_and(|t| t.elapsed() < Duration::from_secs(2));
                    if ui
                        .add_enabled(
                            if self.show_gpus {
                                self.gpu_text.is_some()
                            } else {
                                self.data.is_some()
                            },
                            controls::primary(if copied {
                                "Zkopírováno"
                            } else {
                                "Kopírovat report"
                            }),
                        )
                        .clicked()
                    {
                        if self.show_gpus {
                            if let Some(t) = &self.gpu_text {
                                ctx.copy_text(t.clone());
                            }
                        } else if let Some(data) = &self.data {
                            ctx.copy_text(data.report(self.q));
                        }
                        self.copied = Some(Instant::now());
                        ctx.request_repaint_after(Duration::from_secs(2));
                    }
                    ui.colored_label(
                        c.sub,
                        if self.show_gpus {
                            "Bez snímání plochy a bez přenosu po síti."
                        } else {
                            "Místní odhad bez přenosu. Příjemci a síť mohou výsledek změnit."
                        },
                    );
                });
            });
        egui::CentralPanel::default()
            .frame(Frame::new().fill(c.bg).inner_margin(20))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 10.;
                ui.horizontal(|ui| {
                    ui.colored_label(c.accent, RichText::new("BitWave").size(21.).strong());
                    ui.heading("Diagnostika rozlišení");
                    ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                        if ui.action_button(if self.show_gpus {"Zpět k rozlišení"} else {"Test GPU"}).clicked(){
                            self.show_gpus = !self.show_gpus;
                            self.copied=None;
                        }
                    });
                });
                if self.show_gpus {
                    ui.label("Test všech adaptérů · NVIDIA, AMD a Intel");
                    ui.weak("Ověří AV1, H.264, H.265, VP8 a VP9 při 15, 24, 30, 45 a 60 FPS. Krátce zatíží grafiku.");
                    if self.gpu_pending.is_some(){
                        ui.horizontal(|ui|{ui.spinner(); ui.label("Ověřuji kódování i dekódování…");});
                    } else if ui.action_button("Spustit test GPU").clicked() {
                        self.gpu_text=None;
                        self.copied=None;
                        let (tx,rx)=mpsc::channel();
                        let wake=ctx.clone();
                        self.gpu_pending=Some(rx);
                        std::thread::spawn(move || {let _=tx.send(gpu_report().0);wake.request_repaint();});
                    }
                    if let Some(text)=&self.gpu_text {
                        egui::ScrollArea::vertical().id_salt("gpu-report").show(ui,|ui|{
                            ui.add(egui::Label::new(egui::RichText::new(text).monospace()).wrap().selectable(true));
                        });
                    }
                    return;
                }
                self.picker(ui);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .show(ui, |ui| self.panel(ui));
            });
    }
}
fn launch(saved: Option<Quality>) -> eframe::Result<()> {
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(design::app_icon())
            .with_inner_size([798., 670.])
            .with_min_inner_size([674., 480.]),
        centered: true,
        ..Default::default()
    };
    // Match the desktop's adapter selection before attaching the media bridge.
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::default();
    setup.instance_descriptor.backends = wgpu::Backends::DX12;
    options.wgpu_options.wgpu_setup = eframe::egui_wgpu::WgpuSetup::CreateNew(setup);
    eframe::run_native(
        "BitWave · Diagnostika rozlišení",
        options,
        Box::new(move |cc| {
            let ctx = &cc.egui_ctx;
            design::activate(Default::default());
            design::install_fonts(ctx, design::Typeface::Windows);
            ctx.set_theme(egui::ThemePreference::Dark);
            ctx.set_visuals(design::visuals());
            ctx.style_mut(|s| {
                s.text_styles
                    .insert(egui::TextStyle::Body, egui::FontId::proportional(14.));
                s.text_styles
                    .insert(egui::TextStyle::Button, egui::FontId::proportional(14.));
                s.spacing.interact_size.y = 30.;
            });
            let gpu = match &cc.wgpu_render_state {
                Some(state) if av1::bind(state, false).is_ok() => state.adapter.get_info().name,
                _ => "Adaptér obrazu se nepodařilo svázat s AV1".into(),
            };
            let mut inspector = Inspector {
                saved,
                q: saved.unwrap_or_default(),
                list: sources(false),
                index: 0,
                pending: None,
                data: None,
                error: None,
                modes: false,
                copied: None,
                gpu,
                show_gpus: false,
                gpu_pending: None,
                gpu_text: None,
            };
            inspector.measure(ctx);
            Ok(Box::new(inspector))
        }),
    )
}
