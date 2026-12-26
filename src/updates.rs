use anyhow::{Context, Result, bail, ensure};
use iroh::endpoint::Connection;
use ring::signature;
use semver::Version;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::timeout;
use velopack::{UpdateCheck, UpdateManager, VelopackAssetFeed, sources::FileSource};

const LIMIT: usize = 160 * 1024 * 1024;
pub const PACKAGE: &str = "BitWave.bwupdate";
const LEGACY_CACHE: &str = "Ozvena.ozupdate";
// The Velopack ID, publisher key and peer protocol are independent of the file name.
const REQUEST: &[u8] = b"OZ-UPDATE-1";
const VERSION: &[u8] = b"OZ-VERSION-1";
const PUBLIC: &[u8] = include_bytes!("publisher.bin");
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
struct Release<'a> {
    version: Version,
    feed: &'a [u8],
    package: &'a [u8],
    name: String,
}

// Signed bytes cover both the exact Velopack feed and the full package. Never
// let an unverified peer choose a filesystem path or a source for Velopack.
fn verify(data: &[u8]) -> Result<Release<'_>> {
    ensure!(
        (69..=LIMIT).contains(&data.len()),
        "Neplatná velikost balíčku."
    );
    let (sig, body) = data.split_at(64);
    signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, PUBLIC)
        .verify(body, sig)
        .map_err(|_| anyhow::anyhow!("Balíček nemá platný podpis vydavatele BitWave."))?;
    let n = u32::from_le_bytes(body[..4].try_into()?) as usize;
    ensure!(n < 65536 && 4 + n < body.len());
    let (feed, package) = body[4..].split_at(n);
    let parsed: VelopackAssetFeed = serde_json::from_slice(feed)?;
    ensure!(parsed.Assets.len() == 1);
    let asset = &parsed.Assets[0];
    let version = Version::parse(&asset.Version)?;
    let name = format!("Ozvena-{version}-full.nupkg");
    ensure!(
        asset.PackageId == "Ozvena"
            && asset.Type == "Full"
            && asset.FileName == name
            && asset.Size == package.len() as u64
    );
    Ok(Release {
        version,
        feed,
        package,
        name,
    })
}

pub fn is_package(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("bwupdate") || ext.eq_ignore_ascii_case("ozupdate")
        })
}

fn cache() -> Result<PathBuf> {
    #[cfg(test)]
    if let Some(path) = std::env::var_os("OZ_TEST_CACHE") {
        return Ok(path.into());
    }
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Chybí LOCALAPPDATA")?)
            .join("OzvenaP2P")
            .join(PACKAGE),
    )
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
    if let Some(path) = cached_file(&cache()?) {
        return load(&path);
    }
    let bundled =
        bundled_file(&std::env::current_exe()?).context("Zatím není uložen žádný balíček.")?;
    load(&bundled).context("Zatím není uložen žádný balíček.")
}
fn store(data: &[u8]) -> Result<String> {
    store_at(data, &cache()?)
}
fn store_at(data: &[u8], path: &Path) -> Result<String> {
    let release = verify(data)?;
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    if let Some(source) = cached_file(path)
        && let Ok(existing) = load(&source)
        && let Ok(old) = verify(&existing)
    {
        ensure!(
            old.version <= release.version,
            "Už je uložen novější balíček."
        );
        if source == path && old.version == release.version {
            return Ok(release.version.to_string());
        }
    }
    let file = tempfile::NamedTempFile::new_in(dir)?;
    fs::write(file.path(), data)?;
    file.persist(path)?;
    Ok(release.version.to_string())
}
pub fn import(path: &Path) -> Result<String> {
    store(&load(path)?)
}
pub fn local_version() -> Option<Version> {
    Some(verify(&local().ok()?).ok()?.version)
}
pub fn newer(version: &Version) -> bool {
    version > &Version::parse(CURRENT).unwrap()
}

fn stage<'a>(release: &Release<'a>, dir: &Path) -> Result<()> {
    fs::write(dir.join(&release.name), release.package)?;
    fs::write(dir.join("releases.win.json"), release.feed)?;
    Ok(())
}
pub fn install() -> Result<()> {
    let data = local()?;
    let release = verify(&data)?;
    ensure!(newer(&release.version), "Tato verze je už aktuální.");
    let temp = tempfile::tempdir()?;
    stage(&release, temp.path())?;
    let manager = UpdateManager::new(FileSource::new(temp.path()), None, None)
        .context("Nejdřív nainstaluj BitWave pomocí Setup.exe.")?;
    ensure!(manager.get_app_id() == "Ozvena");
    let UpdateCheck::UpdateAvailable(info) = manager.check_for_updates()? else {
        bail!("Novější verze není dostupná.")
    };
    manager.download_updates(&info, None)?;
    drop(temp);
    manager.apply_updates_and_restart(&*info)?;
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
        if matches!(request,Ok(Ok(ref msg)) if msg==VERSION) {
            if let Ok(Some(version)) = tokio::task::spawn_blocking(local_version).await {
                let _ = send.write_all(version.to_string().as_bytes()).await;
            }
            let _ = send.finish();
            continue;
        }
        if !matches!(request,Ok(Ok(ref msg)) if msg==REQUEST) {
            continue;
        }
        let data = tokio::task::spawn_blocking(|| {
            let bytes = local().ok()?;
            verify(&bytes).ok()?;
            Some(bytes)
        })
        .await;
        if let Ok(Some(bytes)) = data {
            let _ = send.set_priority(-10);
            let _ = timeout(Duration::from_secs(120), send.write_all(&bytes)).await;
        }
        let _ = send.finish();
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}
async fn receive(conn: &Connection) -> Result<Vec<u8>> {
    let (mut send, mut recv) = conn.open_bi().await?;
    send.write_all(REQUEST).await?;
    send.finish()?;
    let bytes = recv.read_to_end(LIMIT).await?;
    ensure!(!bytes.is_empty(), "Člen nemá balíček k dispozici.");
    Ok(bytes)
}
async fn offered(conn: &Connection) -> Result<Version> {
    let (mut send, mut recv) = conn.open_bi().await?;
    send.write_all(VERSION).await?;
    send.finish()?;
    Ok(Version::parse(std::str::from_utf8(
        &recv.read_to_end(128).await?,
    )?)?)
}

