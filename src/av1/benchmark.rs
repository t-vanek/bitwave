//! Local, paced GPU loopback. Synthetic source -> production compressor ->
//! production player -> ready GPU surface. No capture, network or presentation.
mod comparison;
mod report;
#[cfg(test)]
mod split;
use super::{Color, Filter, Pixels, api, rates};
use crate::{
    metrics::Metrics,
    video::{Admission, Compressor, Player, Quality, VideoCodec},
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
fn modes(codec: VideoCodec) -> &'static [Color] {
    if codec.supports(Color::Hdr10) {
        &MODES
    } else {
        &MODES[..1]
    }
}
const WARMUP: u32 = 2;
const SCENE_PATTERN: u32 = 0x3000_0000;
const TEXT_PATTERN: u32 = 0x2000_0000;
const FAST_PATTERN: u32 = 0x1000_0000;

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Scenario {
    #[default]
    Standard,
    Minute,
    Load,
    Pressure,
    Switch,
    Endurance,
}

impl Scenario {
    const ALL: [Self; 6] = [
        Self::Standard,
        Self::Minute,
        Self::Load,
        Self::Pressure,
        Self::Switch,
        Self::Endurance,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Standard => "Standardní test",
            Self::Minute => "Stabilita · minuta na režim",
            Self::Load => "Zátěž GPU",
            Self::Pressure => "Omezená paměť GPU",
            Self::Switch => "Změny kvality",
            Self::Endurance => "Výdrž · 15 minut na režim",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Standard => "Pohyblivý objekt na barevném přechodu ve 4K při 45 Mb/s.",
            Self::Minute => "60 sekund pohybu při 45 Mb/s pro každý podporovaný barevný režim.",
            Self::Load => "Rychlý pohyb po celé ploše. GPU zároveň převádí druhý obraz ve 4K.",
            Self::Pressure => {
                "Od 2. do 8. sekundy dostane jen testovací kodér signál nedostatku paměti. Test paměť uměle nezaplňuje."
            }
            Self::Switch => {
                "Každé dvě sekundy se mění datový tok nebo rozlišení. Test přejde ze 4K na 1080p a zpět."
            }
            Self::Endurance => "15 minut pro každý režim při stálém nastavení 4K a 45 Mb/s.",
        }
    }

    fn seconds(self) -> u32 {
        match self {
            Self::Endurance => 15 * 60,
            Self::Minute => 60,
            _ => 10,
        }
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
        effect: 0,
        raw,
        size: (width, height, width, height, color),
    })
}

fn scene_filter(q: Quality, scene: Option<&image::RgbaImage>) -> Result<Filter> {
    let filter = source(q)?;
    if let Some(img) = scene {
        let upload = api()
            .and_then(|a| a.scene)
            .context("Aktualizuj modul BitWave.Media.dll.")?;
        // SAFETY: fresh synthetic capture, RGBA length bounded by benchmark_raster.
        let ok = unsafe {
            upload(
                filter.raw,
                img.as_ptr(),
                img.width(),
                img.height(),
                img.len() as u32,
            )
        };
        ensure!(ok == 1, "Přenos obrázku na GPU selhal.");
    }
    Ok(filter)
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
        captured: None,
        color: filter.size.4,
        raw,
        width: filter.size.0,
        height: filter.size.1,
    })))
}

