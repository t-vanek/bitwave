//! One FIFO per room or private conversation. Only the user's pending choices
//! survive a restart. No sockets, buffers or claimed block offsets are saved.
mod ui;
use super::{
    Hash, Job, Meta,
    queue_store::{self, Record},
};
use crate::net::{Session, archive::Post};
use eframe::egui::Context;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

const PARALLEL: usize = 3;
const RECENT: usize = 12;

enum State {
    Waiting,
    Retry(Instant, String),
    Live(Job),
    Stopping(Job),
    Done(Job),
    Error(String),
}

struct Entry {
    record: Record,
    state: State,
    attempts: u8,
    verified: u64,
    #[cfg(test)]
    hold: u64,
}

impl Entry {
    fn new(record: Record) -> Self {
        Self {
            record,
            state: State::Waiting,
            attempts: 0,
            verified: 0,
            #[cfg(test)]
            hold: 0,
        }
    }

    fn pending(&self) -> bool {
        !matches!(self.state, State::Done(_) | State::Error(_))
    }

    fn retry(&mut self, message: String) {
        let delay = Duration::from_secs((2 << self.attempts.min(5)).min(60));
        self.attempts = self.attempts.saturating_add(1);
        self.state = State::Retry(Instant::now() + delay, message);
    }

    // Collect the worker result before freeing a slot. Failed offers, invalid
    // destinations and expired authorizations are never restarted automatically.
    fn poll(&mut self) -> bool {
        if !self.pending() {
            return false;
        }
        // A worker can finish publishing between network loss and the
        // next UI frame. Preserve its success even if the offer has since
        // expired. Never start a second writer until the first is gone.
        if let State::Stopping(job) = &self.state {
            if job.active() {
                return false;
            }
            let State::Stopping(job) = std::mem::replace(&mut self.state, State::Waiting) else {
                unreachable!()
            };
            if !job.failed() {
                self.state = State::Done(job);
                return true;
            }
        }
        let State::Live(job) = &self.state else {
            if self.record.meta.expired() {
                self.state = State::Error("Platnost nabídky vypršela.".into());
                return true;
            }
            return false;
        };
        // Rechecking the same prefix on every reconnect is not new progress.
        let bytes = job.bytes();
        if bytes > self.verified {
            if !job.verifying() {
                self.attempts = 0;
            }
            self.verified = bytes;
        }
        let paused = job.paused_or_requested();
        let changed = std::mem::replace(&mut self.record.paused, paused) != paused;
        if job.active() {
            return changed;
        }
        if job.retryable() {
            self.retry(job.message().unwrap_or_default().to_owned());
            return changed;
        }
        let State::Live(job) = std::mem::replace(&mut self.state, State::Waiting) else {
            unreachable!()
        };
        self.state = State::Done(job);
        true
    }

    fn stop(&mut self) {
        if let State::Live(job) = std::mem::replace(&mut self.state, State::Waiting) {
            job.cancel();
            self.state = State::Stopping(job);
        }
    }

    fn ready(&self, now: Instant) -> bool {
        !self.record.paused
            && match self.state {
                State::Waiting => true,
                State::Retry(at, _) => at <= now,
                _ => false,
            }
    }
}

#[derive(Default)]
pub(crate) struct Downloads {
    entries: Vec<Entry>,
    // Wait for old workers to release exclusive .bwpart handles without
    // blocking the UI or relying on a timeout during rapid route changes.
    retiring: Vec<Job>,
    binding: Option<(Hash, Hash, bool)>,
    online: bool,
    retry_save: Option<Instant>,
    load_failed: bool,
    warning: String,
    focus: usize,
}

impl Downloads {
    pub(crate) fn bind(&mut self, scope: Hash, owner: Hash, persistent: bool) {
        let key = (scope, owner, persistent);
        if self.binding == Some(key) {
            return;
        }
        *self = Self {
            binding: Some(key),
            ..Default::default()
        };
        if persistent {
            match queue_store::load(scope, owner) {
                Ok(rows) => self.entries = rows.into_iter().map(Entry::new).collect(),
                Err(error) => {
                    self.load_failed = true;
                    self.warning = format!("Frontu nelze načíst. {error}");
                }
            }
        }
    }

