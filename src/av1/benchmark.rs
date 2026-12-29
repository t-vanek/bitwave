//! Local, paced GPU loopback. Synthetic source -> production AV1 compressor ->
//! production player -> ready GPU surface. No capture, network or presentation.
mod report;
use super::{Color, Filter, Pixels, api, rates};
use crate::{
    metrics::Metrics,
    video::{Admission, Compressor, Player, Quality},
};
use anyhow::{Context, Result, ensure};
use eframe::egui;
use report::{Outcome, Report, Sample, Snapshot};
use std::{
    collections::VecDeque,
    ptr,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const HEIGHT: u32 = 2160;
const FPS: u32 = 60;
const MODES: [Color; 2] = [Color::Sdr8, Color::Hdr10];
const WARMUP: u32 = 2;
const FAST_PATTERN: u32 = 0x1000_0000;

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Scenario {
    #[default]
    Standard,
    Load,
    Pressure,
    Switch,
    Endurance,
}

impl Scenario {
    const ALL: [Self; 5] = [
        Self::Standard,
        Self::Load,
        Self::Pressure,
        Self::Switch,
        Self::Endurance,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Standard => "Standardní test",
            Self::Load => "Zátěž GPU",
            Self::Pressure => "Omezená paměť GPU",
            Self::Switch => "Změny kvality",
            Self::Endurance => "Výdrž 30 minut",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Standard => "Pohyblivý objekt na barevném přechodu ve 4K při 45 Mb/s.",
            Self::Load => "Rychlý pohyb po celé ploše. GPU zároveň převádí druhý obraz ve 4K.",
            Self::Pressure => {
                "Od 2. do 8. sekundy dostane jen testovací kodér signál nedostatku paměti. Test paměť uměle nezaplňuje."
            }
            Self::Switch => {
                "Každé dvě sekundy se mění datový tok nebo rozlišení. Test přejde ze 4K na 1080p a zpět."
            }
            Self::Endurance => "15 minut SDR a 15 minut HDR při stálém nastavení 4K a 45 Mb/s.",
        }
    }

    fn seconds(self) -> u32 {
        if self == Self::Endurance { 15 * 60 } else { 10 }
    }

    fn slots(self) -> u32 {
        (WARMUP + self.seconds()) * FPS
    }

    fn quality(self, color: Color, second: u32) -> Quality {
        let (height, kbps) = match (self, second) {
            (Self::Switch, 2..4) => (HEIGHT, 22_000),
            (Self::Switch, 4..6) => (1080, 10_000),
            (Self::Switch, 6..8) => (1080, 16_000),
            _ => (HEIGHT, 45_000),
        };
        Quality {
            color,
            height,
            fps: FPS,
            kbps,
            ..Default::default()
        }
    }

    fn pressure(self, second: u32) -> bool {
        self == Self::Pressure && (2..8).contains(&second)
    }
}

#[derive(Default)]
struct Progress {
    stop: AtomicBool,
    ticks: AtomicU32,
}

fn source(q: Quality) -> Result<Filter> {
    let bridge = api().context("Chybí knihovna BitWave.Media.dll.")?;
    let (width, height, color) = (q.height * 16 / 9, q.height, q.color);
    // A null source selects the synthetic compute shader. Filter owns the handle
    // and retires it asynchronously, including on cancellation or device loss.
    let raw = unsafe { (bridge.capture)(ptr::null_mut(), width, height, color as u32) };
    ensure!(!raw.is_null(), "Nelze připravit zkušební obraz.");
    Ok(Filter {
        raw,
        size: (width, height, width, height, color),
    })
}

fn pattern(filter: &mut Filter, pattern_id: u32) -> Result<Option<Rc<Pixels>>> {
    let bridge = api().context("Chybí knihovna videa.")?;
    let mut thumbnail = ptr::null_mut();
    let mut busy = 0;
    // Without a source, tw >= 4 identifies a moving synthetic pattern.
    // No thumbnail is requested and the returned picture owns its GPU fence.
    let raw = unsafe {
        (bridge.frame)(
            filter.raw,
            ptr::null_mut(),
            pattern_id,
            0,
            &mut thumbnail,
            &mut busy,
        )
    };
    if raw.is_null() {
        ensure!(busy != 0, "GPU nevytvořilo zkušební snímek.");
        return Ok(None);
    }
    Ok(Some(Rc::new(Pixels {
        color: filter.size.4,
        raw,
        width: filter.size.0,
        height: filter.size.1,
    })))
}

