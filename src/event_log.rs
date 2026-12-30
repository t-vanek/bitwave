use crate::journal::{self, Policy};
use chrono::NaiveDate;
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

enum Command {
    Write(String, bool),
    Normal {
        row: String,
        detail: bool,
        _slot: Slot,
    },
    Task(Box<dyn FnOnce(&Path) + Send>),
    Flush(mpsc::Sender<()>),
}

// Reserve the last 128 of 1024 queue entries for warnings, errors and control.
struct Slot(std::sync::Arc<AtomicUsize>);
impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}
fn queue(
    tx: &mpsc::SyncSender<Command>,
    used: &std::sync::Arc<AtomicUsize>,
    row: String,
    detail: bool,
) -> bool {
    let cmd = if matches!(row.split('\t').nth(1), Some("ERROR" | "WARN")) {
        Command::Write(row, detail)
    } else {
        if used
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < 896).then_some(n + 1)
            })
            .is_err()
        {
            return false;
        }
        Command::Normal {
            row,
            detail,
            _slot: Slot(used.clone()),
        }
    };
    tx.try_send(cmd).is_ok()
}
struct Writer {
    used: std::sync::Arc<AtomicUsize>,
    dir: PathBuf,
    tx: mpsc::SyncSender<Command>,
    start: Instant,
}
static WRITER: OnceLock<Writer> = OnceLock::new();
static LOST: AtomicUsize = AtomicUsize::new(0);
static REV: AtomicUsize = AtomicUsize::new(0);
static LAST_CLEAN: Mutex<Option<chrono::DateTime<chrono::Local>>> = Mutex::new(None);
pub fn last_clean() -> Option<chrono::DateTime<chrono::Local>> {
    *LAST_CLEAN.lock().ok()?
}
pub fn active() -> bool {
    WRITER.get().is_some()
}
static DETAIL: Mutex<Option<Instant>> = Mutex::new(None);
pub fn lost() -> usize {
    LOST.load(Ordering::Relaxed)
}
pub fn revision() -> usize {
    REV.load(Ordering::Relaxed)
}
pub fn remaining() -> Option<Duration> {
    DETAIL
        .lock()
        .ok()?
        .as_ref()?
        .checked_duration_since(Instant::now())
}
pub fn diagnostic(minutes: u32) {
    let minutes = match minutes {
        0 | 15 | 30 | 60 => minutes,
        _ => 30,
    };
    *DETAIL.lock().unwrap_or_else(|e| e.into_inner()) =
        (minutes > 0).then(|| Instant::now() + Duration::from_secs(u64::from(minutes) * 60));
    record(
        "Výkon",
        "INFO",
        if minutes == 0 {
            "Podrobná diagnostika zastavena"
        } else {
            "Zahájena podrobná diagnostika"
        },
    );
}
pub fn task<T: Send + 'static>(
    f: impl FnOnce(&Path) -> io::Result<T> + Send + 'static,
) -> mpsc::Receiver<io::Result<T>> {
    let (tx, rx) = mpsc::channel();
    if let Some(writer) = WRITER.get() {
        let _ = writer.tx.try_send(Command::Task(Box::new(move |path| {
            let _ = tx.send(f(path));
        })));
    }
    rx
}
fn maintain(root: &Path) -> io::Result<()> {
    let _g = journal::lock(root)?;
    let dir = journal::folder(root)?;
    let (p, recovered) = Policy::recover(root)?;
    if recovered {
        return Ok(());
    }
    journal::clean(&dir, p, journal::today())?;
    *LAST_CLEAN.lock().unwrap_or_else(|e| e.into_inner()) = Some(chrono::Local::now());
    Ok(())
}

