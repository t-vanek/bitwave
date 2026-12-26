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

pub fn sources() -> Vec<Source> {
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

type Latest = Arc<Mutex<Option<(Pixels, &'static str)>>>;
type Pipe = (Latest, Arc<VideoControls>, thread::Thread);
struct Grabber {
    pipe: Pipe,
    last: Option<Instant>,
    filter: crate::av1::Filter,
    last_preview: Option<Instant>,
}
impl GraphicsCaptureApiHandler for Grabber {
    type Flags = Pipe;
    type Error = anyhow::Error;
    fn new(ctx: Context<Self::Flags>) -> Result<Self> {
        Ok(Self {
            pipe: ctx.flags,
            last: None,
            filter: Default::default(),
            last_preview: None,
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
        #[cfg(test)]
        self.pipe
            .1
            .metrics
            .trace
            .capture(now, frame.timestamp()?.Duration);
        // Leave headroom for compositor jitter. The encoder sets the exact cadence.
        let q = *self.pipe.1.quality.lock().unwrap();
        let period = q.period();
        if self
            .last
            .is_some_and(|t| now.duration_since(t) < period / 3)
            || frame.width() < 16
            || frame.height() < 16
        {
            return Ok(());
        }
        self.last = Some(now);
        let native = (frame.width(), frame.height());
        *self.pipe.1.native.lock().unwrap() = Some(native);
        let offer = Offer::new(native, q);
        ensure!(offer.valid(), "Zdroj je menší než 1080p nebo příliš velký.");
        let Some(Some(mode)) = self.pipe.1.metrics.video.negotiate(offer) else {
            return Ok(());
        };
        let q = mode.apply(q);
        let (w, h) = crate::video::fit(frame.width(), frame.height(), q.height);
        if w < 16 || h < 16 {
            return Ok(());
        }
        let resize = (w, h) != (frame.width(), frame.height());
        ensure!(h >= crate::video::MIN_HEIGHT, "Zdroj je menší než 1080p.");
        let preview = self.pipe.1.preview_enabled.load(Ordering::Relaxed)
            && self
                .last_preview
                .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(100));
        let (pixels, image) = self.filter.process(frame, w, h, preview, q.color)?;
        if self.pipe.1.stopped() {
            control.stop();
            return Ok(());
        }
        if let Some(pixels) = pixels {
            let scale = if resize { "DX12" } else { "DX12 · 1:1" };
            // One replaceable mailbox. Never queue stale unencoded desktop frames.
            *self.pipe.0.lock().unwrap() = Some((pixels, scale));
            #[cfg(test)]
            self.pipe.1.metrics.trace.mark("converted");
            self.pipe.2.unpark();
        } else {
            self.pipe.1.metrics.skip();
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
    cancel: Arc<AtomicBool>,
    absence: Mutex<AbsenceTimer>,
    pub native: Mutex<Option<(u32, u32)>>,
    pub preview: Mutex<Option<crate::av1::Surface>>,
    pub preview_enabled: AtomicBool,
    metrics: Arc<crate::metrics::Metrics>,
    quality: Mutex<Quality>,
}
impl VideoControls {
    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Acquire) || crate::net::media_blocked()
    }
    fn effective(&self) -> Quality {
        *self.quality.lock().unwrap()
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
    }
}
impl Share {
    pub fn set_absence_timeout(&self, minutes: u16) {
        self.video.absence.lock().unwrap().configure(minutes);
    }
    pub fn absence_expired(&self) -> bool {
        self.video.absence.lock().unwrap().expired
    }
    pub fn configure(&self, quality: Quality) {
        *self.video.quality.lock().unwrap() = quality;
    }
    pub fn start(
        tx: Sender<Input>,
        source: Source,
        sound: bool,
        quality: Quality,
        metrics: Arc<crate::metrics::Metrics>,
    ) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let (report, errors) = mpsc::channel();
        let video = Arc::new(VideoControls {
            cancel: cancel.clone(),
            absence: Mutex::default(),
            native: Mutex::new(None),
            metrics,
            preview: Mutex::new(None),
            preview_enabled: AtomicBool::new(true),
            quality: Mutex::new(quality),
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
        let slack = if period <= Duration::from_millis(17) {
            Duration::from_millis(4)
        } else {
            Duration::from_millis(2)
        };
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
    let mut encoder = Compressor::new(prefs.effective())?;
    let frames: Latest = Default::default();
    let send = (frames.clone(), prefs.clone(), thread::current());
    let control = source.target.start::<Grabber>(send)?;
    if sound && let Target::Window(window, pid) = source.target {
        let audio = tx.clone();
        let stopped = cancel.clone();
        thread::spawn(move || {
            if let Err(e) = crate::app_sound::record(window, pid, stopped.clone(), audio) {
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
    let mut negotiating = None;
    let mut awaiting_frame = None;
    let mut rate = crate::metrics::Rate::new(encoder.quality.kbps);
    let mut cached: Option<(std::rc::Rc<Pixels>, &'static str)> = None;
    let mut fresh = false;
    let mut repair = false;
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
            if paused && !suspended {
                ensure!(
                    source.target.valid(),
                    "Původní sdílené okno nebo monitor už není dostupné."
                );
            }
            paused = suspended;
            while let Some((packet, scale)) = encoder.poll(&prefs.metrics)? {
                if prefs.metrics.video.suspended() {
                    continue;
                }
                let bytes = packet.len();
                if bytes > 0
                    && !prefs.stopped()
                    && tx.try_send(Input::Screen(packet.into())).is_ok()
                {
                    prefs
                        .metrics
                        .frame(encoder.dimensions(), bytes, encoder.quality.kbps, scale);
                } else {
                    // A missing reference invalidates every packet queued behind it.
                    encoder.reset();
                    repair = true;
                    prefs.metrics.skip();
                }
            }
            encoder.arm()?;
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
            if prefs.metrics.video.suspended() {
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
                Some(None) => bail!(
                    "Nenalezen společný režim AV1 pro toto rozlišení. Ověř ovladače a podporu AV1."
                ),
                None => {
                    ensure!(
                        negotiating.get_or_insert(now).elapsed() < Duration::from_secs(8),
                        "Nepodařilo se dohodnout režim videa."
                    );
                    thread::park_timeout(Duration::from_millis(5));
                    continue;
                }
            };
            let mut quality = mode.apply(requested);
            if quality.adaptive {
                quality.kbps = rate.update(quality.kbps, prefs.metrics.snapshot(), Instant::now());
            } else if encoder.quality.adaptive {
                rate = crate::metrics::Rate::new(quality.kbps);
            }
            let changed = quality != encoder.quality;
            repair |= prefs.metrics.video.take_key();
            // Windows can stop producing frames on a static desktop. Send a new
            // keyframe every second so newly joined viewers can see it too.
            if let Some((pixels, scale)) = frames.lock().unwrap().take() {
                cached = Some((std::rc::Rc::new(pixels), scale));
                fresh = true;
            }
            let key = repair
                || changed
                || (now.duration_since(last_key) >= Duration::from_secs(1)
                    && (fresh || cadence.idle(now, quality.period())));
            if !fresh && !key {
                thread::park_timeout(Duration::from_millis(12));
                continue;
            }
            let Some((raw, scale)) = &cached else {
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
            if let Some((w, h)) = *prefs.native.lock().unwrap()
                && crate::video::fit(w, h, quality.height) != (raw.width, raw.height)
            {
                cached = None;
                fresh = false;
                continue;
            }
            awaiting_frame = None;
            if changed {
                encoder = Compressor::new(quality)?;
            }
            let now = Instant::now();
            let period = quality.period();
            if !encoder.submit(raw.clone(), key, scale)? {
                // Preserve a format change or repair across a busy GPU.
                repair |= key;
                thread::park_timeout(Duration::from_millis(10));
                continue;
            }
            #[cfg(test)]
            prefs
                .metrics
                .trace
                .mark(if fresh { "fresh" } else { "repeat" });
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
    fn absence_timeout_requires_continuous_absence_and_stays_expired() {
        let start = Instant::now();
        for minutes in [1, 5, 15] {
            let mut timer = AbsenceTimer::default();
            timer.configure(minutes);
            let limit = Duration::from_secs(u64::from(minutes) * 60);
            assert!(!timer.update(true, start));
            assert!(!timer.update(true, start + limit - Duration::from_millis(1)));
            assert!(!timer.update(false, start + limit));
            let next = start + limit * 2;
            assert!(!timer.update(true, next));
            assert!(!timer.update(true, next + limit - Duration::from_millis(1)));
            timer.configure(minutes);
            assert!(timer.update(true, next + limit));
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
