//! Only the shared current-user profile is eligible. Never follow a saved file
//! transfer path or recursively remove an installation or a profile directory.
use super::*;
use std::io::Read;
use std::os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle};
use windows_sys::Win32::{
    Foundation::{GENERIC_READ, GENERIC_WRITE},
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_READONLY,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
        FileDispositionInfo, GetFileInformationByHandle, SetFileInformationByHandle,
    },
};
#[path = "../../vault/envelope.rs"]
mod envelope;
#[path = "../../vault/inventory.rs"]
mod inventory;
use inventory::Item;

const UNSAFE: &str =
    "Nelze bezpečně určit profil BitWave. / Cannot safely identify the BitWave profile.";
const LOCKED: &str = "Zavři všechny kopie BitWave včetně přenosné verze a zkontroluj přístup k profilu. / Close all BitWave copies including portable ones and check profile access.";
const KEYS: &str = "Odebrání klíčů BitWave z TPM a Windows Hello se nepodařilo ověřit. / Could not verify removal of BitWave keys from the TPM and Windows Hello.";
const EXTRA: &str = "Ve složce profilu zůstaly nerozpoznané soubory. / Unrecognized files remain in the profile folder.";

pub(crate) struct Outcome {
    pub(crate) leftovers: bool,
    pub(crate) warning: Option<String>,
}

pub(super) struct Prepared {
    path: PathBuf,
    lock: fs::File,
    directory: fs::File,
    _parents: Vec<fs::File>,
}

pub(super) fn prepare() -> Result<Option<Prepared>> {
    unsafe extern "C" {
        fn bue_local_app_data(out: *mut u16, len: u32) -> i32;
    }
    let mut buffer = [0u16; 260];
    // SAFETY: the shell API writes at most MAX_PATH characters into this buffer.
    let len = unsafe { bue_local_app_data(buffer.as_mut_ptr(), buffer.len() as u32) };
    ensure!(len > 0 && (len as usize) < buffer.len(), UNSAFE);
    let base = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..len as usize]));
    ensure!(
        std::env::var_os("LOCALAPPDATA").as_deref() == Some(base.as_os_str()),
        UNSAFE
    );
    prepare_at(&base)
}

// Hold each parent without delete sharing, and operate on the checked handle
// itself. A link, junction, hard-linked file, live writer or read-only file
// aborts preflight before any installation file is moved.
fn checked(path: &Path, directory: bool, create_lock: bool) -> Result<fs::File> {
    let file = fs::OpenOptions::new()
        .access_mode(if directory {
            FILE_READ_ATTRIBUTES
        } else if create_lock {
            GENERIC_READ | GENERIC_WRITE | DELETE
        } else {
            GENERIC_READ | DELETE
        })
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .share_mode(if directory {
            FILE_SHARE_READ | FILE_SHARE_WRITE
        } else {
            0
        })
        .write(create_lock)
        .create(create_lock)
        .truncate(false)
        .open(path)
        .with_context(|| format!("{LOCKED} {}", path.display()))?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file outlives this call and info is a writable output.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let attr = info.dwFileAttributes;
    ensure!(
        attr & FILE_ATTRIBUTE_REPARSE_POINT == 0
            && (attr & FILE_ATTRIBUTE_DIRECTORY != 0) == directory
            && (directory || (info.nNumberOfLinks == 1 && attr & FILE_ATTRIBUTE_READONLY == 0)),
        "{UNSAFE} {}",
        path.display()
    );
    Ok(file)
}

fn prepare_at(base: &Path) -> Result<Option<Prepared>> {
    ensure!(
        base.is_absolute()
            && base.components().count() > 2
            && !base
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir)),
        UNSAFE
    );
    let mut parents = Vec::new();
    for dir in base.ancestors().collect::<Vec<_>>().into_iter().rev() {
        parents.push(checked(dir, true, false)?);
    }
    let current = base.join("BitWave");
    let legacy = base.join("OzvenaP2P");
    let path = match (present(&current, true)?, present(&legacy, true)?) {
        (false, false) => return Ok(None),
        (true, false) => current,
        (false, true) => legacy,
        (true, true) => anyhow::bail!(
            "Existují dva profily BitWave. Zkontroluj obě složky před smazáním. / Two BitWave profiles exist. Review both folders before deletion."
        ),
    };
    let directory = checked(&path, true, false)?;
    let lock_path = path.join("profile.lock");
    if !present(&lock_path, false)? {
        // Older profiles can predate the lifetime lock. Never claim an
        // unrelated folder solely on the strength of its name.
        if fs::read_dir(&path)?.next().is_none() {
            return Ok(None);
        }
        ensure!(
            [
                "wallet.dpapi",
                "rooms.dpapi",
                "vault.dpapi",
                "endpoint.dpapi"
            ]
            .iter()
            .any(|name| path.join(name).is_file()),
            UNSAFE
        );
    }
    let lock = checked(&lock_path, false, true)?;
    walk(&path, Item::Root, false)?;
    Ok(Some(Prepared {
        path,
        lock,
        directory,
        _parents: parents,
    }))
}

