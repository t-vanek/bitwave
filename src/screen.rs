use crate::video::negotiation::Offer;
use crate::{
    av1::Pixels,
    net::Input,
    video::{Compressor, Quality},
};
use anyhow::{Result, bail, ensure};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::Sender;
use windows_capture::{
    capture::{CaptureControl, Context, GraphicsCaptureApiHandler},
    frame::Frame,
    graphics_capture_api::InternalCaptureControl,
    monitor::Monitor,
    settings::*,
    window::Window,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    Unavailable,
    Display(Monitor),
    Window(Window, u32),
}
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub title: String,
    pub target: Target,
}
impl Target {
    pub fn is_window(self) -> bool {
        matches!(self, Self::Window(..))
    }
    pub fn minimized(self) -> bool {
        let Self::Window(window, _) = self else {
            return false;
        };
        // SAFETY: IsIconic only queries the HWND. WGC still owns the capture item.
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsIconic(window.as_raw_hwnd()) != 0 }
    }
    pub fn valid(self) -> bool {
        match self {
            Self::Window(window, pid) => {
                window.is_valid()
                    && window.process_id().ok() == Some(pid)
                    && pid != std::process::id()
            }
            Self::Display(monitor) => {
                Monitor::enumerate().is_ok_and(|list| list.contains(&monitor))
            }
            Self::Unavailable => false,
        }
    }

    pub fn start<H>(self, flags: H::Flags) -> Result<CaptureControl<H, anyhow::Error>>
    where
        H: GraphicsCaptureApiHandler<Error = anyhow::Error> + Send + 'static,
        H::Flags: Send + 'static,
    {
        ensure!(
            self.valid(),
            "Vybraná obrazovka nebo okno už není dostupné."
        );
        match self {
            Self::Window(window, _) => H::start_free_threaded(settings(window, flags)),
            Self::Display(monitor) => H::start_free_threaded(settings(monitor, flags)),
            Self::Unavailable => bail!("Nejdřív vyber zdroj obrazu."),
        }
        .map_err(|e| anyhow::anyhow!("Snímání nelze spustit: {e:?}"))
    }
}

pub fn monitors() -> Vec<Source> {
    let primary = Monitor::primary().ok();
    let mut monitors = Monitor::enumerate().unwrap_or_default();
    if let Some(main) = primary
        && !monitors.contains(&main)
    {
        monitors.push(main);
    }
    monitors.sort_by_key(|m| Some(*m) != primary);
    let mut list = Vec::new();
    for (i, monitor) in monitors.into_iter().enumerate() {
        let index = monitor.index().unwrap_or(i + 1);
        let name = if Some(monitor) == primary {
            "Hlavní monitor".to_owned()
        } else {
            format!("Monitor {index}")
        };
        let title = match (monitor.width(), monitor.height()) {
            (Ok(w), Ok(h)) => format!("{name} · {w} × {h}"),
            _ => name,
        };
        list.push(Source {
            title,
            target: Target::Display(monitor),
        });
    }
    list
}

pub fn sources() -> Vec<Source> {
    let mut list = monitors();
    for window in Window::enumerate().unwrap_or_default() {
        if let (Ok(pid), Ok(title)) = (window.process_id(), window.title())
            && !title.trim().is_empty()
            && Target::Window(window, pid).valid()
        {
            list.push(Source {
                title,
                target: Target::Window(window, pid),
            });
        }
    }
    list
}

use crate::metrics::{Profile, Stage, priority, profile};
use crate::video::adapt::Adaptation;

