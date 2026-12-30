//! One UTF-8 journal shared by the client and the standalone update engine.
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    os::windows::io::AsRawHandle,
    path::Path,
    time::Duration,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_SHARE_READ, FILE_SHARE_WRITE, GetFileInformationByHandle,
};

use chrono::{Local, NaiveDate};
use std::fs;
mod validation {
    include!("log_validation.rs");
}
pub const UPDATES: &str = "Aktualizace";
pub const AREAS: [&str; 10] = [
    "Spuštění",
    "Síť",
    "Zvuk",
    "Video a sdílení",
    "Chat a soubory",
    "Úložiště",
    "Zabezpečení",
    UPDATES,
    "Pády a výjimky",
    "Výkon",
];
pub const MIB: u64 = 1024 * 1024;
pub const MAX: u64 = 100 * MIB;
pub const DAYS: [u32; 5] = [1, 3, 7, 14, 30];
pub const SIZES: [u64; 4] = [1, 5, 10, 25];

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Policy {
    pub enabled: bool,
    pub level: u8,
    pub days: u32,
    pub expire: bool,
    pub files: u32,
    pub mib: u64,
    pub areas: [bool; 10],
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            enabled: true,
            level: 1,
            days: 7,
            expire: true,
            files: 7,
            mib: 5,
            areas: [true; 10],
        }
    }
}
impl Policy {
    pub fn allows(&self, area: &str, level: &str, detail: bool) -> bool {
        self.enabled
            && AREAS
                .iter()
                .position(|a| *a == area)
                .is_some_and(|i| self.areas[i])
            && match level {
                "ERROR" | "WARN" => true,
                "INFO" => detail || self.level >= 1,
                "DEBUG" => detail || self.level == 2,
                _ => false,
            }
    }
    pub fn valid(self) -> bool {
        DAYS.contains(&self.days)
            && SIZES.contains(&self.mib)
            && self.level <= 2
            && (1..=30).contains(&self.files)
    }
    pub fn capacity(self) -> u64 {
        u64::from(if self.expire {
            self.days.min(self.files)
        } else {
            self.files
        }) * self.mib
            * MIB
    }
    pub fn load(root: &Path) -> io::Result<Self> {
        Self::recover(root).map(|v| v.0)
    }
    pub fn recover(root: &Path) -> io::Result<(Self, bool)> {
        fn config(root: &Path, name: &str) -> io::Result<serde_json::Value> {
            let f = checked(root, name, false)?;
            if f.metadata()?.len() > 4096 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            serde_json::from_reader(f.take(4097)).map_err(|_| io::ErrorKind::InvalidData.into())
        }
        let primary = config(root, "logging.json");
        if let Ok(ref value) = primary
            && let Ok(p) = serde_json::from_value::<Policy>(value.clone())
            && p.valid()
        {
            return Ok((p, false));
        }
        let backup = config(root, "logging.last.json");
        if primary
            .as_ref()
            .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
            && backup
                .as_ref()
                .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
        {
            return Ok((Self::default(), false));
        }
        let prior = backup
            .ok()
            .and_then(|v| serde_json::from_value::<Policy>(v).ok())
            .filter(|p| p.valid());
        let Some(value) = primary.ok().filter(|v| v.is_object()) else {
            // Fail closed rather than silently re-enabling a disabled logger.
            return Ok((
                prior.unwrap_or(Self {
                    enabled: false,
                    ..Self::default()
                }),
                true,
            ));
        };
        let mut p = prior.unwrap_or_default();
        p.enabled = value["enabled"]
            .as_bool()
            .unwrap_or_else(|| prior.is_some_and(|s| s.enabled));
        p.expire = value["expire"].as_bool().unwrap_or(p.expire);
        if let Some(n) = value["files"].as_u64().filter(|n| (1..=30).contains(n)) {
            p.files = n as u32;
        }
        p.days = value["days"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| DAYS.contains(n))
            .unwrap_or(7);
        p.mib = value["mib"]
            .as_u64()
            .filter(|n| SIZES.contains(n))
            .unwrap_or(5);
        p.level = value["level"].as_u64().filter(|n| *n <= 2).unwrap_or(1) as u8;
        if let Some(values) = value["areas"].as_array() {
            for (dst, v) in p.areas.iter_mut().zip(values) {
                *dst = v.as_bool().unwrap_or(false);
            }
        }
        Ok((p, true))
    }
}
pub fn available(dir: &Path) -> io::Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    let mut wide: Vec<_> = dir.canonicalize()?.as_os_str().encode_wide().collect();
    if wide.last() != Some(&92) {
        wide.push(92)
    }
    wide.push(0);
    let mut bytes = 0;
    // SAFETY: NUL terminated directory, only the caller's quota is requested.
    if unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut bytes,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(bytes)
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Space {
    Normal,
    Warning,
    Limited,
    Paused,
}
pub fn space(bytes: u64) -> Space {
    if bytes < 25 * MIB {
        Space::Paused
    } else if bytes < 100 * MIB {
        Space::Limited
    } else if bytes <= 500 * MIB {
        Space::Warning
    } else {
        Space::Normal
    }
}
pub fn name(date: NaiveDate) -> String {
    format!("BitWave_{date}.log")
}
pub fn day(file: &str) -> Option<NaiveDate> {
    let d = NaiveDate::parse_from_str(
        file.strip_prefix("BitWave_")?.strip_suffix(".log")?,
        "%Y-%m-%d",
    )
    .ok()?;
    (file.len() == 22 && file == name(d)).then_some(d)
}
pub fn today() -> NaiveDate {
    Local::now().date_naive()
}
pub fn session() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        format!(
            "pid={}@{}",
            std::process::id(),
            Local::now().format("%y%m%d-%H%M%S")
        )
    })
}
pub fn line(category: &str, level: &str, version: &str, message: &'static str) -> String {
    format!(
        "{}\t{}\t{}\tv{}\t{}\t{}\n",
        Local::now().format("%F %T%.3f %:z"),
        level,
        category,
        version,
        session(),
        message
    )
}