fn child(kind: Item, name: &str, directory: bool) -> Option<Item> {
    let lower = name.to_ascii_lowercase();
    if kind == Item::Root
        && matches!(
            lower.as_str(),
            "vault.configured"
                | "vault.request"
                | "vault.lock"
                | "endpoint.dpapi"
                | "notifications.json"
                | "media.json"
                | "updates.json"
                | "media.before-migration.json"
                | "notifications.before-migration.json"
                | "updates.before-migration.json"
                | "logging.json"
                | "logging.last.json"
                | "logging.lock"
                | "bitwave.log"
                | "start.log"
                | "start.previous.log"
                | "bitwave.bwupdate"
                | "ozvena.ozupdate"
        )
    {
        return Some(Item::Blob);
    }
    let item = kind.child(name, directory)?;
    // Journal and key file stems are unpadded base64url 32-byte identifiers.
    // Avoid treating arbitrary documents with matching extensions as ours.
    if matches!(kind, Item::Keys | Item::Chat | Item::Dag | Item::Posts)
        && !(kind == Item::Chat && directory && name.starts_with(".tmp"))
    {
        let (stem, _) = name.rsplit_once('.')?;
        if stem.len() != 43
            || !stem
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        {
            return None;
        }
    }
    Some(item)
}

fn discard(file: &fs::File) -> Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: only a previously checked file handle is marked. No paths
    // are resolved again between validation and marking the file for deletion.
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&raw const info).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

// Two bounded-depth passes avoid one long-lived handle per message. The
// caller holds the root directory and the same session lock as the client.
fn walk(dir: &Path, kind: Item, erase: bool) -> Result<()> {
    let entries = fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if kind == Item::Root
            && (name.eq_ignore_ascii_case("vault.dpapi")
                || name.eq_ignore_ascii_case("wallet.dpapi"))
        {
            if !erase {
                checked(&path, false, false)?;
            }
            continue;
        }
        if kind == Item::Root && name.eq_ignore_ascii_case("Logs") && entry.file_type()?.is_dir() {
            let folder = checked(&path, true, false)?;
            for entry in fs::read_dir(&path)? {
                let entry = entry?;
                if entry.file_name().to_str().and_then(crate::journal::day).is_some() {
                    let log = checked(&entry.path(), false, false)?;
                    if erase { discard(&log)?; }
                }
            }
            if erase && fs::read_dir(&path)?.next().is_none() {
                drop(folder);
                fs::remove_dir(&path)?;
            }
            continue;
        }
        let Some(next) = child(kind, name, entry.file_type()?.is_dir()) else {
            continue;
        };
        let directory = !matches!(next, Item::Blob | Item::WriterLock);
        let handle = checked(&path, directory, false)?;
        if directory {
            walk(&path, next, erase)?;
            if erase && fs::read_dir(&path)?.next().is_none() {
                drop(handle);
                fs::remove_dir(&path)?;
            }
        } else if erase {
            discard(&handle).with_context(|| path.display().to_string())?;
        }
    }
    Ok(())
}

fn retire(id: &[u8; 16]) -> bool {
    unsafe extern "C" {
        fn bw_tpm_remove(id: *const u8) -> i32;
        fn bw_hello_remove(id: *const u8) -> i32;
    }
    // SAFETY: both existing bridges take a fixed 16-byte identifier, namespace
    // their keys to BitWave and the current user, and retain no pointer.
    let hello = unsafe { bw_hello_remove(id.as_ptr()) };
    let tpm = unsafe { bw_tpm_remove(id.as_ptr()) };
    hello == 0 && tpm == 0
}

fn read_binding(file: &fs::File) -> Result<[u8; 16]> {
    let mut sealed = Vec::new();
    file.take(8193).read_to_end(&mut sealed)?;
    ensure!(sealed.len() <= 8192, KEYS);
    Ok(envelope::decode(&package::protection::dpapi(&sealed, false)?)?.id)
}

