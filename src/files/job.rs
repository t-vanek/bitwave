//! A transfer has one UI owner and one worker. Neither progress nor cancellation
//! depends on the chat queue being drained or the room being in the foreground.
use super::*;
mod meter;
mod panel;
use crate::net::{Input, Session};
use meter::Meter;
use std::{
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering},
    },
    time::Duration,
};

pub(crate) enum Request {
    Upload {
        path: PathBuf,
        caption: String,
        reply: Option<Hash>,
        size: u64,
        lifetime: Lifetime,
    },
    Download {
        id: Hash,
        path: PathBuf,
        expected: Meta,
    },
}

type Outcome = std::result::Result<String, String>;

// Retry is opt-in. Never infer it from localized text or blanket I/O errors.
#[derive(Debug)]
struct Unavailable(String);

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

const RUNNING: u8 = 0;
const PAUSING: u8 = 1;
const PAUSED: u8 = 2;
const FINISHING: u8 = 3;

#[derive(Default)]
struct State {
    phase: AtomicU8,
    checking_prefix: AtomicBool,
    meter: Mutex<Meter>,
    wake: Condvar,
    cancel: AtomicBool,
    retryable: AtomicBool,
    bytes: AtomicU64,
    sources: AtomicUsize,
    #[cfg(test)]
    peak_sources: AtomicUsize,
    #[cfg(test)]
    hold: AtomicU64,
    #[cfg(test)]
    contributors: std::sync::Mutex<std::collections::BTreeSet<u64>>,
    outcome: OnceLock<Outcome>,
}

pub(crate) struct Work(Arc<State>, Option<Arc<AtomicBool>>);

impl Work {
    pub(crate) fn unavailable(message: impl Into<String>) -> anyhow::Error {
        anyhow::Error::msg(Unavailable(message.into()))
    }

    pub(crate) fn cancel(&self) -> &AtomicBool {
        &self.0.cancel
    }

    pub(crate) fn watch(mut self, flag: Arc<AtomicBool>) -> Self {
        self.1 = Some(flag);
        self
    }

    pub(crate) fn revoked(&self) -> bool {
        self.1
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
    }

    pub(crate) fn check(&self) -> anyhow::Result<()> {
        ensure!(!self.revoked(), "Sdílení souboru bylo ukončeno.");
        anyhow::ensure!(!self.cancel().load(Ordering::Acquire), "Přenos byl zrušen.");
        if crate::net::media_blocked() {
            self.cancel().store(true, Ordering::Release);
            anyhow::bail!("Přenos byl zastaven při uzamčení zařízení.");
        }
        Ok(())
    }

    pub(crate) fn pause_requested(&self) -> bool {
        self.0.phase.load(Ordering::Acquire) == PAUSING
    }

    // Only the blocking file worker enters this wait. It must drop pending
    // fetches before acknowledging the pause and recheck access throughout.
    pub(crate) fn pause_point(&self, check: &impl Fn() -> Result<()>) -> Result<()> {
        check()?;
        if !self.pause_requested() {
            return Ok(());
        }
        self.sources(0);
        let mut meter = self.0.meter.lock().unwrap();
        self.0.phase.store(PAUSED, Ordering::Release);
        while self.0.phase.load(Ordering::Acquire) == PAUSED {
            check()?;
            meter = self
                .0
                .wake
                .wait_timeout(meter, Duration::from_millis(150))
                .unwrap()
                .0;
        }
        meter.reset(self.0.bytes.load(Ordering::Relaxed));
        drop(meter);
        check()
    }

    pub(crate) fn verifying(&self, yes: bool) {
        self.0.checking_prefix.store(yes, Ordering::Release);
        if !yes {
            self.0
                .meter
                .lock()
                .unwrap()
                .reset(self.0.bytes.load(Ordering::Relaxed));
        }
    }

    pub(crate) fn downloaded(&self, n: u64) {
        self.0.meter.lock().unwrap().record(n);
        self.progress(n);
    }