fn checked(dir: &Path, name: &str, write: bool) -> io::Result<File> {
    if dir.symlink_metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let file = OpenOptions::new()
        .read(true)
        .write(write)
        .create(write)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir.join(name))?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the File owns the live handle for this synchronous query.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.nNumberOfLinks != 1 || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

// One cross-process lock covers rotation, policy changes and manual clearing.
pub fn lock(root: &Path) -> io::Result<File> {
    let file = checked(root, "logging.lock", true)?;
    for _ in 0..100 {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(4)),
            Err(std::fs::TryLockError::Error(e)) => return Err(e),
        }
    }
    Err(io::ErrorKind::TimedOut.into())
}

pub fn folder(root: &Path) -> io::Result<std::path::PathBuf> {
    if !root.is_absolute()
        || root.symlink_metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let dir = root.join("Logs");
    if !dir.try_exists()? {
        fs::create_dir(&dir)?;
    }
    let m = dir.symlink_metadata()?;
    if !m.is_dir() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(dir)
}
pub fn list(dir: &Path) -> io::Result<Vec<(NaiveDate, u64)>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if let Some(d) = entry.file_name().to_str().and_then(day) {
            let file = checked(dir, &name(d), false)?;
            files.push((d, file.metadata()?.len()));
        }
    }
    files.sort_unstable();
    Ok(files)
}