impl Prepared {
    fn erase(self, remove_keys: impl FnOnce(&[u8; 16]) -> bool) -> Result<Option<String>> {
        let header = self.path.join("vault.dpapi");
        let configured = present(&self.path.join("vault.configured"), false)?;
        // Keep the identity file until the bulk cleanup succeeds.
        let wallet = self.path.join("wallet.dpapi");
        let identity = present(&wallet, false)?
            .then(|| checked(&wallet, false, false))
            .transpose()?;
        let binding = present(&header, false)?
            .then(|| checked(&header, false, false))
            .transpose()?;
        walk(&self.path, Item::Root, true)?;
        if let Some(wallet) = identity {
            discard(&wallet)?;
        }
        let retired = if let Some(file) = binding {
            let id = read_binding(&file);
            discard(&file)?;
            drop(file);
            id.is_ok_and(|id| remove_keys(&id))
        } else {
            !configured
        };
        discard(&self.lock)?;
        drop(self.lock);
        let extra = fs::read_dir(&self.path)?.next().is_some();
        drop(self.directory);
        if !extra {
            fs::remove_dir(&self.path)?;
        }
        let mut warnings = Vec::new();
        if !retired {
            warnings.push(KEYS);
        }
        if extra {
            warnings.push(EXTRA);
        }
        Ok((!warnings.is_empty())
            .then(|| format!("{}: {}", warnings.join(": "), self.path.display())))
    }
}