pub fn change(
    root: &Path,
    p: Policy,
    approval: Option<journal::Impact>,
) -> io::Result<Option<journal::Impact>> {
    let _g = journal::lock(root)?;
    let dir = journal::folder(root)?;
    let impact = journal::plan(&dir, p, journal::today())?;
    // Recompute under the same lock as publication. Never apply stale consent.
    if impact.changes() && approval.as_ref() != Some(&impact) {
        return Ok(Some(impact));
    }
    for name in ["logging.json", "logging.last.json"] {
        let mut tmp = tempfile::NamedTempFile::new_in(root)?;
        serde_json::to_writer(&mut tmp, &p).map_err(io::Error::other)?;
        tmp.flush()?;
        tmp.as_file().sync_all()?;
        tmp.persist(root.join(name)).map_err(|e| e.error)?;
    }
    journal::apply(&dir, p, &impact)?;
    *LAST_CLEAN.lock().unwrap_or_else(|e| e.into_inner()) = Some(chrono::Local::now());
    REV.fetch_add(1, Ordering::Relaxed);
    Ok(None)
}
#[cfg(test)]
fn configure(root: &Path, p: Policy) -> io::Result<()> {
    if let Some(impact) = change(root, p, None)? {
        assert!(change(root, p, Some(impact))?.is_none());
    }
    Ok(())
}
pub fn clear(root: &Path) -> io::Result<()> {
    CLEAR.fetch_add(1, Ordering::Release);
    let _g = journal::lock(root)?;
    let dir = journal::folder(root)?;
    for (d, _) in journal::list(&dir)? {
        std::fs::remove_file(dir.join(journal::name(d)))?;
    }
    REV.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    #[default]
    Today,
    Yesterday,
    Week,
    Day(NaiveDate),
    All,
}
impl Period {
    pub fn includes(self, d: NaiveDate, now: NaiveDate) -> bool {
        let age = (now - d).num_days();
        match self {
            Self::Today => age == 0,
            Self::Yesterday => age == 1,
            Self::Week => (0..7).contains(&age),
            Self::Day(chosen) => chosen == d,
            Self::All => true,
        }
    }
}
pub fn read(root: &Path, period: Period, history: bool) -> io::Result<String> {
    let _g = journal::lock(root)?;
    let dir = journal::folder(root)?;
    let mut data = String::new();
    let now = journal::today();
    let mut count = 0;
    let mut chunks = Vec::new();
    for (d, _) in journal::list(&dir)?.into_iter().rev() {
        if !period.includes(d, now) {
            continue;
        }
        let day = journal::read_day(&dir, d)?;
        if history {
            for line in day
                .lines()
                .rev()
                .filter(|l| l.split('\t').nth(2) == Some(journal::UPDATES))
                .take(20 - count)
            {
                chunks.push(line.to_owned());
                count += 1;
            }
            if count == 20 {
                break;
            }
        } else {
            chunks.push(day)
        }
    }
    for chunk in chunks.into_iter().rev() {
        data.push_str(&chunk);
        if !data.ends_with('\n') {
            data.push('\n');
        }
    }
    Ok(data)
}
pub fn snapshot() -> mpsc::Receiver<io::Result<String>> {
    task(|dir| read(dir, Period::All, true))
}