pub fn read_day(dir: &Path, d: NaiveDate) -> io::Result<String> {
    let f = checked(dir, &name(d), false)?;
    let mut bytes = Vec::new();
    f.take(25 * MIB + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > 25 * MIB {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data = String::new();
    for row in bytes.split_inclusive(|b| *b == b'\n') {
        if let Some(raw) = row.strip_suffix(b"\n")
            && let Ok(line) = std::str::from_utf8(raw)
            && validation::validate(line).is_some_and(|(date, _, _)| date == d)
        {
            data.push_str(line);
            data.push('\n');
        }
    }
    Ok(data)
}

// Scan exactly the suffix that will be kept. Never split a UTF-8 row.
fn kept(file: &mut File, limit: u64) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::End(-((limit * 3 / 4) as i64)))?;
    let mut data = Vec::new();
    file.take(limit + 1).read_to_end(&mut data)?;
    let start = data
        .iter()
        .position(|b| *b == b'\n')
        .map_or(data.len(), |i| i + 1);
    data.drain(..start);
    Ok(data)
}
fn replace(dir: &Path, d: NaiveDate, data: &[u8]) -> io::Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(dir.join(name(d))).map_err(|e| e.error)?;
    Ok(())
}
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Impact {
    pub removed: Vec<NaiveDate>,
    pub shortened: Vec<NaiveDate>,
    pub bytes: u64,
}
impl Impact {
    pub fn changes(&self) -> bool {
        !self.removed.is_empty() || !self.shortened.is_empty()
    }
}
pub fn plan(dir: &Path, p: Policy, now: NaiveDate) -> io::Result<Impact> {
    if !p.valid() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut impact = Impact::default();
    let mut total = 0;
    let mut full = false;
    for (index, (d, size)) in list(dir)?.into_iter().rev().enumerate() {
        if size > 25 * MIB {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let expire = p.expire && (now - d).num_days() >= i64::from(p.days);
        if full || index >= p.files as usize || expire {
            impact.removed.push(d);
            impact.bytes += size;
            continue;
        }
        let kept_size = if size > p.mib * MIB {
            kept(&mut checked(dir, &name(d), false)?, p.mib * MIB)?.len() as u64
        } else {
            size
        };
        if total + kept_size > MAX {
            full = true;
            impact.removed.push(d);
            impact.bytes += size;
        } else {
            total += kept_size;
            if kept_size != size {
                impact.shortened.push(d);
                impact.bytes += size - kept_size;
            }
        }
    }
    Ok(impact)
}
pub fn apply(dir: &Path, p: Policy, impact: &Impact) -> io::Result<()> {
    for &d in impact.removed.iter().rev() {
        drop(checked(dir, &name(d), true)?);
        fs::remove_file(dir.join(name(d)))?;
    }
    for &d in &impact.shortened {
        let data = kept(&mut checked(dir, &name(d), false)?, p.mib * MIB)?;
        replace(dir, d, &data)?;
    }
    Ok(())
}
pub fn clean(dir: &Path, p: Policy, now: NaiveDate) -> io::Result<()> {
    apply(dir, p, &plan(dir, p, now)?)
}

pub fn append(root: &Path, row: &str, detail: bool) -> io::Result<()> {
    let (d, level, area) = row
        .strip_suffix('\n')
        .and_then(validation::validate)
        .ok_or(io::ErrorKind::InvalidData)?;
    let free = space(available(root)?);
    if free == Space::Paused {
        return Err(io::ErrorKind::StorageFull.into());
    }
    if free == Space::Limited && level == "DEBUG" {
        return Ok(());
    }
    let _lock = lock(root)?;
    let (policy, recovered) = Policy::recover(root)?;
    if !policy.allows(area, level, detail && free != Space::Limited) {
        return Ok(());
    }
    let dir = folder(root)?;
    let now = today();
    if policy.expire && (now - d).num_days() >= i64::from(policy.days) {
        return Ok(());
    }
    let mut file = checked(&dir, &name(d), true)?;
    let len = file.metadata()?.len();
    if len > 25 * MIB {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // Isolate a torn final record so it cannot swallow the next event.
    let mut tail = [0u8];
    if len > 0 {
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut tail)?;
    }
    let torn = len > 0 && tail[0] != b'\n';
    if len + row.len() as u64 + u64::from(torn) > policy.mib * MIB {
        if recovered {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut data = kept(&mut file, policy.mib * MIB)?;
        drop(file);
        if torn {
            data.push(b'\n');
        }
        data.extend_from_slice(row.as_bytes());
        replace(&dir, d, &data)?;
    } else {
        if torn {
            file.write_all(b"\n")?
        }
        file.write_all(row.as_bytes())?;
        drop(file);
    }
    if !recovered {
        clean(&dir, policy, now)?
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn logging_rejects_linked_files() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = folder(temp.path())?;
        let target = temp.path().join("other");
        fs::write(&target, "keep")?;
        fs::hard_link(&target, dir.join(name(today())))?;
        assert!(
            append(
                temp.path(),
                &line("Síť", "WARN", "1.0.0", "Chyba místní sítě"),
                false
            )
            .is_err()
        );
        assert!(read_day(&dir, today()).is_err());
        assert_eq!(fs::read_to_string(target)?, "keep");
        Ok(())
    }
    #[test]
    fn logging_daily_rotation_preserves_complete_rows() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let dir = folder(root)?;
        let date = today();
        let yesterday = date.pred_opt().unwrap();
        let a = line("Síť", "INFO", "1.0.0", "Chyba místní sítě");
        let b = a.replacen(&date.to_string(), &yesterday.to_string(), 1);
        append(root, &b, false)?;
        fs::write(
            dir.join(name(date)),
            a.repeat((5 * MIB) as usize / a.len() + 1),
        )?;
        let c = line("Zvuk", "ERROR", "1.0.0", "Chyba zvuku hovoru");
        append(root, &c, false)?;
        assert!(append(root, "bad\nline\n", false).is_err());
        let data = read_day(&dir, date)?;
        assert!(data.starts_with(&a) && data.ends_with(&c));
        assert!(data.len() < 5 * MIB as usize);
        assert_eq!(read_day(&dir, yesterday)?, b);
        assert_eq!(list(&dir)?.len(), 2);
        Ok(())
    }
    #[test]
    fn logging_retention_and_total_limit_only_touch_owned_days() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = folder(tmp.path())?;
        let now = today();
        for n in 0..8 {
            File::create(dir.join(name(now - chrono::Days::new(n))))?.set_len(25 * MIB)?;
        }
        fs::write(dir.join("notes.log"), "keep")?;
        fs::write(dir.join("BitWave_2026-02-31.log"), "keep")?;
        clean(
            &dir,
            Policy {
                mib: 25,
                ..Policy::default()
            },
            now,
        )?;
        let rows = list(&dir)?;
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].0, now - chrono::Days::new(3));
        clean(
            &dir,
            Policy {
                days: 1,
                mib: 25,
                ..Policy::default()
            },
            now,
        )?;
        assert_eq!(list(&dir)?.len(), 1);
        assert_eq!(dir.read_dir()?.count(), 3);
        Ok(())
    }
}

