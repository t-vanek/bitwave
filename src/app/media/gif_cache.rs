//! Best-effort, per-profile cache of normalized GIFs. Index and bodies use the
//! profile's existing protection. Paths contain neither IDs nor query strings.
use crate::{net::durable, picture, vault};
use anyhow::{Result, ensure};
use std::{
    fs,
    io::Read,
    path::Path,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

const SLOTS: usize = 16;
const TTL: u64 = 7 * 24 * 60 * 60;
const INDEX: &str = "index.dpapi";
const TAG: &[u8] = b"BitWave/GIF/1\0";
type Entries = [Option<(String, u64)>; SLOTS];

// Serialize only local I/O. A clear invalidates writes from in-flight requests.
static GENERATION: Mutex<u64> = Mutex::new(0);
pub(super) fn begin() -> u64 {
    *GENERATION.lock().unwrap_or_else(|e| e.into_inner())
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn slot(n: usize) -> String {
    format!("{n:02}.dpapi")
}

fn protected(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut blob = Vec::new();
    vault::checked_open(path, false)?
        .take((limit + 1) as u64)
        .read_to_end(&mut blob)?;
    ensure!(blob.len() <= limit, "Neplatná velikost mezipaměti.");
    vault::protect(&blob, false)
}

fn index(dir: &Path) -> Result<Entries> {
    let path = dir.join(INDEX);
    if !path.try_exists()? {
        return Ok(Entries::default());
    }
    let bytes = protected(&path, 16384)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn remove(path: &Path) -> Result<()> {
    if path.try_exists()? {
        drop(vault::checked_open(path, false)?);
        fs::remove_file(path)?;
    }
    Ok(())
}

fn prune(dir: &Path, entries: &mut Entries, time: u64) {
    for (i, e) in entries.iter_mut().enumerate() {
        if e.as_ref()
            .is_some_and(|(_, stamp)| time.checked_sub(*stamp).is_none_or(|age| age >= TTL))
        {
            *e = None;
        }
        // Also remove orphaned slots from interrupted index writes.
        if e.is_none() {
            let _ = remove(&dir.join(slot(i)));
        }
    }
}

pub(super) fn get(root: &Path, id: &str) -> Option<Vec<u8>> {
    let _lock = GENERATION.lock().ok()?;
    let dir = root.join("gif-cache");
    let _parent = vault::checked_open(root, true).ok()?;
    let _guard = vault::checked_open(&dir, true).ok()?;
    let mut entries = index(&dir).ok()?;
    let old_count = entries.iter().flatten().count();
    prune(&dir, &mut entries, now());
    if entries.iter().flatten().count() != old_count {
        let _ = save_index(&dir, &entries);
    }
    let pos = entries
        .iter()
        .position(|e| e.as_ref().is_some_and(|(key, _)| key == id))?;
    let bytes = protected(&dir.join(slot(pos)), picture::LIMIT + 16384).ok()?;
    // A crash between publishing a slot and its index must never cause the
    // old ID to select the new content.
    let image = bytes
        .strip_prefix(TAG)?
        .strip_prefix(id.as_bytes())?
        .strip_prefix(&[0])?;
    if image.len() > picture::LIMIT || picture::format(image).is_err() {
        return None;
    }
    Some(image.to_vec())
}

pub(super) fn put(root: &Path, id: &str, image: &[u8], ticket: u64) {
    let Ok(lock) = GENERATION.lock() else { return };
    if ticket != *lock || crate::net::media_blocked() || image.len() > picture::LIMIT {
        return;
    }
    let _ = save(root, id, image, now());
}

fn save(root: &Path, id: &str, image: &[u8], time: u64) -> Result<()> {
    let _parent = vault::checked_open(root, true)?;
    let dir = root.join("gif-cache");
    if !dir.try_exists()? {
        fs::create_dir(&dir)?;
    }
    let _guard = vault::checked_open(&dir, true)?;
    let mut entries = index(&dir)?;
    prune(&dir, &mut entries, time);
    let pos = entries
        .iter()
        .position(|e| e.as_ref().is_some_and(|(key, _)| key == id))
        .or_else(|| entries.iter().position(Option::is_none))
        .unwrap_or_else(|| {
            (0..SLOTS)
                .min_by_key(|i| entries[*i].as_ref().map(|(_, t)| *t))
                .unwrap()
        });
    entries[pos] = Some((id.to_owned(), time));
    let bytes = [TAG, id.as_bytes(), &[0], image].concat();
    let data = vault::protect(&bytes, true)?;
    durable::atomic(&dir.join(slot(pos)), &data)?;
    save_index(&dir, &entries)
}
fn save_index(dir: &Path, entries: &Entries) -> Result<()> {
    let idx = vault::protect(&serde_json::to_vec(entries)?, true)?;
    durable::atomic(&dir.join(INDEX), &idx)
}

pub(in crate::app) fn clear() -> Result<()> {
    let mut generation = GENERATION.lock().unwrap_or_else(|e| e.into_inner());
    clear_at(&vault::root()?, &mut generation)
}

fn clear_at(root: &Path, generation: &mut u64) -> Result<()> {
    *generation = generation.wrapping_add(1);
    let dir = root.join("gif-cache");
    if !dir.try_exists()? {
        return Ok(());
    }
    let _parent = vault::checked_open(root, true)?;
    let _guard = vault::checked_open(&dir, true)?;
    remove(&dir.join(INDEX))?;
    for n in 0..SLOTS {
        remove(&dir.join(slot(n)))?;
    }
    Ok(())
}

#[test]
fn cache_is_bounded_protected_expires_and_clears_only_known_slots() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let data = picture::fixture(true);
    let dir = root.join("gif-cache");
    let time = now();
    for i in 0..=SLOTS {
        save(root, &format!("Gif{i}"), &data, time - 100 + i as u64)?;
    }
    assert!(get(root, "Gif0").is_none());
    assert_eq!(get(root, "Gif1").unwrap(), data);
    assert_eq!(fs::read_dir(&dir)?.count(), SLOTS + 1);
    assert!(!fs::read(dir.join(INDEX))?.windows(4).any(|s| s == b"Gif1"));
    assert!(
        !fs::read(dir.join(slot(1)))?
            .windows(6)
            .any(|s| s == b"GIF89a")
    );
    let mut e = index(&dir)?;
    prune(&dir, &mut e, time + TTL);
    assert!(e.iter().all(Option::is_none));
    assert!(get(root, "Gif1").is_none());
    Ok(())
}

#[test]
fn corrupt_slot_is_a_miss_and_other_files_are_untouched() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    save(root, "abc", &picture::fixture(true), now())?;
    let dir = root.join("gif-cache");
    fs::write(dir.join(slot(0)), b"invalid")?;
    fs::write(dir.join("notes.txt"), b"stay")?;
    assert!(get(root, "abc").is_none());
    let mut epoch = 42;
    clear_at(root, &mut epoch)?;
    assert_eq!(epoch, 43);
    assert!(!dir.join(slot(0)).exists() && !dir.join(INDEX).exists());
    assert!(dir.join("notes.txt").exists());
    Ok(())
}
