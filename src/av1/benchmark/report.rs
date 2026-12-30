use super::{Color, FPS, Quality, Scenario, Trial, VideoCodec, WARMUP};
use crate::av1;
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Serialize, Default)]
pub(super) struct Snapshot {
    used_bytes: Option<u64>,
    budget_bytes: Option<u64>,
    encoders_created: u64,
    qp_changes: u64,
    hdr_textures: u64,
    hdr_allocations: u64,
    hdr_releases: u64,
    hdr_sdr_only: u64,
    sync_objects_created: u64,
    sync_objects_reused: u64,
    active_waits: u64,
    device_losses: u64,
}

impl Snapshot {
    pub fn read() -> Self {
        let [used, budget, _, _, _, encoders_created, qp_changes, _] = av1::memory();
        let [
            hdr_textures,
            hdr_allocations,
            hdr_releases,
            hdr_sdr_only,
            sync_objects_created,
            sync_objects_reused,
            active_waits,
            device_losses,
        ] = av1::stats();
        Self {
            used_bytes: (budget != 0).then_some(used),
            budget_bytes: (budget != 0).then_some(budget),
            encoders_created,
            qp_changes,
            hdr_textures,
            hdr_allocations,
            hdr_releases,
            hdr_sdr_only,
            sync_objects_created,
            sync_objects_reused,
            active_waits,
            device_losses,
        }
    }
}

// Input, encoded bytes and decoded output use their own event times. Around a
// format transition the frames in a second need not refer to the same input.
#[derive(Serialize, Default)]
pub(super) struct Second {
    second: u32,
    target_height: u32,
    target_kbps: u32,
    simulated_pressure: bool,
    pub submitted: u32,
    missed_deadline: u32,
    queue_full: u32,
    conversion_busy: u32,
    encoder_busy: u32,
    reconfigure: u32,
    pub decoded: u32,
    encoded_bytes: usize,
    pub extra_conversions: u32,
    pub encoder_limit: Option<usize>,
    used_bytes: Option<u64>,
    budget_bytes: Option<u64>,
    real_pressure: Option<bool>,
}

#[derive(Serialize)]
pub(super) struct Phase {
    pub second: u64,
    pub target_kbps: u32,
    pub image: super::comparison::Comparison,
}

pub(super) struct Sample {
    latency: Vec<Duration>,
    intervals: Vec<Duration>,
    last: Option<Instant>,
    previous_quality: Option<Quality>,
    resize_gaps_ms: Vec<f64>,
    decoded_transitions: u32,
    buckets: Vec<Second>,
    sampled: Option<u32>,
    pub quality_sample: Option<super::comparison::Comparison>,
    pub phases: Vec<Phase>,
    pub quality_error: Option<String>,
}

impl Sample {
    pub fn new(scenario: Scenario) -> Self {
        let buckets = (0..scenario.seconds())
            .map(|second| {
                let q = scenario.quality(Color::Sdr8, second);
                Second {
                    second,
                    missed_deadline: FPS,
                    target_height: q.height,
                    target_kbps: q.kbps,
                    simulated_pressure: scenario.pressure(second),
                    ..Default::default()
                }
            })
            .collect();
        Self {
            latency: Vec::new(),
            intervals: Vec::new(),
            last: None,
            previous_quality: None,
            resize_gaps_ms: Vec::new(),
            decoded_transitions: 0,
            buckets,
            sampled: None,
            quality_sample: None,
            phases: Vec::new(),
            quality_error: None,
        }
    }

    pub fn tick(&mut self, second: u32, admission: Trial, extra: bool) {
        let bucket = &mut self.buckets[second as usize];
        bucket.missed_deadline -= 1;
        match admission {
            Trial::Submitted => bucket.submitted += 1,
            Trial::Reconfigure => bucket.reconfigure += 1,
            Trial::QueueFull => bucket.queue_full += 1,
            Trial::ConversionBusy => bucket.conversion_busy += 1,
            Trial::EncoderBusy => bucket.encoder_busy += 1,
        }
        bucket.extra_conversions += u32::from(extra);
        if self.sampled != Some(second) {
            self.sampled = Some(second);
            let [used, budget, pressure, ..] = av1::memory();
            if budget != 0 {
                bucket.used_bytes = Some(used);
                bucket.budget_bytes = Some(budget);
                bucket.real_pressure = Some(pressure != 0);
            }
        }
    }