// Commit the optional deletion only after the installation transaction has
// succeeded. Never tell the user to retry uninstallation if only cleanup failed.
pub(super) fn finish(
    profile: Option<Prepared>,
    uninstall: impl FnOnce() -> Result<bool>,
) -> Result<Outcome> {
    let leftovers = uninstall()?;
    let warning = profile.and_then(|plan| {
        let path = plan.path.clone();
        plan.erase(retire).unwrap_or_else(|e| {
            Some(format!(
                "Některá data se nepodařilo odstranit. / Some data could not be removed. {}: {e:#}",
                path.display()
            ))
        })
    });
    Ok(Outcome { leftovers, warning })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::fresh;

    fn fixture(base: &Path) -> Result<PathBuf> {
        let root = base.join("BitWave");
        let id = "a".repeat(43);
        let room = "0".repeat(64);
        for name in [
            "wallet.dpapi",
            "rooms.dpapi",
            "rooms.favorites",
            "rooms.read",
            "rooms.folders",
            "rooms.ambience",
            "rooms.tabs",
            "rooms.drafts",
            "media.json",
            "notifications.json",
            "media.before-migration.json",
            "notifications.before-migration.json",
            "updates.before-migration.json",
            "endpoint.dpapi",
            "vault.request",
            "vault.lock",
            "profile.lock",
            "tcp-relays.dpapi",
            "klipy.dpapi",
            "spelling.dpapi",
            "compose.dpapi",
            "updates.json",
            "BitWave.log",
            "logging.json",
            "logging.last.json",
            "logging.lock",
            "Logs/BitWave_2026-12-30.log",
            "start.log",
            "start.previous.log",
            "BitWave.bwupdate",
            &format!("identity-keys/{id}.dpapi"),
            &format!("friends/{id}.dpapi"),
            &format!("epochs/{id}.dpapi"),
            &format!("chat/{id}.dpapi"),
            &format!("chat/{id}.custom"),
            &format!("chat/{id}.dag/{id}.ml32"),
            &format!("chat/{id}.posts/{id}.body"),
            &format!("chat/{id}.importing/manifest"),
            &format!("chat/{id}.work-{id}/next.dag/{id}.seg"),
            &format!("attachments/{room}/{room}.dpapi"),
        ] {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, b"fixture")?;
        }
        Ok(root)
    }

    #[test]
    fn opt_in_removes_only_profile_after_uninstall_commit() -> Result<()> {
        let (temp, root, _) = fresh()?;
        let base = temp.path().join("Local");
        let dir = fixture(&base)?;
        let state = State::read(&root)?;
        let other = [
            base.join("BitWaveUpdate/policy.dpapi"),
            base.join("Downloads/video.mp4"),
            base.join("archive.bwroom"),
        ];
        for path in &other {
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, b"keep")?;
        }
        let failed = finish(prepare_at(&base)?, || {
            remove_test_copy(&root, &state, || anyhow::bail!("cannot unregister"))
        });
        assert!(failed.is_err() && dir.join("wallet.dpapi").exists() && root.exists());
        let done = finish(prepare_at(&base)?, || {
            remove_test_copy(&root, &state, || {
                assert!(dir.join("wallet.dpapi").is_file());
                assert!(prepare_at(&base).is_err());
                Ok(())
            })
        })?;
        assert!(done.warning.is_none(), "{:?}", done.warning);
        assert!(!dir.exists() && !root.exists());
        assert!(prepare_at(&base)?.is_none());
        for path in other {
            assert_eq!(fs::read(path)?, b"keep");
        }
        Ok(())
    }

    #[test]
    fn default_keeps_profile_and_unknown_files_survive_explicit_cleanup() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path();
        let dir = fixture(base)?;
        let wallet = dir.join("wallet.dpapi");
        finish(None, || Ok(false))?;
        assert_eq!(fs::read(&wallet)?, b"fixture");
        let keep = ["my-backup.bwroom", "chat/family.dpapi", "friends/notes.txt"];
        for file in keep {
            fs::write(dir.join(file), b"keep")?;
        }
        let done = finish(prepare_at(base)?, || Ok(false))?;
        assert!(done.warning.unwrap().contains(EXTRA));
        assert!(!wallet.exists());
        for file in keep {
            assert_eq!(fs::read(dir.join(file))?, b"keep");
        }
        Ok(())
    }

    #[test]
    fn busy_or_linked_profile_fails_before_deletion() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path();
        let dir = fixture(base)?;
        for name in ["profile.lock", "vault.lock", "media.json"] {
            let held = fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(dir.join(name))?;
            assert!(prepare_at(base).is_err());
            drop(held);
            assert!(dir.join("wallet.dpapi").exists());
        }
        let outside = base.join("notes");
        fs::hard_link(dir.join("notifications.json"), &outside)?;
        assert!(prepare_at(base).is_err());
        assert_eq!(fs::read(outside)?, b"fixture");
        assert!(dir.join("rooms.dpapi").exists());
        Ok(())
    }

    #[test]
    fn resolves_legacy_profile_only_if_unambiguous() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path();
        let dir = fixture(base)?;
        let legacy = base.join("OzvenaP2P");
        fs::rename(&dir, &legacy)?;
        fs::create_dir(&dir)?;
        assert!(prepare_at(base).is_err());
        fs::remove_dir(&dir)?;
        fs::remove_file(legacy.join("profile.lock"))?;
        assert!(finish(prepare_at(base)?, || Ok(false))?.warning.is_none());
        assert!(!legacy.exists() && !dir.exists());
        fs::create_dir(&dir)?;
        fs::write(dir.join("media.json"), b"unrelated")?;
        assert!(prepare_at(base).is_err());
        assert!(dir.join("media.json").exists());
        Ok(())
    }

    #[test]
    fn reads_only_bound_key_id_and_reports_unavailable_or_damaged_binding() -> Result<()> {
        for case in 0..3 {
            let tmp = tempfile::tempdir()?;
            let dir = fixture(tmp.path())?;
            let header = envelope::Header {
                id: [27; 16],
                tpm: vec![1; 256],
                hello: vec![2; 256],
                pending: false,
                device: vec![3; 32 + envelope::OVERHEAD],
                recovery: vec![4; 32 + envelope::OVERHEAD],
                auth: vec![5; envelope::OVERHEAD],
            };
            let mut plain = envelope::FORMAT.to_vec();
            plain.extend(postcard::to_allocvec(&header)?);
            if case == 2 {
                plain.push(1);
            }
            fs::write(
                dir.join("vault.dpapi"),
                package::protection::dpapi(&plain, true)?,
            )?;
            let mut called = false;
            let warning = prepare_at(tmp.path())?.unwrap().erase(|id| {
                assert_eq!(*id, [27; 16]);
                called = true;
                case == 0
            })?;
            assert_eq!(called, case != 2);
            assert_eq!(warning.is_some(), case != 0);
            assert!(!dir.exists());
        }
        Ok(())
    }

    #[test]
    fn late_failure_reports_remaining_data_instead_of_success() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = fixture(tmp.path())?;
        let prepared = prepare_at(tmp.path())?;
        let _held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(dir.join("notifications.json"))?;
        let done = finish(prepared, || Ok(false))?;
        assert!(done.warning.unwrap().contains("Some data"));
        assert!(dir.join("wallet.dpapi").exists());
        Ok(())
    }
}