    // Commit at the time of the user's action, not on application shutdown.
    fn persist(&mut self) -> Result<(), String> {
        if self.load_failed {
            return Err(self.warning.clone());
        }
        if let Some((scope, owner, true)) = self.binding {
            let records: Vec<_> = self
                .entries
                .iter()
                .filter(|e| e.pending())
                .map(|e| e.record.clone())
                .collect();
            if let Err(error) = queue_store::save(scope, owner, &records) {
                self.warning = format!("Změny fronty nejsou uložené. {error}");
                self.retry_save = Some(Instant::now() + Duration::from_secs(5));
                return Err(self.warning.clone());
            }
        }
        self.warning.clear();
        self.retry_save = None;
        Ok(())
    }

    pub(crate) fn has(&self, id: Hash) -> bool {
        self.entries
            .iter()
            .any(|e| e.pending() && e.record.id == id)
    }

    pub(crate) fn needs_tick(&self) -> bool {
        !self.retiring.is_empty()
            || self.retry_save.is_some()
            || self.entries.iter().any(Entry::pending)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.warning.is_empty()
    }

    pub(crate) fn enqueue(&mut self, id: Hash, meta: &Meta, path: PathBuf) -> Result<(), String> {
        if self.load_failed {
            return Err(self.warning.clone());
        }
        if self.binding.is_none() {
            return Err("Počkej na načtení historie místnosti.".into());
        }
        if crate::net::media_blocked() {
            return Err("Přenosy jsou pozastavené při zamčení.".into());
        }
        meta.ensure_active().map_err(|e| e.to_string())?;
        if self.has(id) {
            return Err("Tento soubor už je ve frontě.".into());
        }
        let destination = path.to_string_lossy().to_lowercase();
        if self
            .entries
            .iter()
            .any(|e| e.pending() && e.record.path.to_string_lossy().to_lowercase() == destination)
        {
            return Err("Do tohoto umístění už stahuješ jiný soubor. Zvol jiný název.".into());
        }
        if self.entries.iter().filter(|e| e.pending()).count() >= queue_store::MAX {
            return Err("Fronta je plná. Počkej na dokončení některého ze souborů.".into());
        }
        self.entries.retain(|e| e.record.id != id);
        self.entries.push(Entry::new(Record {
            id,
            meta: meta.clone(),
            path,
            paused: false,
        }));
        if let Err(error) = self.persist() {
            self.entries.pop();
            return Err(error);
        }
        self.focus = self.entries.len() - 1;
        Ok(())
    }

