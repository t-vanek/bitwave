//! Device encryption. DPAPI remains inside the authenticated envelope so
//! existing checkpoint commitments refer to the exact same bytes as before.
use crate::net::{
    durable,
    history::{dpapi, save_bootstrap},
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        RwLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};
use zeroize::Zeroizing;
mod crypto;
mod envelope;
mod files;
pub(crate) use files::checked_open;
mod header;
mod hello;
mod inventory;
mod tpm;
use crypto::{DATA, PREFIX, open, seal};
use envelope::Header;
pub(crate) const OVERHEAD: usize = crypto::OVERHEAD;
pub(crate) type Key = Zeroizing<[u8; 32]>;
const HEADER: &str = "vault.dpapi";
const MARKER: &str = "vault.configured";
const REQUEST: &str = "vault.request";
const REQUEST_DATA: &[u8] = b"BitWave/vault-request/1";
const ENABLED: &[u8] = b"BitWave/vault-enabled/1";

enum Mode {
    Legacy,
    Locked,
    Open(Key),
}
#[cfg(not(test))]
static STATE: RwLock<Mode> = RwLock::new(Mode::Legacy);
#[cfg(test)]
thread_local! {static STATE:RwLock<Mode> = const{RwLock::new(Mode::Legacy)};}

fn state<T>(f: impl FnOnce(&RwLock<Mode>) -> T) -> T {
    #[cfg(test)]
    {
        STATE.with(f)
    }
    #[cfg(not(test))]
    {
        f(&STATE)
    }
}
fn set(mode: Mode) {
    state(|s| *s.write().unwrap_or_else(|e| e.into_inner()) = mode);
}
pub(crate) fn lock() {
    state(|s| {
        let mut mode = s.write().unwrap_or_else(|e| e.into_inner());
        if !matches!(*mode, Mode::Legacy) {
            *mode = Mode::Locked;
        }
    });
}
pub(crate) fn is_open() -> bool {
    access(|key| Ok(key.is_some())).unwrap_or(false)
}
pub(crate) fn activate(key: Key) {
    set(Mode::Open(key))
}

fn access<T>(f: impl FnOnce(Option<&[u8; 32]>) -> Result<T>) -> Result<T> {
    state(|s| {
        let mode = s.read().map_err(|_| anyhow!("Chyba zámku úložiště."))?;
        match &*mode {
            Mode::Locked => bail!("Identita a historie jsou zamčené."),
            Mode::Legacy => f(None),
            Mode::Open(k) => f(Some(k)),
        }
    })
}
pub(crate) fn protect(data: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    access(|key| match key {
        Some(key) if encrypt => seal(key, DATA, &[], &dpapi(data, true)?),
        Some(key) => dpapi(&open(key, DATA, &[], data)?, false),
        None => dpapi(data, encrypt),
    })
}
pub(crate) fn checkpoint_digest(data: &[u8]) -> Result<[u8; 32]> {
    fn hash(data: &[u8]) -> [u8; 32] {
        ring::digest::digest(&ring::digest::SHA256, data)
            .as_ref()
            .try_into()
            .unwrap()
    }
    access(|key| match key {
        Some(key) => Ok(hash(&open(key, DATA, &[], data)?)),
        None => Ok(hash(data)),
    })
}

#[derive(Default, Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum Status {
    #[default]
    Off,
    Requested,
    Migrating,
    Active,
}
const LEGACY_PROFILE: &str = "OzvenaP2P";

pub(crate) fn root() -> Result<PathBuf> {
    #[cfg(all(feature = "microsoft-store", not(test)))]
    if std::env::args_os()
        .nth(1)
        .is_none_or(|a| a != "--verify-room-copy")
    {
        // The isolated room verifier checks its own temporary LOCALAPPDATA.
        // A regular Store launch must never fall back to the desktop profile.
        return Ok(crate::store::DATA
            .get()
            .context("Chybí úložiště MSIX.")?
            .join("BitWave"));
    }
    let base = PathBuf::from(
        std::env::var_os("LOCALAPPDATA")
            .filter(|p| !p.is_empty())
            .context("Chybí cesta k profilu Windows.")?,
    );
    ensure!(base.is_absolute(), "Neplatná cesta k profilu Windows.");
    Ok(base.join("BitWave"))
}
fn check_flag(path: &Path, expected: &[u8]) -> Result<bool> {
    if !path.try_exists()? {
        return Ok(false);
    }
    ensure!(
        path.metadata()?.len() < 4096 && dpapi(&fs::read(path)?, false)? == expected,
        "Nečitelný stav ochrany dat."
    );
    Ok(true)
}
fn inspect(dir: &Path) -> Result<Status> {
    let flag = check_flag(&dir.join(MARKER), ENABLED)?;
    if dir.join(HEADER).try_exists()? {
        let h = Header::load(dir)?;
        ensure!(flag || h.pending, "Chybí záznam ochrany dat.");
        return Ok(if h.pending {
            Status::Migrating
        } else {
            Status::Active
        });
    }
    ensure!(!flag, "Chybí klíče šifrovaného úložiště.");
    Ok(if check_flag(&dir.join(REQUEST), REQUEST_DATA)? {
        Status::Requested
    } else {
        Status::Off
    })
}
pub(crate) fn status() -> Result<Status> {
    inspect(&root()?)
}
pub(crate) fn startup() -> Result<Status> {
    // Set the closed state before any worker can be launched.
    set(Mode::Locked);
    let status = status()?;
    if status == Status::Off {
        set(Mode::Legacy)
    }
    Ok(status)
}

