//! Same-volume publication. Stage and flush data first, then switch the name.
//! Space checks are advisory. A failed write must never authorize cleanup.
use super::*;
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Win32::Foundation::MAX_PATH;
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};
pub(super) const MIB: u64 = 1 << 20;
pub(super) const MARGIN: u64 = 32 * MIB;
#[cfg(test)]
thread_local! {
    pub(super) static TEST_SPACE:std::cell::Cell<Option<u64>>=const{std::cell::Cell::new(None)};
    pub(crate) static FAIL_RENAME:std::cell::Cell<Option<&'static str>>=const{std::cell::Cell::new(None)};
}
fn wide(path: &Path) -> Result<Vec<u16>> {
    let mut w: Vec<_> = path.as_os_str().encode_wide().collect();
    ensure!(!w.contains(&0), "Neplatná cesta.");
    w.push(0);
    Ok(w)
}

// MoveFileExW receives the raw UTF-16 paths, unlike std::fs operations
// which handle long Windows paths themselves. Resolve only the directory:
// the leaf can be a new name, or an existing entry to replace atomically.
fn move_path(path: &Path) -> Result<Vec<u16>> {
    let absolute;
    let path = if path.is_absolute() {
        path
    } else {
        absolute = std::path::absolute(path)?;
        &absolute
    };
    let encoded = wide(path)?;
    if encoded.len() <= MAX_PATH as usize
        || matches!(path.components().next(), Some(std::path::Component::Prefix(p)) if p.kind().is_verbatim())
    {
        return Ok(encoded);
    }
    let parent = path.parent().context("Chybí složka souboru.")?;
    let name = path.file_name().context("Chybí název souboru.")?;
    wide(&parent.canonicalize()?.join(name))
}

pub(super) fn available(dir: &Path) -> Result<u64> {
    #[cfg(test)]
    if let Some(n) = TEST_SPACE.get() {
        return Ok(n);
    }
    let mut w = wide(&dir.canonicalize()?)?;
    w.pop();
    if w.last() != Some(&92) {
        w.push(92)
    }
    w.push(0);
    let mut free = 0;
    // SAFETY: NUL-terminated directory, valid writable u64. Optional volume
    // totals are omitted. Use space available to this user, including quotas.
    if unsafe {
        GetDiskFreeSpaceExW(
            w.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error()).context("Nelze zjistit volné místo na disku.");
    }
    Ok(free)
}
pub(super) fn require(dir: &Path, bytes: u64) -> Result<()> {
    let free = available(dir)?;
    ensure!(
        free >= bytes,
        "Nedostatek místa. Potřeba alespoň {} MiB, dostupných {} MiB.",
        bytes.div_ceil(MIB),
        free / MIB
    );
    Ok(())
}
pub(crate) fn publish(from: &Path, to: &Path, replace: bool) -> Result<()> {
    #[cfg(test)]
    if let Some(ext) = FAIL_RENAME.get()
        && to.extension().is_some_and(|s| s == ext)
    {
        FAIL_RENAME.set(None);
        return Err(io::Error::from_raw_os_error(112).into());
    }
    let from = move_path(from)?;
    let to = move_path(to)?;
    let flags = MOVEFILE_WRITE_THROUGH
        | if replace {
            MOVEFILE_REPLACE_EXISTING
        } else {
            0
        };
    // SAFETY: the two UTF-16 buffers outlive the synchronous Win32 call.
    // Never use COPY_ALLOWED: a cross-volume copy is not an atomic switch.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags) } == 0 {
        return Err(io::Error::last_os_error()).context("Soubor nelze bezpečně uložit.");
    }
    Ok(())
}
pub(super) fn commit(tmp: tempfile::NamedTempFile, path: &Path) -> Result<()> {
    tmp.as_file().sync_all()?;
    let staged = tmp.into_temp_path();
    publish(&staged, path, true)
}
pub(crate) fn atomic(path: &Path, data: &[u8]) -> Result<()> {
    let dir = path.parent().context("Chybí složka souboru.")?;
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    commit(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn restore_can_move_a_directory_in_and_out_of_a_deep_profile() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let staging = temp.path().join("připraveno");
        fs::create_dir(&staging)?;
        fs::write(staging.join("archiv.dpapi"), b"history")?;
        let mut profile = temp.path().to_owned();
        while profile.as_os_str().encode_wide().count() < 280 {
            profile.push("uložené-místnosti");
        }
        fs::create_dir_all(&profile)?;
        let pending = profile.join("obnova");
        publish(&staging, &pending, false)?;
        assert!(!staging.exists());
        assert_eq!(fs::read(pending.join("archiv.dpapi"))?, b"history");
        publish(&pending, &staging, false)?;
        assert!(!pending.exists());
        assert_eq!(fs::read(staging.join("archiv.dpapi"))?, b"history");
        Ok(())
    }

    #[test]
    fn long_publication_preserves_no_clobber_and_replace() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut dir = temp.path().to_owned();
        while dir.as_os_str().encode_wide().count() < 280 {
            dir.push("uložené-soubory-červenec");
        }
        fs::create_dir_all(&dir)?;
        let first = dir.join("první.tmp");
        let second = dir.join("druhý.tmp");
        let target = dir.join("dokument.dpapi");
        fs::write(&first, b"one")?;
        fs::write(&second, b"two")?;
        publish(&first, &target, false)?;
        assert!(!first.exists());
        assert!(publish(&second, &target, false).is_err());
        assert_eq!(fs::read(&target)?, b"one");
        assert_eq!(fs::read(&second)?, b"two");
        publish(&second, &target, true)?;
        assert!(!second.exists());
        assert_eq!(fs::read(&target)?, b"two");
        atomic(&target, b"three")?;
        assert_eq!(fs::read(&target)?, b"three");
        Ok(())
    }
}