pub async fn fetch_best(connections: Vec<Connection>) -> Result<String> {
    let mut tasks = tokio::task::JoinSet::new();
    for conn in connections {
        tasks.spawn(async move {
            let version = timeout(Duration::from_secs(8), offered(&conn))
                .await
                .ok()?
                .ok()?;
            Some((version, conn))
        });
    }
    let mut offers = Vec::new();
    while let Some(answer) = tasks.join_next().await {
        if let Ok(Some(offer)) = answer {
            offers.push(offer);
        }
    }
    offers.sort_by(|a, b| b.0.cmp(&a.0));
    for (version, conn) in offers {
        if let Ok(received) = fetch(&conn, &version).await {
            return Ok(received);
        }
    }
    bail!("Žádný člen nenabízí dostupnou ověřenou aktualizaci.")
}
async fn fetch(conn: &Connection, version: &Version) -> Result<String> {
    let bytes = timeout(Duration::from_secs(130), receive(conn)).await??;
    let expected = version.clone();
    tokio::task::spawn_blocking(move || {
        ensure!(
            verify(&bytes)?.version == expected,
            "Nesouhlasí verze balíčku."
        );
        store(&bytes)
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn update_names_and_legacy_lookup() -> Result<()> {
        for name in [
            PACKAGE,
            "nová verze.BWUPDATE",
            "BitWave.ozupdate",
            "WaveRoom.OzUpdate",
        ] {
            assert!(is_package(Path::new(name)));
        }
        for name in [
            "bwupdate",
            "soubor.bwupdate.exe",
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
        let r = verify(&bytes)?;
        let temp = tempfile::tempdir()?;
        stage(&r, temp.path())?;
        assert_eq!(r.version.to_string(), CURRENT);
        let cache_dir = tempfile::tempdir()?;
        let old = cache_dir.path().join(LEGACY_CACHE);
        let primary = cache_dir.path().join(PACKAGE);
        fs::write(&old, &bytes)?;
        assert_eq!(store_at(&bytes, &primary)?, CURRENT);
        assert!(fs::read(&primary)? == bytes && fs::read(&old)? == bytes);
        if let Some(previous) = std::env::var_os("OZ_TEST_PREVIOUS") {
            let older = load(Path::new(&previous))?;
            ensure!(verify(&older)?.version < r.version);
            let fresh = tempfile::tempdir()?;
            let new = fresh.path().join(PACKAGE);
            let legacy = fresh.path().join(LEGACY_CACHE);
            fs::write(&legacy, &bytes)?;
            assert!(store_at(&older, &new).is_err() && !new.exists());
            fs::write(&legacy, &older)?;
            assert_eq!(store_at(&bytes, &new)?, CURRENT);
            assert!(fs::read(&new)? == bytes && fs::read(&legacy)? == older);
        }
        if let Some(portable) = std::env::var_os("OZ_TEST_PORTABLE") {
            let original = PathBuf::from(portable);
            let dir = tempfile::tempdir()?;
            let config = velopack::locator::create_config_from_root_dir(dir.path());
            fs::create_dir_all(&config.CurrentBinaryDir)?;
            fs::create_dir_all(&config.PackagesDir)?;
            fs::copy(original.join("Update.exe"), &config.UpdateExePath)?;
            let xml = fs::read_to_string(original.join("current/sq.version"))?;
            fs::write(&config.ManifestPath, xml.replace(CURRENT, "0.1.99"))?;
            let manager = UpdateManager::new(FileSource::new(temp.path()), None, Some(config))?;
            let UpdateCheck::UpdateAvailable(info) = manager.check_for_updates()? else {
                bail!("Velopack did not detect the new version")
            };
            manager.download_updates(&info, None)?;
            let pending = manager
                .get_update_pending_restart()
                .context("No staged package")?;
            assert_eq!(pending.Version, CURRENT);
            println!(
                "Velopack staged {} in isolated test installation",
                pending.Version
            );
        }
        *bytes.last_mut().unwrap() ^= 1;
        assert!(verify(&bytes).is_err());
        Ok(())
    }
}