pub(crate) fn available() -> Result<()> {
    tpm::available()
}
pub(crate) fn schedule(enable: bool) -> Result<()> {
    let dir = root()?;
    let _exclusive = exclusive(&dir)?;
    ensure!(matches!(inspect(&dir)?, Status::Off | Status::Requested));
    if enable {
        save_bootstrap(&dir.join(REQUEST), REQUEST_DATA)?;
    } else if dir.join(REQUEST).try_exists()? {
        fs::remove_file(dir.join(REQUEST))?;
    }
    Ok(())
}
pub(crate) fn cancel_setup() -> Result<()> {
    schedule(false)?;
    set(Mode::Legacy);
    Ok(())
}

#[derive(Default)]
pub(crate) struct Progress {
    pub count: AtomicUsize,
    pub canceled: AtomicBool,
}
impl Progress {
    fn check(&self) -> Result<()> {
        ensure!(
            !self.canceled.load(Ordering::Acquire),
            "Zamčení přerušilo operaci."
        );
        Ok(())
    }
}

pub(crate) const MAX_BLOB_BYTES: usize = 128 << 20;
fn read_blob(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    const MAX: u64 = MAX_BLOB_BYTES as u64;
    let file = fs::File::open(path)?;
    ensure!(
        file.metadata()?.len() <= MAX,
        "Soubor úložiště je příliš velký."
    );
    let mut bytes = Vec::new();
    file.take(MAX + 1).read_to_end(&mut bytes)?;
    ensure!(
        !bytes.is_empty() && bytes.len() <= MAX as usize,
        "Neplatná velikost dat."
    );
    Ok(bytes)
}
fn convert(dir: &Path, key: &Key, progress: &Progress) -> Result<()> {
    // A restart never relies on a cursor. Each individually committed file is
    // either a valid original DPAPI blob or an authenticated new envelope.
    files::visit(dir, |path| {
        progress.check()?;
        let original = read_blob(path)?;
        if original.starts_with(PREFIX) {
            open(key, DATA, &[], &original)?;
        } else {
            drop(Zeroizing::new(
                dpapi(&original, false).context("Nelze načíst původní data účtu Windows.")?,
            ));
            let sealed = seal(key, DATA, &[], &original)?;
            ensure!(*open(key, DATA, &[], &sealed)? == original);
            progress.check()?;
            durable::atomic(path, &sealed)?;
            drop(sealed);
            ensure!(
                *open(key, DATA, &[], &read_blob(path)?)? == original,
                "Kontrola po zápisu se nezdařila."
            );
        }
        progress.count.fetch_add(1, Ordering::Relaxed);
        Ok(())
    })
    .context(
        "Převod dat není dokončen. Uvolni místo, zkontroluj přístup k profilu a opakuj odemčení.",
    )?;
    progress.check()
}

pub(crate) enum Action {
    Enroll(Key),
    Unlock,
    Rebind(Key),
}

// Settings readers apply all missing defaults and legacy conversions in memory.
// Only persist the new shape on an actual save. A failed trial that merely
// opened the profile therefore leaves the original files byte-for-byte intact.
pub(crate) fn save_settings(path: &Path, settings: &impl serde::Serialize) -> Result<()> {
    use std::io::Read;
    let next = serde_json::to_value(settings)?;
    let bytes = serde_json::to_vec_pretty(&next)?;
    if path.try_exists()? {
        let mut original = Vec::new();
        checked_open(path, false)?.read_to_end(&mut original)?;
        let old: serde_json::Value = serde_json::from_slice(&original)
            .context("Původní nastavení nelze načíst. Soubor zůstal beze změny.")?;
        let fields = next.as_object().context("Neplatné nastavení.")?;
        // Added top-level settings and the legacy adaptive bitrate flag can
        // span multiple client releases. Keep one exact pre-migration copy.
        if fields.keys().any(|key| old.get(key).is_none())
            || (next.pointer("/quality/rate_mode").is_some()
                && old.pointer("/quality/rate_mode").is_none())
        {
            durable::atomic(&path.with_extension("before-migration.json"), &original)
                .context("Před převodem se nepodařilo zálohovat nastavení.")?;
        }
    }
    durable::atomic(path, &bytes)
}