// Keep a single continuous AV1 sequence across all changes. The expected
// format follows the input through both GPU queues, including delayed frames.
fn measure(scenario: Scenario, color: Color, progress: &Progress, offset: u32) -> Result<Sample> {
    for height in [HEIGHT, 1080] {
        if height != HEIGHT && scenario != Scenario::Switch {
            continue;
        }
        let supports = |encode| rates(height * 16 / 9, height, color, encode) & (1 << 4) != 0;
        ensure!(supports(true), "GPU nepodporuje kódování {height}p60.");
        ensure!(supports(false), "GPU nepodporuje dekódování {height}p60.");
    }
    let initial = scenario.quality(color, 0);
    let mut filter = source(initial)?;
    let mut extra = (scenario == Scenario::Load)
        .then(|| source(initial))
        .transpose()?;
    let metrics = Metrics::default();
    let mut encoder = Compressor::new(initial)?;
    let mut decoder = Player::default();
    let mut pending = VecDeque::<(Instant, Quality)>::new();
    let mut packet: Option<Vec<u8>> = None;
    let mut sample = Sample::new(scenario);
    let base = Instant::now();
    let start = base + Duration::from_secs(WARMUP.into());
    let end = start + Duration::from_secs(scenario.seconds().into());
    let mut next = 0;
    while Instant::now() < end {
        ensure!(!progress.stop.load(Ordering::Acquire), "Měření zastaveno.");
        while let Some((_, image)) = decoder.poll(&metrics)? {
            let (input, q) = pending.pop_front().context("Chybí čas vstupu.")?;
            ensure!(
                image.color == color
                    && image.size == [(q.height * 16 / 9) as usize, q.height as usize],
                "Neočekávaný výstup dekodéru."
            );
            sample.record(start, input, Instant::now(), q);
        }
        loop {
            if packet.is_none() {
                let Some((bytes, _)) = encoder.poll(&metrics)? else {
                    break;
                };
                let counts = metrics.snapshot();
                ensure!(
                    !bytes.is_empty() && counts.skipped == 0,
                    "Kodér nedokončil souvislý proud AV1."
                );
                sample.packet(start, Instant::now(), bytes.len(), counts.limit);
                packet = Some(bytes);
            }
            if let Some(bytes) = packet.as_deref() {
                match decoder.submit(1, bytes)? {
                    Admission::Submitted => packet = None,
                    Admission::Busy => break,
                    Admission::Lost => anyhow::bail!("Přerušena návaznost snímků."),
                }
            }
        }

        // Deadlines stay on the original timeline. Never burst delayed frames
        // to inflate the measured refresh rate after a scheduling gap.
        let now = Instant::now();
        let slot = (now.duration_since(base).as_nanos() * u128::from(FPS) / 1_000_000_000) as u32;
        if slot >= scenario.slots() {
            break;
        }
        if slot >= next {
            next = slot + 1;
            progress.ticks.store(offset + next, Ordering::Relaxed);
            let second = (slot / FPS).saturating_sub(WARMUP);
            let q = scenario.quality(color, second);
            encoder.simulate_pressure(scenario.pressure(second));
            let pattern_id = if extra.is_some() {
                FAST_PATTERN + slot
            } else {
                4 + slot
            };
            // The extra conversion uses a separate compute queue. Its pool
            // holds the resource until the fence completes even after drop.
            let converted = if let Some(other) = extra.as_mut() {
                pattern(other, pattern_id + 60)?.is_some()
            } else {
                false
            };
            let ready = q == encoder.quality || encoder.reconfigure(q)?;
            if ready && filter.size.1 != q.height {
                filter = source(q)?;
            }
            let submitted =
                ready && !encoder.full() && submit_pattern(&mut encoder, &mut filter, pattern_id)?;
            if submitted {
                pending.push_back((now, q));
            }
            if now >= start {
                sample.tick(second, submitted, converted);
            }
        }
        encoder.arm()?;
        decoder.arm()?;
        let deadline =
            base + Duration::from_nanos((u64::from(next) * 1_000_000_000).div_ceil(u64::from(FPS)));
        let delay = deadline.saturating_duration_since(Instant::now());
        if pending.is_empty() {
            thread::sleep(delay);
        } else {
            thread::park_timeout(delay);
        }
    }
    Ok(sample)
}