    fn bucket(&mut self, start: Instant, now: Instant) -> Option<&mut Second> {
        let second = now.checked_duration_since(start)?.as_secs();
        self.buckets.get_mut(second as usize)
    }

    pub fn packet(&mut self, start: Instant, now: Instant, bytes: usize, limit: usize) {
        if let Some(bucket) = self.bucket(start, now) {
            bucket.encoded_bytes += bytes;
            bucket.encoder_limit = Some(limit);
        }
    }

    pub fn record(&mut self, start: Instant, input: Instant, output: Instant, q: Quality) {
        // A warmup frame can still be in the decoder at the measurement boundary.
        if input < start {
            return;
        }
        let Some(bucket) = self.bucket(start, output) else {
            return;
        };
        bucket.decoded += 1;
        if self.previous_quality.is_some_and(|p| p.height != q.height)
            && let Some(last) = self.last
        {
            self.resize_gaps_ms
                .push(output.duration_since(last).as_secs_f64() * 1000.);
        }
        if self
            .previous_quality
            .replace(q)
            .is_some_and(|prev| prev != q)
        {
            self.decoded_transitions += 1;
        }
        self.latency.push(output.duration_since(input));
        if let Some(last) = self.last.replace(output) {
            self.intervals.push(output.duration_since(last));
        }
    }

    pub fn finish(mut self) -> Result<Scores> {
        ensure!(
            !self.intervals.is_empty(),
            "Není dost dekódovaných snímků k vyhodnocení."
        );
        self.latency.sort_unstable();
        self.intervals.sort_unstable();
        let percentile = |sorted: &[Duration], percent: usize| {
            sorted[(sorted.len() * percent).div_ceil(100) - 1].as_secs_f64() * 1000.
        };
        let decoded = self.latency.len();
        Ok(Scores {
            fps: decoded as f64 / self.buckets.len() as f64,
            submitted: self.buckets.iter().map(|b| b.submitted).sum(),
            decoded,
            decoded_transitions: self.decoded_transitions,
            resize_gaps_ms: self.resize_gaps_ms,
            min_fps: self
                .buckets
                .iter()
                .map(|b| b.decoded)
                .min()
                .unwrap_or_default(),
            max_fps: self
                .buckets
                .iter()
                .map(|b| b.decoded)
                .max()
                .unwrap_or_default(),
            latency_p50_ms: percentile(&self.latency, 50),
            latency_p95_ms: percentile(&self.latency, 95),
            interval_p99_ms: percentile(&self.intervals, 99),
            interval_max_ms: percentile(&self.intervals, 100),
            gaps_over_25_ms: self
                .intervals
                .iter()
                .filter(|&&d| d > Duration::from_millis(25))
                .count(),
            sampled_peak_bytes: self.buckets.iter().filter_map(|b| b.used_bytes).max(),
            seconds: self.buckets,
            quality_sample: self.quality_sample,
            phases: self.phases,
            quality_error: self.quality_error,
        })
    }
}

#[derive(Serialize)]
pub(super) struct Scores {
    fps: f64,
    pub submitted: u32,
    pub decoded: usize,
    pub decoded_transitions: u32,
    pub resize_gaps_ms: Vec<f64>,
    min_fps: u32,
    max_fps: u32,
    latency_p50_ms: f64,
    latency_p95_ms: f64,
    interval_p99_ms: f64,
    interval_max_ms: f64,
    pub gaps_over_25_ms: usize,
    sampled_peak_bytes: Option<u64>,
    pub seconds: Vec<Second>,
    pub quality_sample: Option<super::comparison::Comparison>,
    pub phases: Vec<Phase>,
    quality_error: Option<String>,
}

#[derive(Serialize)]
pub(super) struct Outcome {
    color: Color,
    before: Snapshot,
    after: Snapshot,
    pub scores: Option<Scores>,
    pub error: Option<String>,
}