#[cfg(test)]
mod validation_tests {
    use super::*;

    #[test]
    fn logging_midnight_dst_leap_day_and_clock_rollback() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let p = Policy {
            expire: false,
            files: 10,
            ..Policy::default()
        };
        fs::write(root.join("logging.json"), serde_json::to_vec(&p)?)?;
        let stamps = [
            "2024-02-29 23:59:59.999 +01:00",
            "2024-03-01 00:00:00.000 +01:00",
            "2024-10-27 02:15:00.000 +02:00",
            "2024-10-27 02:15:00.000 +01:00",
            "2024-12-31 23:59:59.999 +01:00",
            "2025-01-01 00:00:00.000 +01:00",
            "2024-12-31 23:00:00.000 +01:00",
        ];
        let mut row = line("Zvuk", "ERROR", "1.2.3", "Chyba zvuku hovoru");
        for stamp in stamps {
            row.replace_range(..30, stamp);
            append(root, &row, false)?;
        }
        let dir = folder(root)?;
        let days = list(&dir)?;
        assert_eq!(days.len(), 5);
        for (d, _) in days {
            let data = read_day(&dir, d)?;
            assert_eq!(
                data.lines().count(),
                stamps
                    .iter()
                    .filter(|s| s.starts_with(&d.to_string()))
                    .count()
            );
        }
        assert!(day("BitWave_2025-02-29.log").is_none());
        assert!(day("BitWave_2025-02-01.log.bak").is_none());
        Ok(())
    }
    #[test]
    fn logging_untrusted_fields_and_incomplete_rows_are_isolated() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let dir = folder(root)?;
        let row = line("Zvuk", "ERROR", "1.2.3", "Chyba zvuku hovoru");
        for field in [
            "10.1.1.1",
            "password=private",
            "room: private",
            "abc@bitwave",
            "token=secret",
            r"C:\Users\xxx",
            "https://host/join/invite",
            "alice",
            "Soukromá zpráva",
            "key:123",
            "\n",
            "broken\tfield",
            "💬",
        ] {
            assert!(append(root, &row.replace("Chyba zvuku hovoru", field), true).is_err());
        }
        for bad in [
            row.replace("ERROR", "TRACE"),
            row.replace("Zvuk", "Jiné"),
            row.replace("1.2.3", "1.2.3+secret"),
            row.replace(session(), "pid=0"),
            row.replace(&row[..30], "2026-02-31 24:61:00.000 +30:00"),
            "x".repeat(4097),
        ] {
            assert!(append(root, &bad, true).is_err());
        }
        let file = dir.join(name(today()));
        let mut bytes = row.as_bytes().to_vec();
        bytes.extend_from_slice(b"\xff\xfe\ninvalid\nunfinished");
        fs::write(file, bytes)?;
        append(root, &row, false)?;
        assert_eq!(read_day(&dir, today())?, row.repeat(2));
        Ok(())
    }
    #[test]
    fn logging_rejects_busy_file_without_truncating() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let row = line("Zvuk", "ERROR", "1.0.0", "Chyba zvuku hovoru");
        append(root, &row, false)?;
        let dir = folder(root)?;
        let guard = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(dir.join(name(today())))?;
        assert!(append(root, &row, false).is_err());
        assert!(read_day(&dir, today()).is_err());
        drop(guard);
        assert_eq!(read_day(&dir, today())?, row);
        Ok(())
    }
    #[test]
    fn logging_space_bands_and_valid_limits() {
        for (bytes, want) in [
            (0, Space::Paused),
            (25 * MIB - 1, Space::Paused),
            (25 * MIB, Space::Limited),
            (100 * MIB, Space::Warning),
            (500 * MIB, Space::Warning),
            (500 * MIB + 1, Space::Normal),
        ] {
            assert_eq!(space(bytes), want);
        }
        for (files, days, mib, expected) in [
            (7, 7, 5, 35),
            (30, 7, 5, 35),
            (3, 30, 10, 30),
            (14, 14, 10, 100),
            (30, 30, 25, 100),
        ] {
            let p = Policy {
                files,
                days,
                mib,
                ..Policy::default()
            };
            assert_eq!(p.capacity().min(MAX) / MIB, expected);
        }
    }
}