fn submit_pattern(encoder: &mut Compressor, filter: &mut Filter, id: u32) -> Result<bool> {
    let Some(pixels) = pattern(filter, id)? else {
        return Ok(false);
    };
    encoder.submit(pixels, false, "benchmark")
}

fn execute(scenario: Scenario, index: usize, progress: &Progress) -> Outcome {
    let color = MODES[index];
    let offset = index as u32 * scenario.slots();
    progress.ticks.store(offset, Ordering::Relaxed);
    // Headless hardware tests have no bound renderer to keep the adapter
    // alive while sampling the budget outside the measurement.
    #[cfg(test)]
    let _device = super::Codec::decoder();
    let before = Snapshot::read();
    let result = measure(scenario, color, progress, offset);
    if result.is_ok() {
        // The native memory monitor caches DXGI samples for 750 ms. Give the
        // asynchronous retire callbacks and the cache a chance to settle.
        for _ in 0..20 {
            if progress.stop.load(Ordering::Acquire) {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
    let after = Snapshot::read();
    Outcome::new(color, before, after, result)
}

struct Run {
    progress: Arc<Progress>,
    rx: mpsc::Receiver<Outcome>,
    thread: thread::JoinHandle<()>,
}

#[derive(Default)]
pub struct Benchmark {
    scenario: Scenario,
    run: Option<Run>,
    report: Option<Report>,
    summary: String,
    saved: String,
}

impl Benchmark {
    pub fn running(&self) -> bool {
        self.run
            .as_ref()
            .is_some_and(|job| !job.thread.is_finished())
    }

    pub fn cancel(&mut self) {
        if let Some(job) = &self.run
            && !job.thread.is_finished()
        {
            job.progress.stop.store(true, Ordering::Release);
            job.thread.thread().unpark();
        }
    }

    fn start(&mut self) -> Result<()> {
        let scenario = self.scenario;
        let progress = Arc::new(Progress::default());
        let worker = progress.clone();
        let (tx, rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("BitWave 4K60".into())
            .spawn(move || {
                for index in 0..MODES.len() {
                    if worker.stop.load(Ordering::Acquire) {
                        break;
                    }
                    let outcome = execute(scenario, index, &worker);
                    if worker.stop.load(Ordering::Acquire) || tx.send(outcome).is_err() {
                        break;
                    }
                }
            })?;
        let report = Report::new(scenario);
        self.summary = report.summary();
        self.saved.clear();
        self.report = Some(report);
        self.run = Some(Run {
            progress,
            rx,
            thread,
        });
        Ok(())
    }

    fn poll(&mut self) {
        if let Some(job) = &self.run
            && let Some(report) = &mut self.report
        {
            let finished = job.thread.is_finished();
            for outcome in job.rx.try_iter() {
                report.runs.push(outcome);
                self.summary = report.summary();
            }
            if finished && let Some(job) = self.run.take() {
                report.finish(
                    job.thread.join().is_ok(),
                    job.progress.stop.load(Ordering::Acquire),
                );
                self.summary = report.summary();
            }
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, busy: bool) {
        self.poll();
        ui.strong("Místní test 4K při 60 FPS");
        ui.weak("Syntetický obraz projde převodem, kódováním a dekódováním AV1. Plocha se nesnímá. Test nezahrnuje síť ani zobrazení na monitoru.");
        if busy {
            self.cancel();
            ui.weak("Test lze spustit po ukončení hovoru a sdílení.");
        }
        if let Some(job) = &self.run {
            let n = job.progress.ticks.load(Ordering::Relaxed);
            let per_mode = self.scenario.slots();
            let mode = MODES[(n.saturating_sub(1) / per_mode).min(1) as usize];
            let stage = if job.progress.stop.load(Ordering::Acquire) {
                "Zastavuji"
            } else if n > 0 && n.is_multiple_of(per_mode) {
                "Měření paměti po testu"
            } else if n % per_mode < WARMUP * FPS {
                "Zahřívání"
            } else {
                "Měření"
            };
            ui.label(format!("{stage}  ·  {}", mode.label()));
            ui.add(egui::ProgressBar::new(n as f32 / (2 * per_mode) as f32).show_percentage());
            if ui.button("Zastavit měření").clicked() {
                self.cancel();
            }
            ui.ctx().request_repaint_after(Duration::from_millis(150));
        } else {
            egui::ComboBox::from_id_salt("av1-benchmark")
                .width(ui.available_width())
                .selected_text(self.scenario.title())
                .show_ui(ui, |ui| {
                    for mode in Scenario::ALL {
                        ui.selectable_value(&mut self.scenario, mode, mode.title());
                    }
                });
            ui.weak(self.scenario.description());
            ui.weak("Ponech tuto záložku otevřenou. Přepnutí nebo minimalizace měření zastaví.");
            let label = if self.scenario == Scenario::Endurance {
                "Spustit SDR a HDR  ·  asi 30 min"
            } else {
                "Spustit SDR a HDR  ·  asi 26 s"
            };
            if ui.add_enabled(!busy, egui::Button::new(label)).clicked() {
                if let Err(e) = self.start() {
                    self.saved = format!("Spuštění selhalo. {e}");
                } else {
                    ui.ctx().request_repaint();
                }
            }
        }
        if let Some(report) = &self.report {
            ui.label(&self.summary);
            if self.run.is_none() && !report.runs.is_empty() {
                ui.weak("Paměť GPU měříme pro celý BitWave jednou za sekundu. Pomlčka označuje nedostupný údaj.");
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Kopírovat výsledek").clicked() {
                        ui.ctx().copy_text(self.summary.clone());
                    }
                    if ui.button("Uložit JSON").clicked()
                        && let Some(path) = report::choose_destination()
                    {
                        self.saved = match report.save(&path) {
                            Ok(()) => "Výsledky uloženy.".to_owned(),
                            Err(e) => format!("Uložení selhalo. {e}"),
                        };
                    }
                });
            }
        }
        if !self.saved.is_empty() {
            ui.label(&self.saved);
        }
    }
}

impl Drop for Benchmark {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn benchmark_counts_only_the_fixed_window_and_reports_stalls() -> Result<()> {
        let start = Instant::now();
        let scenario = Scenario::Standard;
        let mut sample = Sample::new(scenario);
        for millis in [0, 17, 47, 10_000] {
            let end = start + Duration::from_millis(millis);
            sample.record(start, start, end, scenario.quality(Color::Sdr8, 0));
        }
        let scores = sample.finish()?;
        assert_eq!(scores.seconds[0].decoded, 3);
        assert_eq!(scores.decoded, 3);
        assert_eq!(scores.gaps_over_25_ms, 1);
        Ok(())
    }

    #[test]
    fn schedules_exclude_warmup_and_limit_pressure() {
        let seconds = Scenario::Endurance.seconds();
        assert_eq!(seconds * MODES.len() as u32, 1800);
        assert_eq!(Scenario::Endurance.slots(), (WARMUP + seconds) * FPS);
        for scenario in Scenario::ALL {
            for second in 0..scenario.seconds() {
                let quality = scenario.quality(Color::Hdr10, second);
                assert!(quality.validate().is_ok());
                assert_eq!(quality.color, Color::Hdr10);
                assert_eq!(
                    scenario.pressure(second),
                    scenario == Scenario::Pressure && (2..8).contains(&second)
                );
            }
        }
        assert_eq!(
            [0, 2, 4, 6, 8].map(|s| {
                let q = Scenario::Switch.quality(Color::Sdr8, s);
                (q.height, q.kbps)
            }),
            [
                (2160, 45000),
                (2160, 22000),
                (1080, 10000),
                (1080, 16000),
                (2160, 45000)
            ]
        );
    }

    #[test]
    fn benchmark_json_tracks_transitions_and_missing_memory() -> Result<()> {
        let scenario = Scenario::Switch;
        let mut sample = Sample::new(scenario);
        let start = Instant::now();
        for s in 0..scenario.seconds() {
            let now = start + Duration::from_secs(s.into());
            sample.record(start, now, now, scenario.quality(Color::Hdr10, s));
            sample.packet(start, now, 24, 2);
        }
        let mut report = Report::new(scenario);
        report.runs.push(Outcome::new(
            Color::Hdr10,
            Snapshot::default(),
            Snapshot::default(),
            Ok(sample),
        ));
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("test.json");
        assert!(report.save(&path.with_extension("exe")).is_err());
        report.save(&path)?;
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
        let scores = &json["runs"][0]["scores"];
        assert!(scores["sampled_peak_bytes"].is_null());
        assert_eq!(scores["decoded_transitions"], 4);
        assert_eq!(scores["seconds"][4]["target_height"], 1080);
        assert_eq!(scores["seconds"][4]["encoded_bytes"], 24);
        assert_eq!(scores["seconds"][4]["encoder_limit"], 2);
        Ok(())
    }

    #[test]
    fn report_cannot_claim_success_after_device_loss_or_partial_run() {
        let mut report = Report::new(Scenario::Standard);
        report.finish(true, false);
        assert_eq!(report.status, "failed");
        report.finish(true, true);
        assert_eq!(report.status, "cancelled");
        for color in MODES {
            report.runs.push(Outcome::new(
                color,
                Snapshot::default(),
                Snapshot::default(),
                Err(anyhow::anyhow!("device lost")),
            ));
        }
        report.finish(true, false);
        assert_eq!(report.status, "failed");
    }

    fn hardware(scenario: Scenario) -> Result<()> {
        let mut report = Report::new(scenario);
        let path = std::env::var_os("BITWAVE_TEST_REPORT").map(std::path::PathBuf::from);
        for index in 0..MODES.len() {
            let run = execute(scenario, index, &Progress::default());
            println!("{}", run.summary(scenario));
            report.runs.push(run);
            if index + 1 == MODES.len() || report.runs[index].error.is_some() {
                report.finish(true, false);
            }
            if let Some(path) = &path {
                report.save(path)?;
            }
            let run = &report.runs[index];
            let scores = run.scores.as_ref().context("Chybí výsledky měření.")?;
            if scenario == Scenario::Endurance {
                run.verify_retirement()?;
            }
            assert!(scores.submitted <= scenario.seconds() * FPS);
            assert!(scores.decoded > (scenario.seconds() * 30) as usize);
            assert!(scores.seconds.iter().all(|b| b.decoded > 0));
            match scenario {
                Scenario::Load => assert!(scores.seconds.iter().all(|b| b.extra_conversions > 0)),
                Scenario::Pressure => assert!(
                    scores.seconds[3..8]
                        .iter()
                        .all(|b| b.encoder_limit == Some(1))
                ),
                Scenario::Switch => assert_eq!(scores.decoded_transitions, 4),
                _ => {}
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "Local synthetic DX12 4K60 AV1 encode and decode benchmark"]
    fn hardware_av1_benchmark() -> Result<()> {
        hardware(Scenario::Standard)
    }

    #[test]
    #[ignore = "DX12 high motion and concurrent conversions"]
    fn hardware_av1_benchmark_load() -> Result<()> {
        hardware(Scenario::Load)
    }

    #[test]
    #[ignore = "DX12 isolated pressure simulation"]
    fn hardware_av1_benchmark_pressure() -> Result<()> {
        hardware(Scenario::Pressure)
    }

    #[test]
    #[ignore = "DX12 live target changes, 4K to 1080p and back"]
    fn hardware_av1_benchmark_switch() -> Result<()> {
        hardware(Scenario::Switch)
    }

    #[test]
    #[ignore = "30 minutes of DX12 4K60 AV1 SDR and HDR"]
    fn hardware_av1_endurance_30min() -> Result<()> {
        hardware(Scenario::Endurance)
    }
}