type CapturePair<T> = (T, Option<T>, &'static str);
type Latest = Arc<Mutex<Option<CapturePair<Pixels>>>>;
type Pipe = (Latest, Arc<VideoControls>, thread::Thread);
struct Grabber {
    pipe: Pipe,
    target: Target,
    last: Option<Instant>,
    filter: crate::av1::Filter,
    economy_filter: Option<crate::av1::Filter>,
    last_preview: Option<Instant>,
    adaptation: Adaptation,
}
impl GraphicsCaptureApiHandler for Grabber {
    type Flags = (Pipe, Target);
    type Error = anyhow::Error;
    fn new(ctx: Context<Self::Flags>) -> Result<Self> {
        Ok(Self {
            pipe: ctx.flags.0,
            target: ctx.flags.1,
            last: None,
            filter: Default::default(),
            economy_filter: None,
            last_preview: None,
            adaptation: Adaptation::default(),
        })
    }
    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        control: InternalCaptureControl,
    ) -> Result<()> {
        if self.pipe.1.stopped() {
            control.stop();
            return Ok(());
        }
        let now = Instant::now();
        let captured = crate::metrics::clock::micros();
        self.pipe
            .1
            .metrics
            .capture(now, frame.timestamp()?.Duration);
        // Leave headroom for compositor jitter. The encoder sets the exact cadence.
        let q = self.pipe.1.effective();
        let target = self.target;
        if target.minimized() {
            return Ok(());
        }
        let native = (frame.width(), frame.height());
        // A static window may only emit one frame at its final size.
        let resized = self.pipe.1.native.lock().unwrap().replace(native) != Some(native);
        if !resized
            && self
                .last
                .is_some_and(|t| now.duration_since(t) < q.period() / 3)
        {
            return Ok(());
        }
        self.last = Some(now);
        let base = match Offer::for_source(native, q, target.is_window()) {
            Ok(offer) => offer,
            Err(_) if target.is_window() => return Ok(()),
            Err(reason) => bail!(reason),
        };
        let metrics = &self.pipe.1.metrics;
        let pressure = crate::av1::memory_pressure();
        let counters = metrics.snapshot();
        let offer = self.adaptation.update_projected(
            now,
            base,
            (metrics.video.applied().flatten(), |candidate| {
                metrics.video.forecast(candidate)
            }),
            priority(),
            counters,
            pressure,
        );
        let note = self.adaptation.note();
        let busy = self.adaptation.gpu_limited();
        let recovering = self.adaptation.gpu_recovering();
        if counters.gpu_limited != busy
            || counters.gpu_recovering != recovering
            || counters.format_note != note
        {
            metrics.format_status(busy, recovering, note);
        }
        let mut agreed = metrics.video.negotiate(offer);
        if offer != base && agreed == Some(None) {
            // A GPU may support the original 4K mode but not an intermediate
            // padded size or lower rate. Retry the user's original ceiling.
            self.adaptation = Adaptation::default();
            agreed = metrics.video.negotiate(base);
        }
        let Some(Some(mode)) = agreed else {
            return Ok(());
        };
        let q = mode.apply(q);
        let (w, h) = mode.dimensions();
        let resize = (w, h) != native;
        let preview = self.pipe.1.preview_enabled.load(Ordering::Relaxed)
            && self.last_preview.is_none_or(|t| {
                now.saturating_duration_since(t)
                    >= self.adaptation.preview_period(profile(), pressure)
            });
        let (pixels, image) =
            self.filter
                .process(frame, w, h, preview, q.color, q.effects.picture as u32)?;
        if self.pipe.1.stopped() {
            control.stop();
            return Ok(());
        }
        if let Some(mut pixels) = pixels {
            pixels.captured = Some(captured);
            let scale = if resize { "DX12" } else { "DX12 · 1:1" };
            // The optional second conversion reads the same WGC picture.
            // Only use a size and colour confirmed by the current survey.
            let economy = Offer {
                height: 1080,
                ..mode
            };
            let small = if h > 1080
                && (metrics.video.economy() > 0
                    || metrics.video.encoding_economy.load(Ordering::Relaxed))
                && !pressure
                && !busy
                && q.mode() != crate::metrics::RateMode::Manual
                && metrics.video.forecast(economy) == Some(economy)
            {
                let (ew, eh) = economy.dimensions();
                self.economy_filter
                    .get_or_insert_with(Default::default)
                    .process(frame, ew, eh, false, q.color, q.effects.picture as u32)
                    .ok()
                    .and_then(|p| p.0)
            } else {
                self.economy_filter = None;
                None
            };
            // One replaceable mailbox. Never queue stale unencoded desktop frames.
            let replaced = self.pipe.0.lock().unwrap().replace((pixels, small, scale));
            if replaced.is_some() {
                self.pipe.1.metrics.stage(Stage::Replaced);
            }
            self.pipe.1.metrics.stage(Stage::Converted);
            self.pipe.2.unpark();
        } else {
            self.pipe.1.metrics.stage(Stage::CaptureBusy);
            self.pipe.1.metrics.gpu_skip();
        }
        // A slow local preview must never hold up the capture or the encoder.
        if let Some(image) = image {
            self.last_preview = Some(now);
            if let Ok(mut preview) = self.pipe.1.preview.try_lock() {
                *preview = Some(image);
            }
        }
        Ok(())
    }
}