impl Outcome {
    pub fn new(color: Color, before: Snapshot, after: Snapshot, sample: Result<Sample>) -> Self {
        let (scores, error) = match sample.and_then(Sample::finish) {
            Ok(scores) => (Some(scores), None),
            Err(error) => (None, Some(format!("{error:#}"))),
        };
        Self {
            color,
            before,
            after,
            scores,
            error,
        }
    }

    #[cfg(test)]
    pub fn verify_retirement(&self) -> Result<()> {
        ensure!(
            self.after.device_losses == self.before.device_losses,
            "Unexpected device loss"
        );
        ensure!(
            self.after.active_waits == 0,
            "GPU waits still active after cooldown"
        );
        ensure!(
            self.after.hdr_textures == self.before.hdr_textures,
            "HDR texture count did not recover"
        );
        Ok(())
    }

    pub fn summary(&self, scenario: Scenario) -> String {
        let name = self.color.label();
        let Some(s) = &self.scores else {
            return format!(
                "{name}\nMěření nedostupné · {}",
                self.error.as_deref().unwrap_or_default()
            );
        };
        let mib = |bytes: Option<u64>| {
            bytes.map_or_else(|| "—".into(), |n| format!("{:.0}", n as f64 / 1048576.))
        };
        let mut text = format!(
            "{name}  ·  {:.2} FPS  ·  {}–{} za sekundu\nVstup {} z {}  ·  dekódováno {}\nLatence P50 / P95   {:.2} / {:.2} ms\nInterval P99 / max.   {:.2} / {:.2} ms  ·  nad 25 ms   {}\nVRAM před / maximum / po   {} / {} / {} MiB",
            s.fps,
            s.min_fps,
            s.max_fps,
            s.submitted,
            scenario.seconds() * FPS,
            s.decoded,
            s.latency_p50_ms,
            s.latency_p95_ms,
            s.interval_p99_ms,
            s.interval_max_ms,
            s.gaps_over_25_ms,
            mib(self.before.used_bytes),
            mib(s.sampled_peak_bytes),
            mib(self.after.used_bytes)
        );
        if s.submitted < scenario.seconds() * FPS {
            let total = |f: fn(&Second) -> u32| s.seconds.iter().map(f).sum::<u32>();
            text.push_str(&format!(
                "\nVynecháno · časování {} · plná fronta {} · převod {} · kodér {} · změna režimu {}",
                total(|b| b.missed_deadline), total(|b| b.queue_full), total(|b| b.conversion_busy),
                total(|b| b.encoder_busy), total(|b| b.reconfigure),
            ));
        }
        if s.phases.iter().any(|p| p.image.local_raster) {
            text.push_str("\nVlastní obrázek · posun v měřítku 1:1");
        }
        let errors = s.phases.iter().filter_map(|p| p.image.hdr_luma_mae_nits);
        if let Some(worst) = errors.reduce(f64::max) {
            text.push_str(&format!(
                "\nLineární HDR · nejvyšší průměrná odchylka jasu {worst:.2} nitů · {} z {} vzorků",
                s.phases
                    .iter()
                    .filter(|p| p.image.hdr_luma_mae_nits.is_some())
                    .count(),
                s.phases.len()
            ));
        }
        if self.color == Color::Hdr10
            && !s.phases.is_empty()
            && s.phases.iter().all(|p| p.image.hdr_luma_mae_nits.is_none())
        {
            text.push_str("\nLineární výstup HDR nebyl pro měření k dispozici.");
        }
        if let [down, up] = s.resize_gaps_ms.as_slice() {
            text.push_str(&format!(
                "\nMezery při změně rozlišení · dolů {down:.1} ms · zpět {up:.1} ms"
            ));
        }
        if let Some(p) = &s.quality_sample {
            let psnr = p
                .psnr_db
                .map_or_else(|| "shoda".to_owned(), |db| format!("{db:.1} dB"));
            let view = if p.tone_mapped {
                "HDR převedené do SDR"
            } else {
                "SDR"
            };
            text.push_str(&format!("\nVzorek posledního snímku ({view}) · PSNR {psnr}\n{} pixelů · průměrná odchylka RGB {:.2} ze 255",p.pixels,p.mean_abs_rgb));
        } else if let Some(reason) = &s.quality_error {
            text.push_str(&format!("\nPorovnání obrazu není dostupné · {reason}"));
        }
        if let Some(worst) = s
            .phases
            .iter()
            .filter_map(|p| p.image.text_accuracy_percent)
            .reduce(f64::min)
        {
            text.push_str(&format!(
                "\nVzorky při změnách toku · {} z 5 · shoda pixelů textu nejméně {worst:.1} %",
                s.phases.len()
            ));
        }
        match scenario {
            Scenario::Load => text.push_str(&format!(
                "\nDalší převody GPU   {}",
                s.seconds.iter().map(|b| b.extra_conversions).sum::<u32>()
            )),
            Scenario::Pressure => {
                let limited = s
                    .seconds
                    .iter()
                    .filter(|b| b.simulated_pressure && b.encoder_limit == Some(1))
                    .count();
                text.push_str(&format!(
                    "\nModelový tlak  ·  limit jednoho snímku v {limited} z 6 vzorků"
                ));
            }
            Scenario::Switch => text.push_str(&format!(
                "\nZměny zadání u dekódovaných snímků   {} ze 4  ·  vytvořené kodéry   {}",
                s.decoded_transitions,
                self.after
                    .encoders_created
                    .saturating_sub(self.before.encoders_created)
            )),
            _ => {}
        }
        text
    }
}

