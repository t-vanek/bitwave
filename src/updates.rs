use crate::bue_package::{LIMIT, NEXT, STATE, guard, policy::MAX_POLICY, verify};
use anyhow::{Context, Result, bail, ensure};
use iroh::endpoint::Connection;
use semver::Version;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::timeout;
pub const PACKAGE: &str = "BitWave.bwupdate";
const LEGACY_CACHE: &str = "Ozvena.ozupdate";
// Distinct negotiation prevents legacy clients from downloading incompatible payloads.
const REQUEST: &[u8] = b"BITWAVE-BUE-2";
const VERSION: &[u8] = b"BITWAVE-BUE-VERSION-2";
const KEYS: &[u8] = b"BITWAVE-BUE-KEYS-2";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
pub fn is_package(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("bwupdate") || ext.eq_ignore_ascii_case("bwkeys")
        })
}

fn cache() -> Result<PathBuf> {
    #[cfg(test)]
    if let Some(path) = std::env::var_os("OZ_TEST_CACHE") {
        return Ok(path.into());
    }
    Ok(crate::vault::root()?.join(PACKAGE))
}
fn load(path: &Path) -> Result<Vec<u8>> {
    ensure!(
        path.is_file() && path.metadata()?.len() <= LIMIT as u64,
        "Balíček není dostupný."
    );
    Ok(fs::read(path)?)
}
// Keep the old file readable without writing to it. An explicit import or
// P2P download always writes to the canonical path after signature verification.
fn cached_file(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_owned());
    }
    let old = path.with_file_name(LEGACY_CACHE);
    (path.file_name().is_some_and(|name| name == PACKAGE) && old.is_file()).then_some(old)
}

fn bundled_file(exe: &Path) -> Option<PathBuf> {
    [
        PACKAGE,
        "BitWave.ozupdate",
        "WaveRoom.ozupdate",
        LEGACY_CACHE,
    ]
    .into_iter()
    .map(|name| exe.with_file_name(name))
    .find(|path| path.is_file())
}

fn local() -> Result<Vec<u8>> {
    #[cfg(test)]
    if let Some(path) = std::env::var_os("OZ_TEST_RELEASE") {
        return load(Path::new(&path));
    }
    if let Some(path) = cached_file(&cache()?)
        && let Ok(data) = load(&path)
        && data.starts_with(crate::bue_package::policy::MAGIC)
    {
        return Ok(data);
    }
    let bundled = bundled_file(&std::env::current_exe()?)
        .or_else(|| engine_root().and_then(|root| bundled_file(&root.join("BitWave.exe"))))
        .context("Zatím není uložen žádný balíček.")?;
    load(&bundled).context("Zatím není uložen žádný balíček.")
}
fn store(data: &[u8]) -> Result<String> {
    store_at(data, &cache()?)
}
fn store_at(data: &[u8], path: &Path) -> Result<String> {
    let signed = verify(data)?;
    let dir = path.parent().context("Chybí složka aktualizací.")?;
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut file, data)?;
    file.as_file().sync_all()?;
    guard::transact(|trust| {
        let changed = trust.admit(&signed, false)?;
        if let Some(source) = cached_file(path)
            && let Ok(existing) = load(&source)
            && let Ok(old) = verify(&existing)
        {
            ensure!(
                old.release.version <= signed.release.version,
                "Už je uložen novější balíček."
            );
            ensure!(
                old.chain.head().generation <= signed.chain.head().generation,
                "V mezipaměti je novější generace klíčů."
            );
            if old.release.version == signed.release.version {
                ensure!(
                    old.digest == signed.digest,
                    "Nesouhlasí obsah stejné verze."
                );
            }
        }
        file.persist(path)?;
        Ok((signed.release.version.to_string(), changed))
    })
}
pub fn key_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("bwkeys"))
}
pub fn trust_label() -> String {
    if crate::store::EDITION {
        return "Edice MSIX".into();
    }
    match guard::snapshot() {
        Ok(t) => {
            let keys = t.chain.head();
            let signer = keys
                .publisher
                .as_ref()
                .map(|k| format!("Vydavatel {}", &k.id()[..12]))
                .unwrap_or_else(|| "Vydavatel odvolán · instalace pozastaveny".into());
            format!("Generace {} · {signer}", keys.generation)
        }
        Err(e) => format!("Stav vydavatele není dostupný. {e:#}"),
    }
}
pub fn import(path: &Path) -> Result<String> {
    ensure!(
        !crate::store::EDITION,
        "Edice MSIX nepřijímá balíčky BitWave Update Engine."
    );
    if key_file(path) {
        ensure!(path.metadata()?.len() <= MAX_POLICY as u64);
        let seq = guard::import_chain(&fs::read(path)?)?;
        Ok(format!("Ověřena generace vydavatelských klíčů {seq}."))
    } else {
        let version = store(&load(path)?)?;
        Ok(format!("Oba podpisy verze {version} byly ověřeny."))
    }
}
fn checked_local() -> Result<(Version, Vec<u8>)> {
    let bytes = local()?;
    let signed = verify(&bytes)?;
    let version = guard::transact(|trust| {
        let changed = trust.admit(&signed, false)?;
        Ok((signed.release.version.clone(), changed))
    })?;
    Ok((version, bytes))
}
pub fn local_version() -> Option<Version> {
    if crate::store::EDITION {
        return None;
    }
    Some(checked_local().ok()?.0)
}
pub fn newer(version: &Version) -> bool {
    version > &Version::parse(CURRENT).unwrap()
        && guard::snapshot().is_ok_and(|t| Version::parse(&t.installed).is_ok_and(|v| version > &v))
}

static RESTARTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn restart_requested() -> bool {
    RESTARTING.load(std::sync::atomic::Ordering::Acquire)
}

pub fn engine_root() -> Option<PathBuf> {
    if crate::store::EDITION {
        return None;
    }
    std::env::var_os("BITWAVE_SUPERVISED")?;
    installation_root(&std::env::current_exe().ok()?)
}

pub fn legacy_layout() -> bool {
    std::env::current_exe().is_ok_and(|exe| {
        exe.parent()
            .and_then(Path::file_name)
            .is_some_and(|name| name == CURRENT)
    })
}

fn installation_root(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    let parent = dir.parent()?;
    let root = if dir.file_name()? == "current" {
        parent
    } else if dir.file_name()? == CURRENT && parent.file_name()? == "versions" {
        // A pre-migration launcher can still install a new client package.
        parent.parent()?
    } else {
        return None;
    };
    (root.join(STATE).is_file() && root.join("BitWave.exe").is_file()).then(|| root.to_owned())
}

// A trial is acknowledged only after the UI has survived several frames.
// Unlocking Windows Hello or joining a room is not required.
pub fn heartbeat(ctx: &eframe::egui::Context) {
    use std::{sync::OnceLock, time::Instant};
    static TRIAL: OnceLock<Option<(Instant, String, PathBuf)>> = OnceLock::new();
    static SENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if SENT.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let Some((start, nonce, root)) = TRIAL.get_or_init(|| {
        Some((
            Instant::now(),
            std::env::var("BITWAVE_TRIAL").ok()?,
            engine_root()?,
        ))
    }) else {
        return;
    };
    if start.elapsed() >= Duration::from_secs(5) && acknowledge(root, nonce).is_ok() {
        SENT.store(true, std::sync::atomic::Ordering::Relaxed);
    } else {
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

fn acknowledge(root: &Path, nonce: &str) -> Result<()> {
    use std::io::Write;
    let mut tmp = tempfile::NamedTempFile::new_in(root)?;
    tmp.write_all(nonce.as_bytes())?;
    tmp.persist(root.join("ready"))?;
    Ok(())
}

pub fn install(defer: bool) -> Result<()> {
    use std::io::Write;
    let root = engine_root()
        .context("Spusť BitWave.exe z hlavní složky instalace nebo rozbaleného ZIPu.")?;
    let data = local()?;
    let verified = verify(&data)?;
    guard::transact(|trust| Ok(((), trust.admit(&verified, true)?)))?;
    let release = verified.release;
    ensure!(newer(&release.version), "Tato verze je už aktuální.");
    ensure!(!release.package.is_empty());
    let mut tmp =
        tempfile::NamedTempFile::new_in(&root).context("Do složky BitWave nelze zapisovat.")?;
    tmp.write_all(&data)?;
    tmp.as_file().sync_all()?;
    if defer {
        ensure!(engine_v1(), "Aktualizuj nejdřív spouštěč přes instalátor.");
        tmp.persist(root.join("install-on-start.bwupdate"))?;
        return Ok(());
    }
    cancel_queue()?;
    tmp.persist(root.join(NEXT))?;
    RESTARTING.store(true, std::sync::atomic::Ordering::Release);
    unsafe extern "C" {
        fn bw_quit_for_update();
    }
    unsafe { bw_quit_for_update() };
    Ok(())
}

pub async fn serve(
    conn: &Connection,
    keys: &crate::net::content::History,
    mut history: impl FnMut(
        Vec<[u8; 32]>,
        tokio::sync::oneshot::Sender<Option<std::sync::Arc<Vec<u8>>>>,
    ),
) {
    // Also learn revocations when a peer has no newer binary. Do not block
    // accepting the other side's request while waiting for its response.
    if !crate::store::EDITION {
        let peer = conn.clone();
        tokio::spawn(async move {
            let _ = timeout(Duration::from_secs(12), sync_keys(&peer)).await;
        });
    }
    while let Ok((mut send, mut recv)) = conn.accept_bi().await {
        let index = recv.id().index();
        let size = 32 * crate::net::archive::PAGE + crate::net::content::TAG;
        let request = timeout(Duration::from_secs(5), recv.read_to_end(size)).await;
        if matches!(&request,Ok(Ok(data)) if data.len()>=32+crate::net::content::TAG) {
            let Ok(Ok(bytes)) = request else { continue };
            let Ok(hash) = keys.read_request(index, bytes) else {
                continue;
            };
            let (tx, rx) = tokio::sync::oneshot::channel();
            history(hash, tx);
            if let Ok(Ok(Some(raw))) = timeout(Duration::from_secs(3), rx).await
                && let Ok(encrypted) = keys.reply(index, std::sync::Arc::unwrap_or_clone(raw))
            {
                let _ = send.set_priority(-5);
                let _ = timeout(Duration::from_secs(20), send.write_all(&encrypted)).await;
            }
            let _ = send.finish();
            continue;
        }
        // History uses the same streams. Only disable update traffic.
        if crate::store::EDITION {
            let _ = send.finish();
            continue;
        }
        if matches!(request,Ok(Ok(ref msg)) if msg==KEYS) {
            if let Ok(Ok(t)) = tokio::task::spawn_blocking(guard::snapshot).await
                && !t.chain.changes.is_empty()
                && let Ok(bytes) = serde_json::to_vec(&t.chain)
            {
                let _ = send.set_priority(-9);
                let _ = timeout(Duration::from_secs(8), send.write_all(&bytes)).await;
            }
            let _ = send.finish();
            continue;
        }
        if !providing() {
            let _ = send.finish();
            continue;
        }
        if matches!(request,Ok(Ok(ref msg)) if msg==VERSION || msg==INFO) {
            let extended = matches!(request,Ok(Ok(ref msg)) if msg==INFO);
            if let Ok(Ok((version, bytes))) = tokio::task::spawn_blocking(checked_local).await {
                let s = if extended {
                    format!("{version} {}", bytes.len())
                } else {
                    version.to_string()
                };
                let _ = send.write_all(s.as_bytes()).await;
            }
            let _ = send.finish();
            continue;
        }
        if !matches!(request,Ok(Ok(ref msg)) if msg==REQUEST) {
            continue;
        }
        let data = tokio::task::spawn_blocking(|| Some(checked_local().ok()?.1)).await;
        if let Ok(Some(bytes)) = data {
            let _ = send.set_priority(-10);
            let start = std::time::Instant::now();
            let rate = UPLOAD.load(Ordering::Acquire);
            let mut sent = 0;
            for block in bytes.chunks(32768) {
                if !providing()
                    || !matches!(
                        timeout(Duration::from_secs(30), send.write_all(block)).await,
                        Ok(Ok(()))
                    )
                {
                    break;
                }
                sent += block.len() as u64;
                throttle(start, sent, rate).await;
            }
        }
        let _ = send.finish();
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}
static POLICY_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn policy_revision() -> u64 {
    POLICY_REVISION.load(std::sync::atomic::Ordering::Acquire)
}
async fn sync_keys(conn: &Connection) -> Result<()> {
    let (mut send, mut recv) = conn.open_bi().await?;
    send.write_all(KEYS).await?;
    send.finish()?;
    let bytes = recv.read_to_end(MAX_POLICY).await?;
    if !bytes.is_empty() {
        let current = tokio::task::spawn_blocking(move || guard::import_chain(&bytes)).await??;
        POLICY_REVISION.fetch_max(current, std::sync::atomic::Ordering::AcqRel);
    }
    Ok(())
}
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
static PROVIDE: AtomicBool = AtomicBool::new(cfg!(test));
static MEDIA: AtomicBool = AtomicBool::new(false);
static UPLOAD: AtomicU64 = AtomicU64::new(0);
#[derive(Default, Serialize, Deserialize, PartialEq, Eq, Clone, Copy, Debug)]
pub enum Mode {
    Auto,
    #[default]
    Confirm,
    Notify,
    Manual,
}
#[derive(Serialize, Deserialize, PartialEq, Eq, Clone, Copy, Debug)]
#[serde(default)]
pub struct Settings {
    pub mode: Mode,
    pub share: bool,
    pub pause: bool,
    pub download: u32,
    pub upload: u32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Confirm,
            share: false,
            pause: true,
            download: 0,
            upload: 2,
        }
    }
}
impl Settings {
    fn path() -> Result<PathBuf> {
        Ok(crate::vault::root()?.join("updates.json"))
    }
    pub fn load() -> Result<Self> {
        let path = Self::path()?;
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        ensure!(path.metadata()?.len() < 8192);
        let s: Self = serde_json::from_slice(&fs::read(path)?)?;
        ensure!(s.download <= 64 && s.upload <= 64);
        Ok(s)
    }
    pub fn save(self) -> Result<()> {
        crate::vault::save_settings(&Self::path()?, &self)
    }
    pub fn apply(self, media: bool) {
        MEDIA.store(self.pause && media, Ordering::Release);
        UPLOAD.store(self.upload as u64, Ordering::Release);
        PROVIDE.store(self.share, Ordering::Release);
    }
}
fn providing() -> bool {
    PROVIDE.load(Ordering::Acquire) && !MEDIA.load(Ordering::Acquire)
}
#[derive(Default)]
pub struct Progress {
    pub paused: AtomicBool,
    pub cancel: AtomicBool,
    pub bytes: AtomicU64,
    pub sources: AtomicU64,
    pub total: AtomicU64,
    pub checking: AtomicBool,
}
impl Progress {
    async fn resume(&self) -> Result<()> {
        while self.paused.load(Ordering::Acquire) || MEDIA.load(Ordering::Acquire) {
            ensure!(!self.cancel.load(Ordering::Acquire), "Přenos zrušen.");
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        ensure!(!self.cancel.load(Ordering::Acquire), "Přenos zrušen.");
        Ok(())
    }
}
async fn throttle(start: std::time::Instant, sent: u64, rate: u64) {
    if rate != 0 {
        let wait = Duration::from_secs_f64(sent as f64 / (rate as f64 * 1048576.));
        if let Some(t) = wait.checked_sub(start.elapsed()) {
            tokio::time::sleep(t).await;
        }
    }
}
async fn receive(conn: &Connection, p: &Progress, cap: u32) -> Result<Vec<u8>> {
    let (mut send, mut recv) = conn.open_bi().await?;
    send.write_all(REQUEST).await?;
    send.finish()?;
    let mut data = Vec::new();
    let mut block = [0u8; 32768];
    let start = std::time::Instant::now();
    loop {
        p.resume().await?;
        let Some(n) = timeout(Duration::from_secs(12), recv.read(&mut block)).await?? else {
            break;
        };
        ensure!(data.len() + n <= LIMIT);
        data.extend_from_slice(&block[..n]);
        p.bytes.store(data.len() as u64, Ordering::Release);
        throttle(start, data.len() as u64, cap as u64).await;
    }
    ensure!(!data.is_empty(), "Člen nemá balíček k dispozici.");
    Ok(data)
}
const INFO: &[u8] = b"BITWAVE-BUE-INFO-2";
async fn offered(conn: &Connection) -> Result<(Version, u64)> {
    let _ = timeout(Duration::from_secs(4), sync_keys(conn)).await;
    for command in [INFO, VERSION] {
        let (mut send, mut recv) = conn.open_bi().await?;
        send.write_all(command).await?;
        send.finish()?;
        let Ok(data) = recv.read_to_end(128).await else {
            continue;
        };
        if data.is_empty() {
            continue;
        }
        let s = std::str::from_utf8(&data)?;
        let (v, len) = s.split_once(' ').unwrap_or((s, "0"));
        let size = len.parse()?;
        ensure!(size <= LIMIT as u64);
        return Ok((crate::bue_package::stable(v)?, size));
    }
    bail!("Člen nemá dostupné vydání.")
}
#[derive(Debug)]
pub enum Outcome {
    Current,
    Offered(Version),
    Stored(Version),
}
pub async fn check(
    connections: Vec<Connection>,
    p: Arc<Progress>,
    download: bool,
    cap: u32,
    allow_current: bool,
) -> Result<Outcome> {
    ensure!(
        !crate::store::EDITION,
        "Edice MSIX používá aktualizace Microsoft Storu."
    );
    let mut tasks = tokio::task::JoinSet::new();
    for conn in connections {
        tasks.spawn(async move {
            let (version, size) = timeout(Duration::from_secs(10), offered(&conn))
                .await
                .ok()?
                .ok()?;
            Some((version, size, conn))
        });
    }
    let mut offers = Vec::new();
    while let Some(answer) = tasks.join_next().await {
        if let Ok(Some(v)) = answer {
            offers.push(v);
        }
    }
    ensure!(
        !offers.is_empty(),
        "Žádný připojený člen nenabízí aktualizaci."
    );
    offers.sort_by(|a, b| b.0.cmp(&a.0));
    p.sources.store(offers.len() as u64, Ordering::Release);
    let mut last = None;
    for (version, size, conn) in offers {
        p.resume().await?;
        if !allow_current && !newer(&version) {
            continue;
        }
        if !download {
            return Ok(Outcome::Offered(version));
        }
        p.total.store(size, Ordering::Release);
        p.bytes.store(0, Ordering::Release);
        p.checking.store(false, Ordering::Release);
        let attempt = async {
            let bytes = timeout(Duration::from_secs(600), receive(&conn, &p, cap)).await??;
            p.resume().await?;
            p.checking.store(true, Ordering::Release);
            let expected = version.clone();
            tokio::task::spawn_blocking(move || {
                ensure!(
                    verify(&bytes)?.release.version == expected,
                    "Nesouhlasí verze balíčku."
                );
                store(&bytes)
            })
            .await??;
            Ok::<_, anyhow::Error>(())
        }
        .await;
        match attempt {
            Ok(()) => return Ok(Outcome::Stored(version)),
            Err(e) => last = Some(e),
        }
    }
    if let Some(e) = last {
        return Err(e);
    }
    Ok(Outcome::Current)
}
pub fn suspend() {
    MEDIA.store(true, Ordering::Release);
}
pub fn engine_v1() -> bool {
    engine_root().is_some() && std::env::var("BITWAVE_ENGINE_PROTOCOL").as_deref() == Ok("1")
}
pub fn queued() -> bool {
    engine_v1()
        && engine_root().is_some_and(|root| root.join("install-on-start.bwupdate").is_file())
}
pub fn cancel_queue() -> Result<()> {
    let path = engine_root()
        .context("Chybí spouštěč.")?
        .join("install-on-start.bwupdate");
    if path.try_exists()? {
        fs::remove_file(path)?;
    }
    Ok(())
}
pub fn repair() -> Result<()> {
    ensure!(engine_v1());
    let root = engine_root().unwrap();
    let data = load(&root.join("repair.bwupdate"))
        .context("Spusť instalátor stejné verze a zvol Opravit BitWave.")?;
    let v = verify(&data)?;
    ensure!(v.release.version == crate::bue_package::stable(CURRENT)?);
    guard::transact(|t| Ok(((), t.admit(&v, false)?)))?;
    RESTARTING.store(true, Ordering::Release);
    unsafe extern "C" {
        fn bw_quit_for_update();
    }
    REPAIR.store(true, Ordering::Release);
    unsafe { bw_quit_for_update() };
    Ok(())
}
static REPAIR: AtomicBool = AtomicBool::new(false);
pub fn repair_requested() -> bool {
    REPAIR.load(Ordering::Acquire)
}
pub fn notes() -> Option<String> {
    use std::io::Read;
    let (_, bytes) = checked_local().ok()?;
    let pkg = verify(&bytes).ok()?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(pkg.release.package)).ok()?;
    let mut data = Vec::new();
    zip.by_name("README.md")
        .ok()?
        .take(16384)
        .read_to_end(&mut data)
        .ok()?;
    let readme = String::from_utf8_lossy(&data);
    let (_, text) = readme.split_once("<!-- release -->")?;
    let (text, _) = text.split_once("<!-- /release -->")?;
    Some(text.trim().chars().take(1400).collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "microsoft-store")]
    #[tokio::test]
    async fn msix_has_no_external_update_channel() {
        assert!(engine_root().is_none());
        assert!(!queued() && local_version().is_none());
        for path in ["test.bwkeys", "test.bwupdate"] {
            let err = import(Path::new(path)).unwrap_err();
            assert!(err.to_string().contains("MSIX"));
        }
        let result = check(Vec::new(), Arc::new(Progress::default()), true, 0, true).await;
        assert!(result.unwrap_err().to_string().contains("MSIX"));
        assert!(install(true).is_err() && repair().is_err());
        assert!(!restart_requested());
    }

    #[test]
    fn supervised_paths_support_current_and_matching_legacy_version_only() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("versions").join("BitWave");
        fs::create_dir_all(&root)?;
        fs::write(root.join("BitWave.exe"), b"launcher")?;
        let current = root.join("current/BitWave.exe");
        assert!(installation_root(&current).is_none());
        fs::write(root.join(STATE), b"{}")?;
        assert_eq!(installation_root(&current), Some(root.clone()));
        let archive = root.join("versions");
        assert_eq!(
            installation_root(&archive.join(CURRENT).join("BitWave.exe")),
            Some(root)
        );
        assert!(installation_root(&archive.join("0.0.1/BitWave.exe")).is_none());
        Ok(())
    }

    #[test]
    fn update_names_and_legacy_lookup() -> Result<()> {
        for name in [PACKAGE, "nová verze.BWUPDATE", "1.bwkeys"] {
            assert!(is_package(Path::new(name)));
        }
        for name in [
            "bwupdate",
            "soubor.bwupdate.exe",
            "soubor.ozupdate",
            "BitWave.zip",
            "poznámka.ozupdate.bak",
        ] {
            assert!(!is_package(Path::new(name)));
        }
        let tmp = tempfile::tempdir()?;
        let exe = tmp.path().join("BitWave.exe");
        let primary = tmp.path().join(PACKAGE);
        assert!(bundled_file(&exe).is_none());
        assert!(cached_file(&primary).is_none());
        for name in [
            LEGACY_CACHE,
            "WaveRoom.ozupdate",
            "BitWave.ozupdate",
            PACKAGE,
        ] {
            let path = tmp.path().join(name);
            fs::write(&path, b"unsigned")?;
            assert_eq!(bundled_file(&exe), Some(path.clone()));
            assert_eq!(
                cached_file(&primary),
                Some(if name == PACKAGE {
                    path
                } else {
                    tmp.path().join(LEGACY_CACHE)
                })
            );
        }
        assert!(store_at(&[0; 100], &primary).is_err());
        assert_eq!(fs::read(primary)?, b"unsigned");
        Ok(())
    }

    #[test]
    fn rejects_unsigned_or_older() {
        assert!(verify(&[0; 100]).is_err());
        assert!(!newer(&Version::parse("0.1.0").unwrap()));
        assert!(!newer(&Version::parse(CURRENT).unwrap()));
    }
    #[test]
    #[ignore = "requires a packaged release in OZ_TEST_RELEASE"]
    fn check_signed_release() -> Result<()> {
        let mut bytes = load(Path::new(&std::env::var("OZ_TEST_RELEASE")?))?;
        let r = verify(&bytes)?.release;
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(r.package))?;
        for name in ["BitWave.exe", "media/BitWave.Media.dll"] {
            ensure!(archive.by_name(name)?.size() > 0);
        }
        assert_eq!(r.version.to_string(), CURRENT);
        let cache_dir = tempfile::tempdir()?;
        let old = cache_dir.path().join(LEGACY_CACHE);
        let primary = cache_dir.path().join(PACKAGE);
        fs::write(&old, &bytes)?;
        assert_eq!(store_at(&bytes, &primary)?, CURRENT);
        assert!(fs::read(&primary)? == bytes && fs::read(&old)? == bytes);
        if let Some(previous) = std::env::var_os("OZ_TEST_PREVIOUS") {
            let older = load(Path::new(&previous))?;
            ensure!(verify(&older)?.release.version < r.version);
            let fresh = tempfile::tempdir()?;
            let new = fresh.path().join(PACKAGE);
            let legacy = fresh.path().join(LEGACY_CACHE);
            fs::write(&legacy, &bytes)?;
            assert!(store_at(&older, &new).is_err() && !new.exists());
            fs::write(&legacy, &older)?;
            assert_eq!(store_at(&bytes, &new)?, CURRENT);
            assert!(fs::read(&new)? == bytes && fs::read(&legacy)? == older);
        }
        *bytes.last_mut().unwrap() ^= 1;
        assert!(verify(&bytes).is_err());
        Ok(())
    }
}
