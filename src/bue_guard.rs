//! Account-wide update history lives outside the movable installation and chat profile.
//! Hold a file lock across read/check/commit. Corruption never resets the floor.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trust {
    pub chain: Chain,
    pub highest: String,
    digest: Option<String>,
    pub installed: String,
    pub rollback: Option<String>,
}
impl Trust {
    pub fn fresh(root: &Keys) -> Self {
        Self {
            chain: Chain {
                initial: root.clone(),
                changes: vec![],
            },
            highest: "0.0.0".into(),
            installed: "0.0.0".into(),
            rollback: None,
            digest: None,
        }
    }
    pub fn advance(&mut self, chain: &Chain) -> Result<bool> {
        ensure!(
            chain.extends(&self.chain),
            "Starší nebo nesouvisející seznam klíčů. Aktualizaci nelze přijmout."
        );
        if chain.head().generation == self.chain.head().generation {
            return Ok(false);
        }
        self.chain = chain.clone();
        Ok(true)
    }
    pub fn admit(&mut self, v: &Verified<'_>, stage: bool) -> Result<bool> {
        let version = &v.release.version;
        let highest = stable(&self.highest)?;
        ensure!(
            version >= &stable(env!("CARGO_PKG_VERSION"))? && version >= &highest,
            "Návrat ke starší aktualizaci byl odmítnut."
        );
        if stage {
            ensure!(
                version > &stable(&self.installed)?,
                "Tato verze již prošla instalací. Vyžadována novější oprava."
            );
        }
        if *version == highest
            && let Some(old) = &self.digest
        {
            ensure!(old == &v.digest, "Tato verze už má jiný ověřený obsah.");
        }
        let changed = self.advance(&v.chain)? || version > &highest || self.digest.is_none();
        self.highest = version.to_string();
        self.digest = Some(v.digest.clone());
        Ok(changed)
    }
    pub fn record_install(&mut self, version: &Version) -> Result<bool> {
        ensure!(
            version >= &stable(&self.installed)?,
            "Na tomto účtu již byla spuštěna novější verze BitWave."
        );
        if version == &stable(&self.installed)? {
            return Ok(false);
        }
        self.installed = version.to_string();
        self.rollback = None;
        if version > &stable(&self.highest)? {
            self.highest = version.to_string();
            self.digest = None;
        }
        Ok(true)
    }
}
fn directory() -> Result<PathBuf> {
    #[cfg(test)]
    {
        static DIR: std::sync::LazyLock<tempfile::TempDir> =
            std::sync::LazyLock::new(|| tempfile::tempdir().unwrap());
        Ok(DIR.path().to_owned())
    }
    #[cfg(not(test))]
    {
        let local = PathBuf::from(
            std::env::var_os("LOCALAPPDATA").context("Chybí cesta profilu Windows.")?,
        );
        ensure!(local.is_absolute());
        Ok(local.join("BitWaveUpdate").join(hash_id(anchor())))
    }
}
#[cfg(not(test))]
fn hash_id(root: &Keys) -> String {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    URL_SAFE_NO_PAD.encode(ring::digest::digest(
        &ring::digest::SHA256,
        root.id().as_bytes(),
    ))
}
fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
fn persist(dir: &Path, path: &Path, trust: &Trust) -> Result<()> {
    let sealed = protection::dpapi(&serde_json::to_vec(trust)?, true)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(&sealed)?;
    tmp.as_file().sync_all()?;
    let tmp = tmp.into_temp_path();
    if unsafe {
        MoveFileExW(
            wide(&tmp).as_ptr(),
            wide(path).as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
pub(super) fn transaction_at<T>(
    dir: &Path,
    root: &Keys,
    op: impl FnOnce(&mut Trust) -> Result<(T, bool)>,
) -> Result<T> {
    fs::create_dir_all(dir)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .truncate(false)
        .create(true)
        .open(dir.join("policy.lock"))?;
    lock.lock()?;
    let path = dir.join("policy.dpapi");
    let mut trust = if path.try_exists()? {
        let mut bytes = Vec::new();
        fs::File::open(&path)?
            .take((MAX_POLICY * 2 + 1) as u64)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= MAX_POLICY * 2);
        let t: Trust = serde_json::from_slice(&protection::dpapi(&bytes, false)?)?;
        ensure!(
            t.chain.initial == *root && stable(&t.highest)? >= stable(&t.installed)?,
            "Neplatný stav aktualizací."
        );
        t.chain.validate(root)?;
        t
    } else {
        ensure!(
            lock.metadata()?.len() == 0,
            "Chybí uložená historie aktualizací."
        );
        Trust::fresh(root)
    };
    let (result, dirty) = op(&mut trust)?;
    if dirty || !path.try_exists()? {
        persist(dir, &path, &trust)?;
    }
    if lock.metadata()?.len() == 0 {
        lock.set_len(1)?;
        lock.sync_all()?;
    }
    Ok(result)
}
pub fn transact<T>(op: impl FnOnce(&mut Trust) -> Result<(T, bool)>) -> Result<T> {
    transaction_at(&directory()?, anchor(), op)
        .context("Nelze ověřit historii zabezpečení aktualizací.")
}
pub fn snapshot() -> Result<Trust> {
    transact(|t| Ok((t.clone(), false)))
}
pub fn import_chain(bytes: &[u8]) -> Result<u64> {
    ensure!(bytes.len() <= MAX_POLICY);
    let chain: Chain = serde_json::from_slice(bytes)?;
    chain.validate(anchor())?;
    transact(|t| Ok((chain.head().generation, t.advance(&chain)?)))
}