fn settings<T: TryInto<GraphicsCaptureItemType>, F>(item: T, tx: F) -> Settings<F, T> {
    Settings::new(
        item,
        CursorCaptureSettings::Default,
        DrawBorderSettings::Default,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Default,
        DirtyRegionSettings::Default,
        ColorFormat::Rgba16F,
        tx,
    )
}

#[derive(Default)]
struct AbsenceTimer {
    timeout: Option<Duration>,
    since: Option<Instant>,
    expired: bool,
}

impl AbsenceTimer {
    fn configure(&mut self, minutes: u16) {
        self.timeout = match minutes {
            1 | 5 | 15 => Some(Duration::from_secs(u64::from(minutes) * 60)),
            _ => None,
        };
        if self.timeout.is_none() {
            self.since = None;
        }
    }

    fn remaining(&self, now: Instant) -> Option<Duration> {
        Some(self.timeout?.saturating_sub(now.saturating_duration_since(self.since?)))
    }

    fn update(&mut self, suspended: bool, now: Instant) -> bool {
        if !suspended {
            self.since = None;
        } else if let Some(timeout) = self.timeout {
            let since = *self.since.get_or_insert(now);
            // Once capture ends, a late return must not hide the reason from the UI.
            self.expired |= now.saturating_duration_since(since) >= timeout;
        }
        self.expired
    }
}

pub struct VideoControls {
    recording: Mutex<Option<crate::av1::recording::Grant>>,
    cancel: Arc<AtomicBool>,
    absence: Mutex<AbsenceTimer>,
    pub native: Mutex<Option<(u32, u32)>>,
    pub preview: Mutex<Option<crate::av1::Surface>>,
    pub preview_enabled: AtomicBool,
    metrics: Arc<crate::metrics::Metrics>,
    quality: Mutex<(Quality, crate::display::Limits)>,
}
impl VideoControls {
    pub fn recording(&self) -> Option<crate::av1::recording::Grant> {
        self.recording.lock().unwrap().clone()
    }

    pub fn set_recording(&self, grant: Option<crate::av1::recording::Grant>) {
        *self.recording.lock().unwrap() = grant;
    }