pub(crate) fn claim_profile() -> Result<fs::File> {
    claim_at(&root()?)
}

// Startup is the only migration entry point. Merely resolving a path (including
// a restore verifier or an uninstall callback) must never touch a real profile.
fn profile_exists(dir: &Path) -> Result<bool> {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    match fs::symlink_metadata(dir) {
        Ok(meta) => {
            ensure!(
                meta.is_dir() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
                "Cesta profilu není běžná složka: {}",
                dir.display()
            );
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn claim_at(dir: &Path) -> Result<fs::File> {
    let old = dir.with_file_name(LEGACY_PROFILE);
    let exists = profile_exists(dir)?;
    if profile_exists(&old)? {
        ensure!(
            !exists,
            "Existují dvě složky profilu. Nic se nepřepsalo. Před dalším spuštěním zálohuj obě složky a ověř, kterou chceš používat.\n{}\n{}",
            old.display(),
            dir.display()
        );
        // A running older release owns profile.lock exclusively. Close our
        // probe before moving the parent directory on Windows.
        let previous_lock = old.join("profile.lock");
        if previous_lock.try_exists()? {
            drop(
                lock_file(&previous_lock)
                    .context("Nejdřív ukonči starší verzi BitWave ve všech relacích Windows.")?,
            );
        }
        // One same-volume rename, with no overwrite, copy or decryption.
        durable::publish(&old, dir, false)
            .context("Profil se nepodařilo přesunout. Ukonči ostatní instance a ověř přístup k oběma složkám.")?;
    } else if !exists {
        fs::create_dir(dir).context("Složku profilu BitWave nelze vytvořit.")?;
    }
    ensure!(
        profile_exists(dir)?,
        "Složka profilu BitWave není dostupná."
    );
    lock_file(&dir.join("profile.lock"))
        .context("Ukonči jinou relaci BitWave se stejným profilem a ověř přístup ke složce.")
}
fn exclusive(dir: &Path) -> Result<fs::File> {
    lock_file(&dir.join("vault.lock")).context("Jiné ověření dat ještě probíhá.")
}
fn lock_file(file: &Path) -> Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .share_mode(0)
        .open(file)
        .map_err(Into::into)
}
pub(crate) fn run(owner: isize, action: Action, progress: &Progress) -> Result<Key> {
    let dir = root()?;
    let _exclusive = exclusive(&dir)?;
    progress.check()?;
    let (mut h, key) = match action {
        Action::Enroll(code) => {
            ensure!(
                inspect(&dir)? == Status::Requested,
                "Nastavení se změnilo. Restartuj BitWave."
            );
            // Validate every source before replacing even the first one.
            files::visit(&dir, |path| {
                progress.check()?;
                drop(Zeroizing::new(
                    dpapi(&read_blob(path)?, false)
                        .context("Původní data nelze ověřit. Převod nezačal.")?,
                ));
                Ok(())
            })?;
            let key = Zeroizing::new(rand::random());
            let h = Header::pair(&dir, owner, &code, &key, true, progress)?;
            (h, key)
        }
        Action::Unlock => {
            let h = Header::load(&dir)?;
            let key = h.unlock(owner, progress)?;
            (h, key)
        }
        Action::Rebind(code) => {
            let old = Header::load(&dir)?;
            let key = old
                .recover(&code)
                .context("Obnovovací kód nebo hlavička úložiště nesouhlasí.")?;
            progress.check()?;
            let new = Header::pair(&dir, owner, &code, &key, old.pending, progress)?;
            // The replacement has been read back and authenticated on disk.
            old.retire();
            (new, key)
        }
    };
    if h.pending {
        save_bootstrap(&dir.join(MARKER), ENABLED)?;
        let _ = fs::remove_file(dir.join(REQUEST));
        convert(&dir, &key, progress)?;
        h.complete(&dir, &key)?;
    }
    progress.check()?;
    Ok(key)
}

#[cfg(test)]
pub(crate) fn test_migrate(dir: &Path) -> Result<()> {
    let key = Zeroizing::new([67; 32]);
    convert(dir, &key, &Progress::default())?;
    activate(key);
    Ok(())
}
#[cfg(test)]
pub(crate) fn test_unlock() {
    activate(Zeroizing::new([67; 32]));
}
#[cfg(test)]
mod tests;