    // A pause competing with final publication either wins here or is
    // rejected. A job never reports a successful pause after publication.
    pub(crate) fn begin_finish(&self) -> bool {
        self.0
            .phase
            .compare_exchange(RUNNING, FINISHING, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub(crate) fn progress(&self, n: u64) {
        self.0.bytes.store(n, Ordering::Relaxed);
        #[cfg(test)]
        loop {
            let hold = self.0.hold.load(Ordering::Acquire);
            if hold == 0 || n < hold || self.cancel().load(Ordering::Acquire) || self.revoked() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[cfg(test)]
    pub(crate) fn received(&self, serial: u64) {
        self.0.contributors.lock().unwrap().insert(serial);
    }
    pub(crate) fn sources(&self, n: usize) {
        self.0.sources.store(n, Ordering::Relaxed);
        #[cfg(test)]
        self.0.peak_sources.fetch_max(n, Ordering::Relaxed);
    }

    pub(crate) fn complete(&self, result: anyhow::Result<String>) {
        self.0.outcome.get_or_init(|| {
            result.map_err(|e| {
                if Job::retryable_error(&e) && !self.revoked() {
                    self.0.retryable.store(true, Ordering::Relaxed);
                }
                format!("{e:#}")
            })
        });
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        // A queued request may be discarded on disconnect before any worker starts.
        if self.0.outcome.get().is_none() {
            self.complete(
                self.check()
                    .and_then(|_| Err(Self::unavailable("Přenos byl přerušen. Zkus to znovu."))),
            );
        }
    }
}

pub struct Job {
    state: Arc<State>,
    name: String,
    total: u64,
    uploading: bool,
}

impl Job {
    fn pair(name: String, total: u64, uploading: bool) -> (Self, Work) {
        let state = Arc::<State>::default();
        let work = Work(state.clone(), None);
        (
            Self {
                state,
                name,
                total,
                uploading,
            },
            work,
        )
    }

    fn submit(
        session: &Session,
        request: Request,
        (job, work): (Self, Work),
    ) -> anyhow::Result<Self> {
        work.check()?;
        session
            .tx
            .try_send(Input::File(Box::new(request), work))
            .map_err(|_| {
                let message = "Přenos se nepodařilo spustit. Zkontroluj připojení a zkus to znovu.";
                if job.uploading {
                    anyhow::anyhow!(message)
                } else {
                    Work::unavailable(message)
                }
            })?;
        Ok(job)
    }

    #[cfg(test)]
    pub(crate) fn upload(
        session: &Session,
        path: PathBuf,
        caption: String,
        reply: Option<Hash>,
    ) -> Result<Self> {
        Self::upload_with(session, path, caption, reply, Lifetime::default())
    }
    pub(crate) fn upload_with(
        session: &Session,
        path: PathBuf,
        caption: String,
        reply: Option<Hash>,
        lifetime: Lifetime,
    ) -> anyhow::Result<Self> {
        let (name, size) = inspect(&path)?;
        // Reject overlong captions before scheduling a potentially large hash pass.
        let meta = Meta {
            validity: lifetime.start(),
            name,
            size,
            hash: [0; 32],
            token: [0; 32],
            root: [0; 32],
        };
        meta.encode(&caption)?;
        Self::submit(
            session,
            Request::Upload {
                path,
                caption,
                reply,
                size,
                lifetime,
            },
            Self::pair(meta.name, size, true),
        )
    }

    pub(crate) fn download(
        session: &Session,
        id: Hash,
        path: PathBuf,
        expected: &Meta,
    ) -> anyhow::Result<Self> {
        Self::start_download(
            session,
            id,
            path,
            expected,
            #[cfg(test)]
            0,
        )
    }

    pub(crate) fn start_download(
        session: &Session,
        id: Hash,
        path: PathBuf,
        expected: &Meta,
        #[cfg(test)] pause_after_blocks: u64,
    ) -> anyhow::Result<Self> {
        expected.ensure_active()?;
        let pair = Self::pair(expected.name.clone(), expected.size, false);
        // Arm the test barrier before the worker can receive the request.
        #[cfg(test)]
        pair.0.hold_after(pause_after_blocks);
        Self::submit(
            session,
            Request::Download {
                id,
                path,
                expected: expected.clone(),
            },
            pair,
        )
    }

    pub(crate) fn active(&self) -> bool {
        self.state.outcome.get().is_none()
    }

    pub(crate) fn failed(&self) -> bool {
        matches!(self.state.outcome.get(), Some(Err(_)))
    }

    pub(crate) fn retryable_error(error: &anyhow::Error) -> bool {
        error.is::<Unavailable>()
    }

    pub(crate) fn retryable(&self) -> bool {
        !self.uploading
            && self.failed()
            && !self.canceled()
            && self.state.retryable.load(Ordering::Relaxed)
    }

    pub(crate) fn message(&self) -> Option<&str> {
        match self.state.outcome.get()? {
            Ok(message) | Err(message) => Some(message),
        }
    }

    pub(crate) fn canceled(&self) -> bool {
        self.state.cancel.load(Ordering::Acquire)
    }

    pub(crate) fn paused_or_requested(&self) -> bool {
        matches!(self.state.phase.load(Ordering::Acquire), PAUSED | PAUSING)
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.state.bytes.load(Ordering::Relaxed)
    }

    pub(crate) fn cancel(&self) {
        if self.active() {
            self.state.cancel.store(true, Ordering::Release);
            self.state.wake.notify_one();
        }
    }

    pub(crate) fn pause(&self) {
        if self.can_pause() {
            let _ = self.state.phase.compare_exchange(
                RUNNING,
                PAUSING,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
    }
    pub(crate) fn resume(&self) {
        if self.paused() {
            let _ = self.state.phase.compare_exchange(
                PAUSED,
                RUNNING,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
            self.state.wake.notify_one();
        }
    }
    pub(crate) fn paused(&self) -> bool {
        self.active() && self.state.phase.load(Ordering::Acquire) == PAUSED
    }
    pub(crate) fn pausing(&self) -> bool {
        self.active() && self.state.phase.load(Ordering::Acquire) == PAUSING
    }
    pub(crate) fn can_pause(&self) -> bool {
        !self.uploading
            && self.active()
            && !self.state.cancel.load(Ordering::Acquire)
            && self.state.phase.load(Ordering::Acquire) != FINISHING
    }
    pub(crate) fn verifying(&self) -> bool {
        self.state.checking_prefix.load(Ordering::Acquire)
    }
    pub(crate) fn rate_label(&self) -> String {
        self.state
            .meter
            .lock()
            .unwrap()
            .label(self.state.bytes.load(Ordering::Relaxed), self.total)
    }

    #[cfg(test)]
    pub(crate) fn hold_after(&self, n: u64) {
        // Progress reports exact bytes, including a short final block.
        let bytes = n.saturating_mul(CHUNK as u64).min(self.total);
        self.state.hold.store(bytes, Ordering::Release);
    }
    #[cfg(test)]
    pub(crate) fn test_contributors(&self) -> usize {
        self.state.contributors.lock().unwrap().len()
    }
    #[cfg(test)]
    pub(crate) fn test_bytes(&self) -> u64 {
        self.bytes()
    }
    #[cfg(test)]
    pub(crate) fn test_sources(&self) -> usize {
        self.state.peak_sources.load(Ordering::Relaxed)
    }
    #[cfg(test)]
    pub(crate) fn result(&self) -> Option<Outcome> {
        self.state.outcome.get().cloned()
    }

    fn progress_label(&self, done: u64) -> String {
        let bytes = format!("{} / {}", size(done), size(self.total));
        if self.uploading {
            return format!("Příprava ke sdílení · {bytes}");
        }
        let n = self.state.sources.load(Ordering::Relaxed);
        let unit = match n {
            1 => "zdroj",
            2..=4 => "zdroje",
            _ => "zdrojů",
        };
        format!("Stahování · {n} {unit} · {bytes}")
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_shows_current_sources_and_records_peak_concurrency() {
        let (job, work) = Job::pair("test".into(), 16, false);
        for (n, label) in [
            (0, "0 zdrojů"),
            (1, "1 zdroj"),
            (4, "4 zdroje"),
            (5, "5 zdrojů"),
            (2, "2 zdroje"),
        ] {
            work.sources(n);
            assert_eq!(
                job.progress_label(8),
                format!("Stahování · {label} · 8 B / 16 B")
            );
        }
        work.sources(0);
        work.complete(Ok("Hotovo".into()));
        assert_eq!(job.test_sources(), 5);
        let (upload, _work) = Job::pair("test".into(), 16, true);
        assert!(!upload.progress_label(8).contains("zdroj"));
    }

    #[test]
    fn file_retry_requires_explicit_temporary_failure_and_live_authorization() {
        let (job, work) = Job::pair("test".into(), 5, false);
        assert!(!job.retryable());
        work.complete(Err(Work::unavailable("odpojení").context("síť")));
        assert!(job.retryable());
        assert_eq!(job.message(), Some("síť: odpojení"));

        let (job, work) = Job::pair("test".into(), 5, false);
        work.complete(Err(anyhow::anyhow!("síť: odpojení")));
        assert!(!job.retryable());

        let (job, work) = Job::pair("test".into(), 5, false);
        job.cancel();
        work.complete(Err(Work::unavailable("odpojení")));
        assert!(!job.retryable());

        let (job, work) = Job::pair("test".into(), 5, false);
        let work = work.watch(Arc::new(AtomicBool::new(true)));
        work.complete(Err(Work::unavailable("odpojení")));
        assert!(!job.retryable());

        let (job, work) = Job::pair("test".into(), 5, false);
        drop(work);
        assert!(job.retryable());
    }

    #[test]
    fn losing_the_request_or_its_owner_ends_the_transfer() {
        let (job, work) = Job::pair("test".into(), 1, true);
        drop(work);
        assert!(!job.active());
        assert!(job.failed());
        assert!(matches!(job.result(), Some(Err(_))));

        let (job, work) = Job::pair("test".into(), 1, false);
        drop(job);
        assert!(work.check().is_err());
    }

    #[test]
    fn cancellation_waits_for_the_worker_and_never_replaces_completed_results() {
        let (job, work) = Job::pair("test".into(), 100 << 30, false);
        work.progress(70 << 30);
        assert_eq!(job.state.bytes.load(Ordering::Relaxed), 70 << 30);
        job.cancel();
        assert!(job.active() && work.check().is_err());
        work.complete(Err(anyhow::anyhow!("Přenos byl zrušen.")));
        drop(work);
        assert_eq!(job.result(), Some(Err("Přenos byl zrušen.".into())));

        let (job, work) = Job::pair("test".into(), 0, true);
        work.complete(Ok("Hotovo".into()));
        job.cancel();
        drop(work);
        assert!(!job.failed());
        assert_eq!(job.result(), Some(Ok("Hotovo".into())));
    }
}