    pub fn window_pause(&self, target: Target) -> Option<&'static str> {
        if !target.is_window() {
            return None;
        }
        if target.minimized() {
            return Some("Obraz pozastaven · obnov okno");
        }
        let native = (*self.native.lock().unwrap())?;
        let requested = self.effective();
        let offer = match Offer::for_source(native, requested, true) {
            Ok(offer) => offer,
            Err(reason) => return Some(reason),
        };
        if self.metrics.video.applied() == Some(None) && self.metrics.video.desired() == Some(offer)
        {
            return Some(if native.1 < crate::video::MIN_HEIGHT {
                "Bez společného režimu videa · zvětši okno nebo aktualizujte BitWave"
            } else {
                "Bez společného režimu videa · změň velikost okna nebo kvalitu"
            });
        }
        None
    }
    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Acquire) || crate::net::media_blocked()
    }
    pub(crate) fn record_audio(&self, packet: &[u8], at: u64) {
        if !self.stopped() && !self.metrics.video.suspended() && let Some(grant) = self.recording() {
            grant.0.audio(packet, at);
        }
    }
    pub(crate) fn effective(&self) -> Quality {
        let (preferred, limits) = *self.quality.lock().unwrap();
        limits.apply(preferred)
    }
}
pub struct Share {
    worker: thread::Thread,
    pub errors: mpsc::Receiver<String>,
    pub video: Arc<VideoControls>,
}
impl Drop for Share {
    fn drop(&mut self) {
        self.video.cancel.store(true, Ordering::Release);
        self.worker.unpark();
        if let Some(grant) = self.video.recording() {
            grant.0.finish();
        }
    }
}
impl Share {
    pub fn set_absence_timeout(&self, minutes: u16) {
        self.video.absence.lock().unwrap().configure(minutes);
    }
    pub fn absence_remaining(&self) -> Option<Duration> {
        self.video.absence.lock().unwrap().remaining(Instant::now())
    }
    pub fn absence_expired(&self) -> bool {
        self.video.absence.lock().unwrap().expired
    }
    pub fn configure(&self, quality: Quality) {
        self.video.quality.lock().unwrap().0 = quality;
    }
    pub fn start(
        tx: Sender<Input>,
        source: Source,
        sound: bool,
        quality: Quality,
        metrics: Arc<crate::metrics::Metrics>,
        grant: Option<crate::av1::recording::Grant>,
    ) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let (report, errors) = mpsc::channel();
        let video = Arc::new(VideoControls {
            recording: Mutex::new(grant),
            cancel: cancel.clone(),
            absence: Mutex::default(),
            native: Mutex::new(None),
            metrics,
            preview: Mutex::new(None),
            preview_enabled: AtomicBool::new(false),
            quality: Mutex::new((quality, Default::default())),
        });
        let prefs = video.clone();
        let worker = thread::spawn(move || {
            let result = capture(tx, source, sound, cancel.clone(), report.clone(), prefs);
            cancel.store(true, Ordering::Release);
            if let Err(e) = result {
                let _ = report.send(format!("{e:#}"));
            }
        });
        Self {
            worker: worker.thread().clone(),
            errors,
            video,
        }
    }
}
// A WGC frame can arrive just before the ideal deadline. Let the callback
// wake us a little early, without advancing the clock by that amount each time.
struct Cadence {
    next: Instant,
    last: Option<Instant>,
}

impl Cadence {
    fn new(now: Instant) -> Self {
        Self {
            next: now,
            last: None,
        }
    }

    fn delay(&self, now: Instant, period: Duration, fresh: bool) -> Duration {
        let until = self.next.saturating_duration_since(now);
        // A callback slightly ahead of schedule after a late compositor frame
        // should not depend on the resolution of a short OS sleep. Keep the
        // absolute clock and minimum spacing so fast sources cannot run away.
        let slack = Self::slack(profile(), period);
        if fresh
            && until <= slack
            && self
                .last
                .is_none_or(|t| now.duration_since(t) >= period * 2 / 3)
        {
            Duration::ZERO
        } else {
            until
        }
    }

    fn slack(profile: Profile, period: Duration) -> Duration {
        let micros = match profile {
            Profile::Gaming => 5_000,
            Profile::Desktop => 3_000,
            Profile::Cinema => 1_500,
            Profile::Economy => 1_000,
            Profile::Auto if period <= Duration::from_millis(17) => 4_000,
            Profile::Auto => 2_000,
        };
        Duration::from_micros(micros).min(period / 3)
    }

    fn submitted(&mut self, now: Instant, period: Duration, changed: bool) {
        self.last = Some(now);
        self.next = if changed || now.saturating_duration_since(self.next) >= period {
            now + period
        } else {
            (self.next + period).max(now + period * 2 / 3)
        };
    }

    // Only a genuinely idle desktop needs a repeated periodic keyframe.
    // Explicit recovery requests and format changes still go through immediately.
    fn idle(&self, now: Instant, period: Duration) -> bool {
        self.last
            .is_none_or(|t| now.duration_since(t) >= period * 2)
    }
}

#[derive(Default)]
struct CodecRecovery {
    codec: Option<crate::video::VideoCodec>,
    last: Option<Instant>,
    previous: Option<Instant>,
}

impl CodecRecovery {
    fn allow(&mut self, now: Instant) -> bool {
        if self
            .previous
            .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(10))
        {
            return false;
        }
        self.previous = self.last.replace(now);
        true
    }

    fn restart(
        &mut self,
        encoder: &mut Compressor,
        metrics: &crate::metrics::Metrics,
        error: anyhow::Error,
    ) -> Result<()> {
        metrics.video_error();
        metrics.gpu_skip();
        if self.codec != Some(encoder.quality.codec) {
            *self = Self {
                codec: Some(encoder.quality.codec),
                ..Default::default()
            };
        }
        if !self.allow(Instant::now()) {
            if !crate::av1::device_lost() && metrics.video.fallback_to_av1(encoder.quality) {
                encoder.reset();
                return Ok(());
            }
            return Err(error);
        }
        // Retire the entire failed reference chain. The next submission
        // creates a new native encoder and starts with an independent frame.
        encoder.reset();
        thread::park_timeout(Duration::from_millis(40));
        Ok(())
    }
}

