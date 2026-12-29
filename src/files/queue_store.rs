//! Device-local intent only. Room history still authorizes each offer and
//! Partial::open rechecks every saved block before it can count as progress.
use super::{MAX_PATH_BYTES, Scope, hex, manifest, open_dir, regular, source_path};
use crate::{
    files::{Meta, validate_name},
    net::durable,
    vault,
};
use anyhow::{Context, Result, ensure};
use ring::digest::{self, SHA256};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};
use zeroize::Zeroizing;

pub(crate) const MAX: usize = 256;
const MAX_BLOB: usize = MAX * (MAX_PATH_BYTES + 2048) + 10 * 1024 + vault::OVERHEAD;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Record {
    pub id: Scope,
    pub meta: Meta,
    pub path: PathBuf,
    pub paused: bool,
}

fn validate(records: &[Record]) -> Result<()> {
    ensure!(records.len() <= MAX, "Fronta stahování je plná.");
    for row in records {
        row.meta.encode("")?;
        // Never open the destination during restore. Its drive may be offline.
        source_path(&row.path)?;
        validate_name(
            row.path
                .file_name()
                .and_then(|s| s.to_str())
                .context("Chybí název souboru.")?,
        )?;
    }
    Ok(())
}

fn binding(scope: Scope, owner: Scope) -> Scope {
    let mut hash = digest::Context::new(&SHA256);
    hash.update(b"BitWave/download-queue/1\0");
    hash.update(&scope);
    hash.update(&owner);
    hash.finish().as_ref().try_into().unwrap()
}

// Share the manifest layout for vault migration and deletion when forgetting
// the room. Keep every directory pinned through opening or publication.
fn location(root: &Path, scope: Scope, key: Scope, create: bool) -> Result<(PathBuf, [File; 3])> {
    let base = root.join("attachments");
    let room = base.join(hex(&scope));
    let guards = [
        open_dir(root, create)?,
        open_dir(&base, create)?,
        open_dir(&room, create)?,
    ];
    Ok((manifest(&room, &key), guards))
}

pub(crate) fn load(scope: Scope, owner: Scope) -> Result<Vec<Record>> {
    load_at(&vault::root()?, scope, owner)
}

fn load_at(root: &Path, scope: Scope, owner: Scope) -> Result<Vec<Record>> {
    let key = binding(scope, owner);
    let opened = location(root, scope, key, false)
        .and_then(|(path, _guards)| regular(&path, FILE_SHARE_READ | FILE_SHARE_DELETE));
    let (mut file, len) = match opened {
        Ok(pair) => pair,
        Err(e)
            if e.downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::NotFound) =>
        {
            return Ok(Vec::new());
        }
        Err(e) => return Err(e),
    };
    ensure!(
        (1..=MAX_BLOB as u64).contains(&len),
        "Neplatná velikost fronty stahování."
    );
    let mut sealed = vec![0; len as usize];
    file.read_exact(&mut sealed)?;
    let plain = Zeroizing::new(vault::protect(&sealed, false)?);
    let data = plain
        .strip_prefix(&key)
        .context("Fronta patří jiné místnosti nebo identitě.")?;
    let (mut records, tail) = postcard::take_from_bytes::<Vec<Record>>(data)?;
    ensure!(tail.is_empty(), "Neplatná data fronty stahování.");
    validate(&records)?;
    records.retain(|row| !row.meta.expired());
    Ok(records)
}

pub(crate) fn save(scope: Scope, owner: Scope, records: &[Record]) -> Result<()> {
    save_at(&vault::root()?, scope, owner, records)
}

fn save_at(root: &Path, scope: Scope, owner: Scope, records: &[Record]) -> Result<()> {
    validate(records)?;
    let key = binding(scope, owner);
    let plain = Zeroizing::new(postcard::to_allocvec(&(key, records))?);
    let sealed = vault::protect(&plain, true)?;
    ensure!(
        sealed.len() <= MAX_BLOB,
        "Fronta stahování je příliš velká."
    );
    let (path, _guards) = location(root, scope, key, true)?;
    // Commit even an empty queue so a canceled last item cannot reappear.
    durable::atomic(&path, &sealed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::Validity;
    use std::fs;

    fn item(n: u8, paused: bool) -> Record {
        Record {
            id: [n; 32],
            meta: Meta {
                validity: Validity::Original,
                name: format!("Snímek {n}.zip"),
                size: (20u64 << 30) + 7,
                hash: [3; 32],
                root: [4; 32],
                token: [5; 32],
            },
            path: PathBuf::from(format!(r"C:\Moje soubory\Záloha 📎 {n}.zip")),
            paused,
        }
    }

    #[test]
    fn file_queue_restores_order_pauses_and_scope_without_opening_destinations() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let (scope, owner) = ([1; 32], [2; 32]);
        assert!(load_at(root, scope, owner)?.is_empty());
        assert!(!root.join("attachments").exists());
        let mut expired = item(3, false);
        expired.meta.validity = Validity::Until(1_700_000_000_000);
        let rows = [item(1, false), item(2, true), expired];
        save_at(root, scope, owner, &rows)?;
        assert_eq!(load_at(root, scope, owner)?, rows[..2]);
        let (path, _) = location(root, scope, binding(scope, owner), false)?;
        let bytes = fs::read(&path)?;
        assert!(!bytes.windows(12).any(|s| s == b"Moje soubory"));
        for (room, who) in [(scope, [7; 32]), ([8; 32], owner)] {
            assert!(load_at(root, room, who)?.is_empty());
            let (other, _) = location(root, room, binding(room, who), true)?;
            fs::write(other, &bytes)?;
            assert!(load_at(root, room, who).is_err());
        }
        fs::write(path, &bytes[..bytes.len() / 2])?;
        assert!(load_at(root, scope, owner).is_err());
        Ok(())
    }

    #[test]
    fn file_queue_failed_replacement_preserves_last_committed_snapshot() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let (scope, owner) = ([1; 32], [2; 32]);
        let original = [item(1, true)];
        save_at(root, scope, owner, &original)?;
        let mut invalid = item(2, false);
        invalid.path = PathBuf::from(r"C:\target.bin:stream");
        assert!(save_at(root, scope, owner, &[invalid]).is_err());
        let mut invalid = item(3, false);
        invalid.meta.size = crate::files::LIMIT + 1;
        assert!(save_at(root, scope, owner, &[invalid]).is_err());
        durable::FAIL_RENAME.set(Some("dpapi"));
        assert!(save_at(root, scope, owner, &[]).is_err());
        assert_eq!(load_at(root, scope, owner)?, original);
        save_at(root, scope, owner, &[])?;
        assert!(load_at(root, scope, owner)?.is_empty());
        Ok(())
    }
}