#[derive(Serialize)]
pub(super) struct Report {
    codec: VideoCodec,
    version: &'static str,
    scenario: Scenario,
    target_fps: u32,
    warmup_seconds: u32,
    measurement_seconds_per_mode: u32,
    pub runs: Vec<Outcome>,
    pub status: &'static str,
}

impl Report {
    pub fn new(scenario: Scenario, codec: VideoCodec) -> Self {
        Self {
            codec,
            version: env!("CARGO_PKG_VERSION"),
            scenario,
            target_fps: FPS,
            warmup_seconds: WARMUP,
            measurement_seconds_per_mode: scenario.seconds(),
            runs: Vec::new(),
            status: "running",
        }
    }

    pub fn finish(&mut self, joined: bool, cancelled: bool) {
        self.status = if !joined {
            "failed"
        } else if cancelled {
            "cancelled"
        } else if self.runs.len() != super::modes(self.codec).len()
            || self.runs.iter().any(|r| r.error.is_some())
        {
            "failed"
        } else {
            "finished"
        };
    }

    pub fn summary(&self) -> String {
        let mut text = format!(
            "BitWave {}  ·  {} / DX12  ·  {}  ·  {} s na režim",
            self.version,
            self.codec.label(),
            self.scenario.title(),
            self.measurement_seconds_per_mode
        );
        for run in &self.runs {
            text.push_str("\n\n");
            text.push_str(&run.summary(self.scenario));
        }
        if self.status == "cancelled" {
            text.push_str("\n\nMěření zastaveno.");
        } else if self.status == "failed" {
            text.push_str("\n\nMěření skončilo chybou.");
        }
        text
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        ensure!(
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json")),
            "Vyber soubor s příponou .json."
        );
        let directory = path
            .parent()
            .context("Chybí složka pro uložení výsledků.")?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        let json = serde_json::to_vec_pretty(self)?;
        std::io::Write::write_all(file.as_file_mut(), &json)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
}

unsafe extern "C" {
    fn wr_identity_file(buf: *mut u16, len: u32, save: i32) -> i32;
}

pub(super) fn choose_destination() -> Option<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    // SAFETY: the JSON save dialog (mode 4) fills the caller's UTF-16 buffer
    // synchronously and confirms overwrite with the user.
    if unsafe { wr_identity_file(buffer.as_mut_ptr(), buffer.len() as u32, 4) } == 0 {
        return None;
    }
    let end = buffer.iter().position(|v| *v == 0)?;
    Some(OsString::from_wide(&buffer[..end]).into())
}