fn worker(dir: PathBuf, rx: mpsc::Receiver<Command>) {
    let mut date = journal::today();
    let mut backlog = Backlog::default();
    let mut retry = Instant::now();
    let mut last: Option<(String, Instant, u32)> = None;
    let mut tick = Instant::now();
    loop {
        let cmd = rx.recv_timeout(Duration::from_secs(2));
        let now = journal::today();
        if retry.elapsed() >= Duration::from_secs(2) {
            retry = Instant::now();
            if let Ok(bytes) = journal::available(&dir) {
                let state = journal::space(bytes);
                if let Ok(mut active) = DISK.lock() {
                    *active = state;
                }
                if state != journal::Space::Paused {
                    backlog.resume(&dir);
                }
            }
        }
        if now != date && maintain(&dir).is_ok() {
            date = now;
            REV.fetch_add(1, Ordering::Relaxed);
        }
        if tick.elapsed() >= Duration::from_secs(5) {
            tick = Instant::now();
            let mut detail = DETAIL.lock().unwrap_or_else(|e| e.into_inner());
            if detail.is_some_and(|t| t <= Instant::now()) {
                *detail = None;
                drop(detail);
                record("Výkon", "INFO", "Podrobná diagnostika automaticky ukončena");
            }
        }
        let flush_repeats = last
            .as_ref()
            .is_some_and(|(_, time, _)| time.elapsed() >= Duration::from_secs(5))
            || !matches!(
                cmd,
                Ok(Command::Write(..) | Command::Normal { .. }) | Err(mpsc::RecvTimeoutError::Timeout)
            );
        if flush_repeats
            && let Some((key, _, n)) = last.take()
            && n > 0
        {
            let row = format!(
                "{}\t{key} (dalších {n} opakování)\n",
                chrono::Local::now().format("%F %T%.3f %:z")
            );
            write(&dir, &row, remaining().is_some());
        }
        match cmd {
            Ok(Command::Write(row, detail) | Command::Normal { row, detail, .. }) => {
                let key = row.trim_end().split_once('\t').map_or("", |(_, k)| k);
                if let Some((prev, _, count)) = &mut last
                    && prev == key
                    && (key.starts_with("ERROR") || key.starts_with("WARN"))
                {
                    *count = count.saturating_add(1);
                    continue;
                }
                if let Some((prev, _, count)) = last.replace((key.into(), Instant::now(), 0))
                    && count > 0
                {
                    write(
                        &dir,
                        &format!(
                            "{}\t{prev} (dalších {count} opakování)\n",
                            chrono::Local::now().format("%F %T%.3f %:z")
                        ),
                        detail,
                    );
                }
                backlog.submit(&dir, row, detail);
            }
            Ok(Command::Task(task)) => {
                let clear = CLEAR.load(Ordering::Acquire);
                task(&dir);
                if clear != CLEAR.load(Ordering::Acquire) {
                    backlog.0.clear();
                }
            }
            Ok(Command::Flush(tx)) => {
                let _ = tx.send(());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        }
    }
}

static CLEAR: AtomicUsize = AtomicUsize::new(0);
static DISK: Mutex<journal::Space> = Mutex::new(journal::Space::Normal);
pub fn disk() -> journal::Space {
    *DISK.lock().unwrap_or_else(|e| e.into_inner())
}
#[derive(Default)]
struct Backlog(std::collections::VecDeque<String>);
impl Backlog {
    // Return true if a row was discarded. Reporting is the caller's job.
    fn hold(&mut self, row: String) -> bool {
        if row.split('\t').nth(1) != Some("ERROR") {
            return true;
        }
        let full = self.0.len() == 100;
        if full {
            self.0.pop_front();
        }
        self.0.push_back(row);
        full
    }
    fn submit(&mut self, dir: &Path, row: String, detail: bool) {
        match journal::append(dir, &row, detail) {
            Err(e) if e.kind() == io::ErrorKind::StorageFull => {
                if let Ok(policy) = Policy::load(dir)
                    && row
                        .split('\t')
                        .nth(2)
                        .is_some_and(|area| policy.allows(area, "ERROR", false))
                    && self.hold(row)
                {
                    LOST.fetch_add(1, Ordering::Relaxed);
                }
            }
            Err(_) => {
                LOST.fetch_add(1, Ordering::Relaxed);
            }
            Ok(()) => {
                REV.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    fn resume(&mut self, dir: &Path) {
        while let Some(row) = self.0.pop_front() {
            if journal::append(dir, &row, false).is_err() {
                self.0.push_front(row);
                break;
            }
            REV.fetch_add(1, Ordering::Relaxed);
        }
    }
}
fn write(dir: &Path, row: &str, detail: bool) {
    if journal::append(dir, row, detail).is_err() {
        LOST.fetch_add(1, Ordering::Relaxed);
    } else {
        REV.fetch_add(1, Ordering::Relaxed);
    }
}

// The per-profile lock already enforces a single running client. The
// update engine takes the journal lock too but never changes this marker.
fn marker(root: &Path, running: bool) -> io::Result<bool> {
    use std::io::Read;
    let mut file = journal::lock(root)?;
    let mut state = Vec::new();
    (&mut file).take(16).read_to_end(&mut state)?;
    if !state.is_empty() && state != b"active" {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if running && state.is_empty() {
        file.write_all(b"active")?;
    }
    if !running {
        file.set_len(0)?;
    }
    Ok(!state.is_empty())
}
pub struct Guard;
pub fn start(dir: PathBuf) -> Guard {
    if maintain(&dir).is_err() {
        LOST.fetch_add(1, Ordering::Relaxed);
    }
    if marker(&dir, true).unwrap_or(false) {
        write(
            &dir,
            &journal::line(
                "Pády a výjimky",
                "WARN",
                env!("CARGO_PKG_VERSION"),
                "Předchozí spuštění skončilo bez potvrzení o ukončení",
            ),
            false,
        );
    }
    let (tx, rx) = mpsc::sync_channel(1024);
    let path = dir.clone();
    if std::thread::Builder::new()
        .name("bitwave-log".into())
        .spawn(move || worker(path, rx))
        .is_err()
    {
        LOST.fetch_add(1, Ordering::Relaxed);
    }
    let _ = WRITER.set(Writer {
        used: Default::default(),
        dir,
        tx,
        start: Instant::now(),
    });
    Guard
}
impl Drop for Guard {
    fn drop(&mut self) {
        flush();
        if let Some(writer) = WRITER.get()
            && !std::thread::panicking()
        {
            let _ = marker(&writer.dir, false);
        }
    }
}
pub fn flush() {
    if let Some(writer) = WRITER.get() {
        let (tx, rx) = mpsc::channel();
        if writer.tx.send(Command::Flush(tx)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_secs(2));
        }
    }
}

fn enqueue(row: String) {
    if let Some(writer) = WRITER.get()
        && !queue(&writer.tx, &writer.used, row, remaining().is_some())
    {
        LOST.fetch_add(1, Ordering::Relaxed);
    }
}
pub fn record(category: &'static str, level: &'static str, message: &'static str) {
    if WRITER.get().is_none() {
        return;
    }
    enqueue(journal::line(
        category,
        level,
        env!("CARGO_PKG_VERSION"),
        message,
    ));
}
pub fn performance(c: crate::metrics::Counters) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let standard = last.is_none_or(|t| t.elapsed() >= Duration::from_secs(30));
    if standard {
        *last = Some(Instant::now())
    }
    drop(last);
    let mut row = journal::line(
        "Výkon",
        if standard { "INFO" } else { "DEBUG" },
        env!("CARGO_PKG_VERSION"),
        "Přenos",
    );
    row.pop();
    row.push_str(&format!(
        " · {}×{} · snímky {} · přeskočeno {} · fronta {}/{} · ztráty {} · RTT {} ms\n",
        c.size.0,
        c.size.1,
        c.frames,
        c.skipped,
        c.in_flight,
        c.limit,
        c.network_drops,
        c.link.rtt_ms.unwrap_or_default()
    ));
    enqueue(row);
}
pub fn startup(level: &'static str, message: &'static str) {
    if let Some(writer) = WRITER.get() {
        let mut row = journal::line("Spuštění", level, env!("CARGO_PKG_VERSION"), message);
        row.pop();
        row.push_str(&format!(" (+{} ms)\n", writer.start.elapsed().as_millis()));
        write(&writer.dir, &row, remaining().is_some());
    }
}
pub fn panic_event() {
    if let Some(writer) = WRITER.get() {
        write(
            &writer.dir,
            &journal::line(
                "Pády a výjimky",
                "ERROR",
                env!("CARGO_PKG_VERSION"),
                "Zachycena panika vlákna aplikace",
            ),
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn logging_worker_and_engine_share_daily_file_across_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = mpsc::sync_channel(1024);
        let path = dir.path().to_owned();
        let thread = std::thread::spawn(move || worker(path, rx));
        for _ in 0..50 {
            tx.send(Command::Write(
                journal::line("Síť", "INFO", "1.2.3", "Navázáno spojení s místností"),
                false,
            ))
            .unwrap();
            journal::append(
                dir.path(),
                &journal::line(journal::UPDATES, "INFO", "1.2.3", "Start potvrzen"),
                false,
            )
            .unwrap();
        }
        drop(tx);
        thread.join().unwrap();
        let data = read(dir.path(), Period::Today, false).unwrap();
        assert_eq!(data.lines().count(), 100);
        assert_eq!(data.matches("\tSíť\t").count(), 50);
        assert_eq!(
            read(dir.path(), Period::All, true).unwrap().lines().count(),
            20
        );
        assert_eq!(
            journal::folder(dir.path())
                .unwrap()
                .read_dir()
                .unwrap()
                .count(),
            1
        );
    }
    #[test]
    fn logging_policy_persists_filters_and_clears_only_days() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let mut p = Policy {
            level: 0,
            ..Policy::default()
        };
        p.areas[1] = false;
        configure(root, p)?;
        assert_eq!(Policy::load(root)?, p);
        for (area, level, detail) in [
            ("Síť", "ERROR", true),
            ("Zvuk", "INFO", false),
            ("Zvuk", "DEBUG", true),
            ("Zvuk", "WARN", false),
        ] {
            journal::append(
                root,
                &journal::line(
                    area,
                    level,
                    "1.0.0",
                    if area == "Síť" {
                        "Chyba místní sítě"
                    } else {
                        "Chyba zvuku hovoru"
                    },
                ),
                detail,
            )?;
        }
        assert_eq!(read(root, Period::Today, false)?.lines().count(), 2);
        assert_eq!(read(root, Period::Yesterday, false)?, "");
        p.enabled = false;
        configure(root, p)?;
        journal::append(
            root,
            &journal::line("Zvuk", "ERROR", "1.0.0", "Chyba zvuku hovoru"),
            true,
        )?;
        assert_eq!(read(root, Period::Week, false)?.lines().count(), 2);
        let other = journal::folder(root)?.join("private.log");
        std::fs::write(&other, "keep")?;
        clear(root)?;
        assert!(other.exists());
        assert_eq!(read(root, Period::All, false)?, "");
        Ok(())
    }
}

#[test]
fn logging_file_count_and_age_limits_are_independent() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let dir = journal::folder(root)?;
    let now = journal::today();
    let mut p = Policy {
        days: 1,
        files: 3,
        expire: false,
        ..Policy::default()
    };
    configure(root, p)?;
    for days in [14, 10, 5, 0] {
        let d = now - chrono::Days::new(days);
        let row = journal::line("Síť", "INFO", "1.0.0", "Navázáno spojení s místností").replacen(
            &now.to_string(),
            &d.to_string(),
            1,
        );
        journal::append(root, &row, false)?;
    }
    let dates = || {
        journal::list(&dir)
            .unwrap()
            .into_iter()
            .map(|(d, _)| d)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        dates(),
        vec![now - chrono::Days::new(10), now - chrono::Days::new(5), now]
    );
    p.files = 2;
    configure(root, p)?;
    assert_eq!(dates(), vec![now - chrono::Days::new(5), now]);
    p.expire = true;
    configure(root, p)?;
    assert_eq!(dates(), vec![now]);
    assert!(!marker(root, true)?);
    assert!(marker(root, true)?);
    marker(root, false)?;
    assert!(!marker(root, true)?);
    Ok(())
}

#[cfg(test)]
mod validation_tests {
    use super::*;
    #[test]
    fn logging_change_requires_fresh_approval_only_for_data_loss() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let dir = journal::folder(root)?;
        let date = journal::today();
        let old = journal::name(date.pred_opt().unwrap());
        let current = journal::name(date);
        let row = journal::line("Zvuk", "ERROR", "1.0.0", "Chyba zvuku hovoru");
        let large = row.repeat((2 * journal::MIB) as usize / row.len());
        std::fs::write(dir.join(&current), &large)?;
        std::fs::write(dir.join(&old), &row)?;
        let limits = Policy {
            files: 1,
            mib: 1,
            ..Policy::default()
        };
        let proposal = change(root, limits, None)?.unwrap();
        assert_eq!(proposal.shortened, [date]);
        assert_eq!(proposal.removed, [date.pred_opt().unwrap()]);
        // Abandoning the proposal leaves both policy and bytes unchanged.
        assert_eq!(Policy::load(root)?, Policy::default());
        assert_eq!(std::fs::read_to_string(dir.join(&current))?, large);
        std::fs::write(dir.join(&old), row.repeat(2))?;
        let revised = change(root, limits, Some(proposal))?.unwrap();
        assert_eq!(journal::list(&dir)?.len(), 2);
        let bytes = revised.bytes;
        assert!(change(root, limits, Some(revised))?.is_none());
        let list = journal::list(&dir)?;
        assert_eq!(list.len(), 1);
        assert_eq!(bytes + list[0].1, (large.len() + 2 * row.len()) as u64);
        assert_eq!(Policy::load(root)?, limits);
        assert!(change(root, Policy::default(), None)?.is_none());
        Ok(())
    }
    #[test]
    fn logging_config_recovers_valid_fields_without_destroying_files() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let prior = Policy {
            files: 14,
            days: 14,
            level: 2,
            mib: 10,
            enabled: false,
            ..Policy::default()
        };
        configure(root, prior)?;
        let file = root.join("logging.json");
        std::fs::write(&file, b"{broken")?;
        assert_eq!(Policy::recover(root)?, (prior, true));
        let dir = journal::folder(root)?;
        let old = dir.join(journal::name(journal::today() - chrono::Days::new(29)));
        std::fs::write(&old, "keep")?;
        maintain(root)?;
        assert!(old.exists());
        std::fs::write(&file,br#"{"days":66,"files":-1,"level":9,"mib":2,"areas":[true,false,false,true,true,true,true,true,true,true,true]}"#)?;
        let (p, recovered) = Policy::recover(root)?;
        assert!(recovered && !p.enabled && !p.areas[1]);
        assert_eq!((p.files, p.days, p.level, p.mib), (14, 7, 1, 5));
        assert!(change(root, Policy { files: 0, ..prior }, None).is_err());
        assert!(old.exists());
        Ok(())
    }
    #[test]
    fn logging_pressure_reserves_critical_capacity_and_recovers() -> io::Result<()> {
        let (tx, rx) = mpsc::sync_channel(1024);
        let used = std::sync::Arc::new(AtomicUsize::new(0));
        let normal = journal::line(
            "Výkon",
            "DEBUG",
            "1.0.0",
            "Probíhá obnova grafického zařízení",
        );
        for _ in 0..896 {
            assert!(queue(&tx, &used, normal.clone(), false));
        }
        assert!(!queue(&tx, &used, normal, false));
        let error = journal::line("Zvuk", "ERROR", "1.0.0", "Chyba zvuku hovoru");
        for _ in 0..128 {
            assert!(queue(&tx, &used, error.clone(), false));
        }
        assert!(!queue(&tx, &used, error.clone(), false));
        drop(rx);
        assert_eq!(used.load(Ordering::Relaxed), 0);
        let mut backlog = Backlog::default();
        let tmp = tempfile::tempdir()?;
        let dropped = (0..103).filter(|_| backlog.hold(error.clone())).count();
        assert_eq!(dropped, 3);
        assert_eq!(backlog.0.len(), 100);
        backlog.resume(tmp.path());
        assert!(backlog.0.is_empty());
        assert_eq!(read(tmp.path(), Period::Today, false)?.lines().count(), 100);
        Ok(())
    }
    #[test]
    fn logging_repeated_errors_collapse_on_flush() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let (tx, rx) = mpsc::sync_channel(1024);
        for _ in 0..155 {
            tx.send(Command::Write(
                journal::line("Zvuk", "ERROR", "1.0.0", "Chyba zvuku hovoru"),
                false,
            ))
            .unwrap();
        }
        drop(tx);
        worker(tmp.path().to_owned(), rx);
        let data = read(tmp.path(), Period::Today, false)?;
        assert_eq!(data.lines().count(), 2);
        assert!(data.contains("154 opakování"));
        Ok(())
    }
}