fn capture(
    tx: Sender<Input>,
    source: Source,
    sound: bool,
    cancel: Arc<AtomicBool>,
    report: mpsc::Sender<String>,
    prefs: Arc<VideoControls>,
) -> Result<()> {
    if prefs.stopped() {
        return Ok(());
    }
    // Even in the tray, follow the selected display or the window's current
    // monitor. No driver queries on the frame path. Dropping the sender on
    // any exit wakes the watcher immediately.
    let target = source.target;
    let read = move || crate::display::Display::read(target, false).map(|d| d.limits);
    prefs.quality.lock().unwrap().1 = read().unwrap_or_default();
    let (_watch, done) = mpsc::channel::<()>();
    let controls = Arc::downgrade(&prefs);
    let _ = thread::Builder::new()
        .name("display-watch".into())
        .spawn(move || {
            while let Err(mpsc::RecvTimeoutError::Timeout) =
                done.recv_timeout(Duration::from_secs(2))
            {
                let Some(video) = controls.upgrade() else {
                    break;
                };
                if video.stopped() {
                    break;
                }
                if let Some(limits) = read() {
                    video.quality.lock().unwrap().1 = limits;
                }
            }
        });
    let mut encoder = Compressor::new(prefs.effective())?;
    let mut ladder = crate::video::ladder::Ladder::default();
    let frames: Latest = Default::default();
    let send = (frames.clone(), prefs.clone(), thread::current());
    let control = source.target.start::<Grabber>((send, source.target))?;
    if sound && let Target::Window(window, pid) = source.target {
        let audio = tx.clone();
        let controls = prefs.clone();
        let stopped = cancel.clone();
        thread::spawn(move || {
            if let Err(e) = crate::app_sound::record(window, pid, stopped.clone(), audio, &controls)
            {
                stopped.store(true, Ordering::Release);
                let _ = report.send(format!(
                    "Zvuk aplikace není dostupný. Zkus sdílet bez zvuku. {e}"
                ));
            }
        });
    }
    let mut last_key = Instant::now();
    let mut cadence = Cadence::new(last_key);
    let mut paused = false;
    let mut last_stamped = None;
    let mut negotiating = None;
    let mut awaiting_frame = None;
    let mut rate = crate::metrics::Rate::default();
    let mut cached: Option<CapturePair<std::rc::Rc<Pixels>>> = None;
    let mut fresh = false;
    let mut repair = false;
    let mut recovery = CodecRecovery::default();
    let mut timer = None;
    let result = (|| -> Result<()> {
        while !prefs.stopped() && !tx.is_closed() {
            if control.is_finished() {
                bail!("Sdílené okno bylo zavřeno nebo snímání skončilo.");
            }
            // This worker runs even in the tray, with a static desktop or full GPU queue.
            // The same cancellation flag stops WGC and process audio.
            let suspended = prefs.metrics.video.suspended();
            if (suspended || paused)
                && prefs
                    .absence
                    .lock()
                    .unwrap()
                    .update(suspended, Instant::now())
            {
                cancel.store(true, Ordering::Release);
                break;
            }
            // A minimized or transiently unsupported window pauses video only.
            // Network absence and its timeout are independent of window size.
            let window_paused = prefs.window_pause(source.target).is_some();
            if paused && !suspended && !window_paused {
                ensure!(
                    source.target.valid(),
                    "Původní sdílené okno nebo monitor už není dostupné."
                );
            }
            paused = suspended || window_paused;
            if paused {
                timer = None;
            } else {
                timer.get_or_insert_with(crate::video::VideoTimer::start);
            }
            loop {
                if ladder.pending() {
                    break;
                }
                let (mut packet, scale) = match encoder.poll(&prefs.metrics) {
                    Ok(Some(packet)) => packet,
                    Ok(None) => break,
                    Err(error) => {
                        ladder.reset();
                        recovery.restart(&mut encoder, &prefs.metrics, error)?;
                        repair = true;
                        break;
                    }
                };
                let mut companion = ladder.take(&packet);
                if window_paused || prefs.metrics.video.suspended() {
                    continue;
                }
                if let Some(grant) = prefs.recording() {
                    grant.0.video(&packet, encoder.quality.fps, crate::metrics::clock::micros());
                }
                if let Some(t) = encoder.last_capture
                    && last_stamped != Some(t)
                    && crate::metrics::clock::micros().saturating_sub(t) < 500_000
                    && packet.len() <= crate::net::MAX_FRAME - 8
                    && companion
                        .as_ref()
                        .is_none_or(|f| f.len() <= crate::net::MAX_FRAME - 8)
                {
                    crate::video::stamp(&mut packet, t);
                    last_stamped = Some(t);
                    if let Some(low) = &mut companion {
                        crate::video::stamp(low, t);
                    }
                }
                let bytes = packet.len();
                if bytes > 0
                    && !prefs.stopped()
                    && tx
                        .try_send(match companion {
                            Some(low) => Input::ScreenPair(packet.into(), low.into()),
                            None => Input::Screen(packet.into()),
                        })
                        .is_ok()
                {
                    prefs
                        .metrics
                        .frame(encoder.dimensions(), bytes, encoder.quality.kbps, scale);
                } else {
                    // A missing reference invalidates every packet queued behind it.
                    ladder.reset();
                    encoder.reset();
                    repair = true;
                    if bytes > 0 {
                        prefs.metrics.stage(Stage::InputDrop);
                    }
                    prefs.metrics.skip();
                }
            }
            if let Err(error) = encoder.arm() {
                ladder.reset();
                recovery.restart(&mut encoder, &prefs.metrics, error)?;
                repair = true;
                continue;
            }
            let now = Instant::now();
            if encoder.full() {
                thread::park_timeout(Duration::from_millis(20));
                continue;
            }
            if now < cadence.next {
                let ready = fresh || frames.lock().unwrap().is_some();
                let delay = cadence.delay(now, encoder.quality.period(), ready);
                if !delay.is_zero() {
                    thread::park_timeout(delay);
                    continue;
                }
            }
            // Until the absence limit, keep the WGC source and its latest
            // surface without encoding or running the frame-startup deadline.
            if window_paused || prefs.metrics.video.suspended() {
                paused = true;
                negotiating = None;
                awaiting_frame = None;
                repair = true;
                thread::park_timeout(Duration::from_millis(40));
                continue;
            }
            let requested = prefs.effective();
            let mode = match prefs.metrics.video.applied() {
                Some(Some(mode)) => {
                    negotiating = None;
                    mode
                }
                Some(None)
                    if !source.target.is_window()
                        && prefs
                            .metrics
                            .video
                            .desired()
                            .is_none_or(|offer| offer == Offer::new(offer.native, requested))
                        && prefs.metrics.video.applied() == Some(None) =>
                {
                    bail!(
                        "Pro toto rozlišení se nepodařilo najít společný režim videa. Zkus jiný kodek nebo nižší rozlišení."
                    )
                }
                Some(None) | None => {
                    ensure!(
                        negotiating.get_or_insert(now).elapsed() < Duration::from_secs(8),
                        "Nepodařilo se dohodnout režim videa."
                    );
                    thread::park_timeout(Duration::from_millis(5));
                    continue;
                }
            };
            let mut quality = mode.apply(requested);
            let counters = prefs.metrics.snapshot();
            let status = rate.update(requested, mode, counters, Instant::now());
            quality.kbps = status.target;
            if counters.rate != status {
                prefs.metrics.rate_status(status);
            }
            if status.mode != crate::metrics::RateMode::Manual && prefs.metrics.video.paced() {
                thread::park_timeout(Duration::from_millis(5));
                continue;
            }
            encoder.limit_refresh(status, counters.link);
            let changed = encoder.format_changed(quality);
            repair |= prefs.metrics.video.take_key();
            // Windows can stop producing frames on a static desktop. Send a new
            // keyframe every second so newly joined viewers can see it too.
            if let Some((pixels, small, scale)) = frames.lock().unwrap().take() {
                if fresh {
                    prefs.metrics.stage(Stage::Replaced);
                }
                cached = Some((std::rc::Rc::new(pixels), small.map(std::rc::Rc::new), scale));
                fresh = true;
            }
            let key = repair
                || prefs.recording().is_some_and(|grant| grant.0.take_key())
                || changed
                || (now.duration_since(last_key) >= Duration::from_secs(1)
                    && (fresh || cadence.idle(now, quality.period())));
            if !fresh && !key {
                thread::park_timeout(Duration::from_millis(12));
                continue;
            }
            let Some((raw, small, scale)) = &cached else {
                ensure!(
                    awaiting_frame.get_or_insert(now).elapsed() < Duration::from_secs(6),
                    "Okno neposkytuje obraz. Zkus ho obnovit z minimalizace."
                );
                thread::park_timeout(Duration::from_millis(12));
                continue;
            };
            if raw.color != quality.color {
                cached = None;
                fresh = false;
                continue;
            }
            if mode.dimensions() != (raw.width, raw.height)
                || *prefs.native.lock().unwrap() != Some(mode.native)
            {
                cached = None;
                fresh = false;
                continue;
            }
            awaiting_frame = None;
            if !encoder.reconfigure(quality)? {
                repair = true;
                thread::park_timeout(Duration::from_millis(10));
                continue;
            }
            let now = Instant::now();
            let period = quality.period();
            let submitted = match encoder.submit(raw.clone(), key, scale) {
                Ok(submitted) => submitted,
                Err(error) => {
                    ladder.reset();
                    recovery.restart(&mut encoder, &prefs.metrics, error)?;
                    repair = true;
                    continue;
                }
            };
            if !submitted {
                // Preserve a format change or repair across a busy GPU.
                repair |= key;
                thread::park_timeout(Duration::from_millis(10));
                continue;
            }
            // The scaling pass remains enabled through the last delta
            // even if the request expires midway through the GOP.
            let secondary = if raw.height <= 1080 {
                Some(raw.clone())
            } else {
                small.clone()
            };
            ladder.submit(
                secondary,
                quality,
                encoder.submitted_key(),
                prefs.metrics.video.economy(),
            );
            prefs
                .metrics
                .video
                .encoding_economy
                .store(ladder.active(), Ordering::Relaxed);
            prefs
                .metrics
                .stage(if fresh { Stage::Fresh } else { Stage::Repeat });
            repair = false;
            fresh = false;
            if encoder.submitted_key() {
                last_key = now;
            }
            cadence.submitted(now, period, changed);
        }
        Ok(())
    })();
    cancel.store(true, Ordering::Release);
    if control.is_finished() {
        if let Err(e) = control.wait() {
            bail!("Snímání skončilo. {e:?}");
        }
    } else {
        let _ = control.stop();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_trade_early_admission_for_even_frame_spacing() {
        let period = Quality::default().period();
        assert!(Cadence::slack(Profile::Gaming, period) > Cadence::slack(Profile::Auto, period));
        assert!(Cadence::slack(Profile::Cinema, period) < Cadence::slack(Profile::Desktop, period));
        assert!(Cadence::slack(Profile::Economy, period) < Cadence::slack(Profile::Auto, period));
    }

    #[test]
    fn persistent_encoder_failure_is_not_retried_forever() {
        let mut recovery = CodecRecovery::default();
        let start = Instant::now();
        assert!(recovery.allow(start));
        assert!(recovery.allow(start + Duration::from_secs(2)));
        assert!(!recovery.allow(start + Duration::from_secs(9)));
        assert!(recovery.allow(start + Duration::from_secs(10)));
        assert!(!recovery.allow(start + Duration::from_secs(11)));
        assert!(recovery.allow(start + Duration::from_secs(12)));
    }

    #[test]
    fn absence_timeout_requires_continuous_absence_and_stays_expired() {
        let start = Instant::now();
        for minutes in [1, 5, 15] {
            let mut timer = AbsenceTimer::default();
            timer.configure(minutes);
            let limit = Duration::from_secs(u64::from(minutes) * 60);
            assert_eq!(timer.remaining(start), None);
            assert!(!timer.update(true, start));
            assert_eq!(timer.remaining(start + Duration::from_secs(2)), Some(limit - Duration::from_secs(2)));
            assert!(!timer.update(true, start + limit - Duration::from_millis(1)));
            assert!(!timer.update(false, start + limit));
            assert_eq!(timer.remaining(start + limit), None);
            let next = start + limit * 2;
            assert!(!timer.update(true, next));
            assert!(!timer.update(true, next + limit - Duration::from_millis(1)));
            timer.configure(minutes);
            assert!(timer.update(true, next + limit));
            assert_eq!(timer.remaining(next + limit), Some(Duration::ZERO));
            timer.configure(0);
            assert!(timer.update(false, next + limit * 2));
        }
    }

    #[test]
    fn disabling_absence_timeout_clears_the_running_countdown() {
        let start = Instant::now();
        let mut timer = AbsenceTimer::default();
        timer.configure(1);
        assert!(!timer.update(true, start));
        timer.configure(0);
        let later = start + Duration::from_secs(3600);
        assert!(!timer.update(true, later));
        timer.configure(1);
        assert!(!timer.update(true, later));
        assert!(timer.update(true, later + Duration::from_secs(60)));
    }

    #[test]
    fn early_wgc_arrivals_do_not_drift_or_force_a_timer_wakeup() {
        let start = Instant::now();
        let period = Quality::default().period();
        let mut clock = Cadence::new(start);
        clock.submitted(start, period, false);
        for n in 1..=1800 {
            let ideal = start + period * n;
            let arrival = if n % 2 == 0 {
                ideal + Duration::from_millis(1)
            } else {
                ideal - Duration::from_millis(1)
            };
            assert!(clock.delay(arrival, period, true).is_zero());
            clock.submitted(arrival, period, false);
            assert_eq!(clock.next, ideal + period);
        }
    }

    #[test]
    fn delayed_first_capture_does_not_force_subsequent_frames_to_sleep() {
        let start = Instant::now();
        let period = Quality::default().period();
        let late = Duration::from_micros(3500);
        let mut clock = Cadence::new(start + late);
        clock.submitted(start + late, period, false);
        for n in 1..=1800 {
            let at = start + period * n;
            assert_eq!(clock.delay(at, period, true), Duration::ZERO);
            assert!(!clock.delay(at, period, false).is_zero());
            clock.submitted(at, period, false);
            assert_eq!(clock.next, at + period + late);
        }
    }

    #[test]
    fn no_burst_on_backlog_resume_or_rate_change() {
        let start = Instant::now();
        let p = Quality::default().period();
        let mut clock = Cadence::new(start);
        clock.submitted(start, p, false);
        assert!(clock.delay(start + p / 2, p, true) >= p / 2);
        let late = start + p + p * 3 / 4;
        clock.submitted(late, p, false);
        assert!(!clock.delay(late + p / 3, p, true).is_zero());
        let resume = late + Duration::from_secs(8);
        clock.submitted(resume, p, false);
        assert_eq!(clock.next, resume + p);
        let slow = Duration::from_secs_f64(1. / 24.);
        clock.submitted(resume + p, slow, true);
        assert_eq!(clock.next, resume + p + slow);
    }

    #[test]
    fn fast_sources_respect_the_configured_budget() {
        let start = Instant::now();
        for fps in crate::video::RATES {
            let period = Quality {
                fps,
                ..Quality::default()
            }
            .period();
            let mut cadence = Cadence::new(start);
            let mut submitted = 0;
            for k in 0..1440 {
                let t = start + Duration::from_secs_f64(k as f64 / 144.);
                if cadence.delay(t, period, true).is_zero() {
                    cadence.submitted(t, period, false);
                    submitted += 1;
                }
            }
            assert_eq!(submitted, fps * 10);
        }
    }

    #[test]
    fn static_refresh_waits_for_missing_input() {
        let start = Instant::now();
        let p = Quality::default().period();
        let mut clock = Cadence::new(start);
        clock.submitted(start, p, false);
        assert!(
            !clock
                .delay(start + p - Duration::from_millis(1), p, false)
                .is_zero()
        );
        assert!(!clock.idle(start + p + Duration::from_millis(1), p));
        assert!(clock.idle(start + Duration::from_secs(1), p));
    }
}