    pub(crate) fn changed(&mut self, post: &Post) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.pending() && e.record.id == post.details.id)
            && (post.details.deleted || post.details.file.as_deref() != Some(&entry.record.meta))
        {
            entry.poll();
            if entry.pending() {
                entry.state = State::Error("Nabídka už není dostupná.".into());
            }
            let _ = self.persist();
        }
    }

    pub(crate) fn clear(&mut self) -> Result<(), String> {
        if self.is_empty() {
            return Ok(());
        }
        self.entries.clear();
        self.persist()
    }

    pub(crate) fn interrupt(&mut self) {
        self.online = false;
        for entry in &mut self.entries {
            // Locking the device can already have canceled a worker before
            // we see it here. A lock is not a user request to forget a file.
            if let State::Live(job) = &entry.state {
                entry.verified = entry.verified.max(job.bytes());
                entry.record.paused |= job.paused_or_requested();
                entry.stop();
            } else if matches!(entry.state, State::Retry(..)) {
                entry.state = State::Waiting;
            }
        }
    }

    pub(crate) fn retry_waiting(&mut self) {
        for entry in &mut self.entries {
            if matches!(entry.state, State::Retry(..)) && !entry.record.paused {
                entry.state = State::Waiting;
            }
        }
    }

    pub(crate) fn cancel(&mut self, id: Hash) {
        if let Some(index) = self.entries.iter().position(|e| e.record.id == id) {
            let entry = self.entries.remove(index);
            if index < self.focus {
                self.focus -= 1;
            }
            if entry.pending() {
                if let State::Live(job) | State::Stopping(job) = entry.state {
                    job.cancel();
                    self.retiring.push(job);
                }
                let _ = self.persist();
            }
        }
    }

    fn pause(&mut self, id: Hash) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.pending() && e.record.id == id)
        {
            if let State::Live(job) = &entry.state {
                job.pause();
                entry.record.paused = job.paused_or_requested();
            } else {
                entry.record.paused = true;
            }
            let _ = self.persist();
        }
    }

    pub(crate) fn resume(&mut self, id: Hash) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.pending() && e.record.id == id)
        {
            if let State::Live(job) = &entry.state {
                job.resume();
                entry.record.paused = job.paused_or_requested();
            } else {
                entry.record.paused = false;
                if !matches!(entry.state, State::Stopping(_)) {
                    entry.state = State::Waiting;
                }
            }
            let _ = self.persist();
        }
    }

    pub(crate) fn tick(&mut self, session: &Session, ctx: &Context, online: bool) {
        self.retiring.retain(Job::active);
        if !self.needs_tick() || self.load_failed {
            return;
        }
        let now = Instant::now();
        if !online || crate::net::media_blocked() {
            if self.online {
                self.interrupt();
            }
        } else {
            self.online = true;
        }
        let mut dirty = self.retry_save.is_some_and(|at| at <= now);
        for entry in &mut self.entries {
            dirty |= entry.poll();
        }
        if self.online && self.retiring.is_empty() {
            let mut used = self
                .entries
                .iter()
                .filter(|e| matches!(e.state, State::Live(_) | State::Stopping(_)))
                .count();
            for index in 0..self.entries.len() {
                if !self.entries[index].ready(now) {
                    continue;
                }
                if used >= PARALLEL {
                    // A paused worker can retain its open partial until another
                    // download needs the slot. There are never unbounded parked
                    // blocking workers. A released prefix is reverified on disk.
                    let Some(parked) = self
                        .entries
                        .iter_mut()
                        .find(|e| matches!(&e.state, State::Live(job) if job.paused()))
                    else {
                        break;
                    };
                    parked.stop();
                    break;
                }
                let e = &mut self.entries[index];
                let r = &e.record;
                #[cfg(test)]
                let result = Job::start_download(session, r.id, r.path.clone(), &r.meta, e.hold);
                #[cfg(not(test))]
                let result = Job::download(session, r.id, r.path.clone(), &r.meta);
                match result {
                    Ok(job) => {
                        e.state = State::Live(job);
                        used += 1;
                    }
                    Err(error) if Job::retryable_error(&error) => {
                        e.retry(error.to_string());
                        // A full command channel affects every pending request.
                        break;
                    }
                    Err(error) => {
                        e.state = State::Error(error.to_string());
                        dirty = true;
                    }
                }
            }
        }
        if dirty {
            let mut count = 0;
            self.entries.reverse();
            self.entries.retain(|e| {
                e.pending() || {
                    count += 1;
                    count <= RECENT
                }
            });
            self.entries.reverse();
            let _ = self.persist();
        }
        if self.retry_save.is_some() || self.entries.iter().any(Entry::pending) {
            let active = self.entries.iter().any(|e| {
                matches!(&e.state, State::Live(job) if !job.paused())
                    || matches!(e.state, State::Stopping(_))
            });
            ctx.request_repaint_after(Duration::from_millis(if active { 150 } else { 1000 }));
        }
    }

    #[cfg(test)]
    pub(crate) fn hold_after(&mut self, id: Hash, n: u64) {
        let entry = self.entries.iter_mut().find(|e| e.record.id == id).unwrap();
        entry.hold = n;
        if let State::Live(job) = &entry.state {
            job.hold_after(n);
        }
    }
    #[cfg(test)]
    pub(crate) fn job(&self, id: Hash) -> Option<&Job> {
        self.entries
            .iter()
            .find(|e| e.record.id == id)
            .and_then(|e| match &e.state {
                State::Live(job) | State::Done(job) => Some(job),
                _ => None,
            })
    }
}