// Keep a single continuous sequence across all changes. The expected
// format follows the input through both GPU queues, including delayed frames.
fn measure(
    scenario: Scenario,
    codec: VideoCodec,
    color: Color,
    progress: &Progress,
    offset: u32,
    scene: Option<&image::RgbaImage>,
) -> Result<Sample> {
    for height in [HEIGHT, 1080] {
        if height != HEIGHT && scenario != Scenario::Switch {
            continue;
        }
        let supports = |encode| {
            let w = height * 16 / 9;
            let mask = if codec == VideoCodec::Av1 {
                rates(w, height, color, encode)
            } else {
                super::codec_rates(codec, w, height, color, encode)
            };
            mask & (1 << 4) != 0
        };
        ensure!(supports(true), "GPU nepodporuje kódování {height}p60.");
        ensure!(supports(false), "GPU nepodporuje dekódování {height}p60.");
    }
    let quality = |second| Quality {
        codec,
        ..scenario.quality(color, second)
    };
    let initial = quality(0);
    let mut filter = scene_filter(initial, scene)?;
    let mut extra = (scenario == Scenario::Load)
        .then(|| source(initial))
        .transpose()?;
    let metrics = Metrics::default();
    let mut encoder = Compressor::new(initial)?;
    let mut decoder = Player::default();
    let mut pending = VecDeque::<(Instant, Quality, u32)>::new();
    let mut last_image = None;
    let text = scenario == Scenario::Switch && api().is_some_and(|a| a.probes.is_some());
    let mut probes = Vec::with_capacity(5);
    let mut sampled_phase = None;
    let mut packet: Option<Vec<u8>> = None;
    let mut sample = Sample::new(scenario);
    let _timer = crate::video::VideoTimer::start();
    let base = Instant::now();
    let start = base + Duration::from_secs(WARMUP.into());
    let end = start + Duration::from_secs(scenario.seconds().into());
    let mut next = 0;
    while Instant::now() < end {
        ensure!(!progress.stop.load(Ordering::Acquire), "Měření zastaveno.");
        while let Some((_, image)) = decoder.poll(&metrics)? {
            let (input, q, pattern_id) = pending.pop_front().context("Chybí čas vstupu.")?;
            ensure!(
                image.codec == codec
                    && image.color == color
                    && image.size == [(q.height * 16 / 9) as usize, q.height as usize],
                "Neočekávaný výstup dekodéru."
            );
            sample.record(start, input, Instant::now(), q);
            if text && input >= start {
                let second = input.duration_since(start).as_secs();
                if second % 2 == 1 && sampled_phase != Some(second) {
                    sampled_phase = Some(second);
                    probes.push((
                        second,
                        q.kbps,
                        comparison::Probe::begin(pattern_id, &image)?,
                    ));
                }
            }
            last_image = Some((pattern_id, image));
        }
        loop {
            if packet.is_none() {
                let Some((bytes, _)) = encoder.poll(&metrics)? else {
                    break;
                };
                let counts = metrics.snapshot();
                ensure!(
                    !bytes.is_empty() && counts.skipped == 0,
                    "Kodér nedokončil souvislý proud {}.",
                    codec.label()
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
            let q = quality(second);
            encoder.simulate_pressure(scenario.pressure(second));
            let pattern_id = if extra.is_some() {
                FAST_PATTERN + slot
            } else if scene.is_some() {
                SCENE_PATTERN + slot
            } else if text {
                TEXT_PATTERN + 4 + slot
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
                filter = scene_filter(q, scene)?;
            }
            let admission = if !ready {
                Trial::Reconfigure
            } else if encoder.full() {
                Trial::QueueFull
            } else if let Some(pixels) = pattern(&mut filter, pattern_id)? {
                if encoder.submit(pixels, false, "benchmark")? {
                    Trial::Submitted
                } else {
                    Trial::EncoderBusy
                }
            } else {
                Trial::ConversionBusy
            };
            if matches!(admission, Trial::Submitted) {
                pending.push_back((now, q, pattern_id));
            }
            if now >= start {
                sample.tick(second, admission, converted);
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
    for (second, target, probe) in probes {
        sample.phases.push(report::Phase {
            second,
            target_kbps: target,
            image: probe.finish(progress, scene)?,
        });
    }
    if let Some((id, image)) = last_image {
        // Never block a timed frame, a call or the live screen capture path.
        match comparison::compare(id, &image, progress, scene) {
            Ok(result) => sample.quality_sample = Some(result),
            Err(error) => sample.quality_error = Some(error.to_string()),
        }
    }
    Ok(sample)
}

// Queue sparse readback on decoded surfaces. Resolve only after the timed
// run, using the exact AV1 input sequence rather than wall time or FPS.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct NetworkProbes(Vec<(u64, usize, comparison::Probe)>);
#[cfg(test)]
// SAFETY: the test hands off exclusive ownership of submitted
// BenchmarkPatches jobs. Each holds its own D3D12 resources and fence,
// with no decoder or thread-local state. Only the owner polls or drops it.
unsafe impl Send for NetworkProbes {}
#[cfg(test)]
impl NetworkProbes {
    pub fn append(&mut self, other: &mut Self) {
        self.0.append(&mut other.0);
    }
    pub fn record(&mut self, sec: u64, viewer: usize, image: &crate::av1::Surface) -> Result<()> {
        let seq = image.packet_seq.context("Missing synthetic frame ID")?;
        ensure!(seq < 0x1000_0000 && self.0.len() < 64);
        self.0.push((
            sec,
            viewer,
            comparison::Probe::begin(FAST_PATTERN + seq, image)?,
        ));
        Ok(())
    }
    pub fn verify(self) -> Result<()> {
        let mut measured = [[0; 3]; 2];
        for (sec, v, probe) in self.0 {
            let p = probe.finish(&Progress::default(), None)?;
            let phase = if sec < 45 {
                0
            } else if sec < 60 {
                1
            } else {
                2
            };
            println!(
                "quality t={sec} viewer={v} seq={} w={} h={} pixels={} rgb_mae={:.3} psnr={:.3}",
                p.pattern_id - FAST_PATTERN,
                p.width,
                p.height,
                p.pixels,
                p.mean_abs_rgb,
                p.psnr_db.unwrap_or(f64::INFINITY)
            );
            ensure!(
                p.pixels == 36_864 && p.mean_abs_rgb < 25. && p.psnr_db.is_none_or(|v| v > 18.),
                "synthetic network quality {p:?}"
            );
            if p.tone_mapped {
                let mae = p.hdr_luma_mae_nits.context("Missing HDR luma")?;
                println!("hdr t={sec} viewer={v} luma_mae_nits={mae:.3}");
                ensure!(mae.is_finite() && mae < 50., "HDR luma {mae}");
            }
            measured[v][phase] += 1;
        }
        ensure!(
            measured == [[3, 15, 3]; 2],
            "missing quality samples {measured:?}"
        );
        Ok(())
    }
}

#[cfg(test)]
pub(crate) fn moving_video(q: Quality) -> Result<impl FnMut(u32) -> Result<Rc<Pixels>>> {
    let mut filter = source(q)?;
    Ok(move |frame| {
        pattern(&mut filter, FAST_PATTERN + frame)?.context("Synthetic frame unavailable")
    })
}

enum Trial {
    Submitted,
    Reconfigure,
    QueueFull,
    ConversionBusy,
    EncoderBusy,
}

fn execute(
    scenario: Scenario,
    codec: VideoCodec,
    index: usize,
    progress: &Progress,
    scene: Option<&std::path::Path>,
) -> Outcome {
    let color = modes(codec)[index];
    let offset = index as u32 * scenario.slots();
    progress.ticks.store(offset, Ordering::Relaxed);
    // Headless hardware tests have no bound renderer to keep the adapter
    // alive while sampling the budget outside the measurement.
    #[cfg(test)]
    let _device = super::Codec::decoder();
    let before = Snapshot::read();
    let result = scene
        .map(crate::picture::benchmark_raster)
        .transpose()
        .and_then(|img| measure(scenario, codec, color, progress, offset, img.as_ref()));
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
    codec: VideoCodec,
    scenario: Scenario,
    run: Option<Run>,
    report: Option<Report>,
    summary: String,
    saved: String,
    scene: Option<std::path::PathBuf>,
}

impl Benchmark {
    pub fn progress_seconds(&self) -> u32 {
        self.run
            .as_ref()
            .map_or(0, |job| job.progress.ticks.load(Ordering::Relaxed) / FPS)
    }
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
        let codec = self.codec;
        let scene = if scenario == Scenario::Switch {
            self.scene.take()
        } else {
            None
        };
        let progress = Arc::new(Progress::default());
        let worker = progress.clone();
        let (tx, rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("BitWave 4K60".into())
            .spawn(move || {
                for index in 0..modes(codec).len() {
                    if worker.stop.load(Ordering::Acquire) {
                        break;
                    }
                    let outcome = execute(scenario, codec, index, &worker, scene.as_deref());
                    if worker.stop.load(Ordering::Acquire) || tx.send(outcome).is_err() {
                        break;
                    }
                }
            })?;
        let report = Report::new(scenario, codec);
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
        ui.weak("Test měří převod, kódování a dekódování umělého obrazu. Plocha se nesnímá. Síť a zobrazení na monitoru se neměří.");
        ui.add_enabled_ui(self.run.is_none(), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Testovaný kodek");
                for kind in [VideoCodec::Av1, VideoCodec::H264, VideoCodec::Hevc] {
                    crate::design::controls::choose(ui, &mut self.codec, kind, kind.label());
                }
            })
        });
        if busy {
            self.cancel();
            ui.weak("Test lze spustit po ukončení hovoru a sdílení.");
        }
        if let Some(job) = &self.run {
            let n = job.progress.ticks.load(Ordering::Relaxed);
            let per_mode = self.scenario.slots();
            let list = modes(self.codec);
            let mode = list[((n.saturating_sub(1) / per_mode) as usize).min(list.len() - 1)];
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
            ui.add(
                egui::ProgressBar::new(n as f32 / (list.len() as u32 * per_mode) as f32)
                    .show_percentage(),
            );
            if ui.button("Zastavit měření").clicked() {
                self.cancel();
            }
            ui.ctx().request_repaint_after(Duration::from_millis(150));
        } else {
            crate::design::controls::combo("av1-benchmark")
                .width(ui.available_width())
                .selected_text(self.scenario.title())
                .show_ui(ui, |ui| {
                    for mode in Scenario::ALL {
                        ui.selectable_value(&mut self.scenario, mode, mode.title());
                    }
                });
            ui.weak(self.scenario.description());
            if self.scenario == Scenario::Switch {
                if self.scene.is_some() {
                    ui.label("Vybraný obrázek nahradí vzor pro tento běh. Do výsledků se uloží jen čísla.");
                    if ui.button("Vrátit testovací vzor").clicked(){self.scene=None;}
                } else if ui.add_enabled(!busy,egui::Button::new("Vybrat vlastní PNG nebo JPEG…")).on_hover_text("Místní porovnání · 1:1 s posunem · nejvýše 4096 px na stranu a 12 Mpx. Pro HDR se převede do lineárního světla.").clicked(){
                    self.scene=crate::app::benchmark_image();
                }
            }
            ui.weak("Ponech tuto záložku otevřenou. Přepnutí nebo minimalizace měření zastaví.");
            let count = modes(self.codec).len() as u32;
            let colors = if count == 1 { "SDR" } else { "SDR a HDR" };
            let label = if self.scenario == Scenario::Endurance {
                format!("Spustit {colors}  ·  asi {} min", 15 * count)
            } else {
                format!(
                    "Spustit {colors}  ·  asi {} s",
                    (self.scenario.seconds() + WARMUP + 1) * count
                )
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
        sample.record(
            start,
            start - Duration::from_millis(5),
            start,
            scenario.quality(Color::Sdr8, 0),
        );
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
    fn benchmark_accounts_for_every_slot() -> Result<()> {
        let scenario = Scenario::Standard;
        let mut sample = Sample::new(scenario);
        let start = Instant::now();
        for (i, trial) in [
            Trial::Submitted,
            Trial::QueueFull,
            Trial::ConversionBusy,
            Trial::EncoderBusy,
            Trial::Reconfigure,
            Trial::Submitted,
        ]
        .into_iter()
        .enumerate()
        {
            if matches!(trial, Trial::Submitted) {
                let t = start + Duration::from_millis(i as u64 * 17);
                sample.record(start, t, t, scenario.quality(Color::Sdr8, 0));
            }
            sample.tick(0, trial, false);
        }
        let scores = serde_json::to_value(sample.finish()?)?;
        let first = &scores["seconds"][0];
        assert_eq!(first["missed_deadline"], FPS - 6);
        assert_eq!(first["submitted"], 2);
        for key in [
            "queue_full",
            "conversion_busy",
            "encoder_busy",
            "reconfigure",
        ] {
            assert_eq!(first[key], 1);
        }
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
        let mut report = Report::new(scenario, VideoCodec::Av1);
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
        let mut report = Report::new(Scenario::Standard, VideoCodec::Av1);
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
        hardware_for(scenario, VideoCodec::Av1)
    }

    fn hardware_for(scenario: Scenario, codec: VideoCodec) -> Result<()> {
        if let Some(value) = std::env::var_os("BITWAVE_TEST_ADAPTER") {
            let index = value
                .to_str()
                .context("Neplatný index adaptéru")?
                .parse::<u32>()?;
            ensure!(
                crate::av1::probe::with_adapter(index, false, || run_modes(scenario, codec))?,
                "Adaptér DXGI {index} nebyl nalezen."
            );
            return Ok(());
        }
        run_modes(scenario, codec)
    }

    fn run_modes(scenario: Scenario, codec: VideoCodec) -> Result<()> {
        let mut report = Report::new(scenario, codec);
        let path = std::env::var_os("BITWAVE_TEST_REPORT").map(std::path::PathBuf::from);
        for index in 0..modes(codec).len() {
            let scene = std::env::var_os("BITWAVE_TEST_SCENE")
                .map(std::path::PathBuf::from)
                .filter(|_| scenario == Scenario::Switch);
            let run = execute(
                scenario,
                codec,
                index,
                &Progress::default(),
                scene.as_deref(),
            );
            println!("{} · {}", codec.label(), run.summary(scenario));
            report.runs.push(run);
            if index + 1 == modes(codec).len() || report.runs[index].error.is_some() {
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
            let pixels = scores
                .quality_sample
                .as_ref()
                .context("Chybí vzorek pro ověření obrazu")?;
            assert_eq!(pixels.pixels, 36864);
            assert!(
                pixels.mean_abs_rgb < 25.,
                "Unexpected synthetic image {pixels:?}"
            );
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
                Scenario::Switch => {
                    assert_eq!(scores.decoded_transitions, 4);
                    assert_eq!(scores.resize_gaps_ms.len(), 2);
                    assert_eq!(scores.phases.len(), 5);
                    for p in &scores.phases {
                        assert!(p.image.psnr_db.is_none_or(|v| v >= 18.), "{:?}", p.image);
                        if index == 1 {
                            assert!(
                                p.image.hdr_luma_mae_nits.is_some_and(|err| err < 15.),
                                "{:?}",
                                p.image
                            );
                        }
                        if scene.is_some() {
                            assert!(p.image.local_raster);
                            continue;
                        }
                        assert!(
                            p.image.text_accuracy_percent.is_some_and(|v| v >= 90.),
                            "{:?}",
                            p.image
                        );
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "Local 4K60 AV1 SDR and HDR stability"]
    fn hardware_av1_minute() -> Result<()> {
        hardware(Scenario::Minute)
    }

    #[test]
    #[ignore = "Local 4K60 H.264 SDR stability"]
    fn hardware_h264_minute() -> Result<()> {
        hardware_for(Scenario::Minute, VideoCodec::H264)
    }

    #[test]
    #[ignore = "Local 4K60 H.265 SDR and HDR stability"]
    fn hardware_hevc_minute() -> Result<()> {
        hardware_for(Scenario::Minute, VideoCodec::Hevc)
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
