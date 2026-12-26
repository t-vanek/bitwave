//! Local store inventory. Only descend into BitWave's known directories.
//! The migration callback replaces each file atomically, never in place.
use anyhow::{Context, Result, ensure};
use std::fs::{self, File, OpenOptions};
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetFileInformationByHandle,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Item {
    Root,
    Keys,
    Chat,
    Import,
    Scratch,
    Dag,
    Posts,
    Blob,
    WriterLock,
}

impl Item {
    fn child(self, name: &str, directory: bool) -> Option<Self> {
        use Item::*;
        let name = name.to_ascii_lowercase();
        let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, ""));
        match self {
            Root => match name.as_str() {
                "wallet.dpapi" | "rooms.dpapi" | "rooms.tabs" | "rooms.ambience"
                | "rooms.folders" | "rooms.read" | "tcp-relays.dpapi" => Some(Blob),
                "epochs" | "identity-keys" | "friends" => Some(Keys),
                "chat" => Some(Chat),
                _ => None,
            },
            Keys if ext == "dpapi" => Some(Blob),
            Dag if matches!(ext, "idx" | "seg" | "ml32") => Some(Blob),
            Posts if matches!(ext, "body" | "ref" | "list") => Some(Blob),
            Chat if ext == "importing" => Some(Import),
            // Backup restore stages files in a private tempfile directory
            // before publishing the durable *.importing journal.
            Chat if directory && name.starts_with(".tmp") => Some(Import),
            Chat if ext.starts_with("work-") => Some(Scratch),
            Import if name == "manifest" => Some(Blob),
            Import if stem != "restore" => None,
            Scratch if stem != "next" => None,
            Chat | Scratch | Import => match ext {
                "dpapi" | "mirror" | "pin" | "pin2" | "resume" | "prune" | "scratch"
                | "savings" => Some(Blob),
                "dag" => Some(Dag),
                "posts" => Some(Posts),
                "dirty" => Some(WriterLock),
                _ => None,
            },
            _ => None,
        }
    }
}

fn check(attributes: u32, links: u32, directory: bool) -> Result<()> {
    ensure!(
        attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0
            && (attributes & FILE_ATTRIBUTE_DIRECTORY != 0) == directory
            && (directory || links == 1),
        "Převod vyžaduje místní soubory a složky bez odkazů."
    );
    Ok(())
}

fn checked_open(path: &Path, directory: bool) -> Result<File> {
    // Open the entry itself, including when it is a junction or symlink.
    // Keep parent directories open without delete sharing during the walk.
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .context("Soubor profilu není dostupný. Ukonči ostatní instance BitWave.")?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the File owns the live handle throughout this synchronous call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    check(info.dwFileAttributes, info.nNumberOfLinks, directory)?;
    Ok(file)
}

fn walk(dir: &Path, kind: Item, on_file: &mut impl FnMut(&Path) -> Result<()>) -> Result<()> {
    let _guard = checked_open(dir, true)?;
    // Do not enumerate a directory while the callback is replacing its files.
    let mut items = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let Some(next) = kind.child(
            &entry.file_name().to_string_lossy(),
            entry.file_type()?.is_dir(),
        ) else {
            continue;
        };
        items.push((entry.path(), next));
    }
    for (path, next) in items {
        match next {
            // A live writer holds .dirty exclusively. A stale empty marker
            // belongs to archive recovery and must never be encrypted.
            Item::WriterLock => {
                let file = checked_open(&path, false)?;
                ensure!(
                    file.metadata()?.len() == 0,
                    "Neplatná značka zápisu historie."
                );
            }
            Item::Blob => {
                drop(checked_open(&path, false)?);
                on_file(&path)?;
            }
            _ => walk(&path, next, on_file)?,
        }
    }
    Ok(())
}

pub(super) fn visit(root: &Path, mut on_file: impl FnMut(&Path) -> Result<()>) -> Result<()> {
    walk(root, Item::Root, &mut on_file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn inventory_covers_active_storage_and_interrupted_publication() -> Result<()> {
        let root = tempfile::tempdir()?;
        let expected = [
            "wallet.dpapi",
            "rooms.DPAPI",
            "rooms.tabs",
            "rooms.read",
            "rooms.ambience",
            "rooms.folders",
            "friends/user.dpapi",
            "tcp-relays.dpapi",
            "epochs/key.dpapi",
            "identity-keys/key.dpapi",
            "chat/a.dpapi",
            "chat/a.pin",
            "chat/a.pin2",
            "chat/a.mirror",
            "chat/a.savings",
            "chat/a.resume",
            "chat/a.prune",
            "chat/a.scratch",
            "chat/a.posts/b.body",
            "chat/a.posts/b.ref",
            "chat/a.posts/b.list",
            "chat/a.dag/b.seg",
            "chat/a.dag/b.idx",
            "chat/a.dag/b.ml32",
            "chat/a.importing/manifest",
            "chat/a.importing/restore.dpapi",
            "chat/a.importing/restore.dag/b.seg",
            "chat/a.importing/restore.posts/b.body",
            "chat/.tmpabc/restore.pin2",
            "chat/a.work-abc/next.mirror",
            "chat/a.work-abc/next.posts/b.ref",
            "chat/a.work-abc/next.dag/b.ml32",
        ];
        let skipped = [
            "endpoint.dpapi",
            "endpoint.configured",
            "vault.dpapi",
            "media.json",
            "notifications.json",
            "start.log",
            "BitWave.bwupdate",
            "backup.wrroom",
            "chat/a.dirty",
            "chat/a.importing/restore.dirty",
            "chat/a.posts/note.txt",
            "chat/other/unknown.dpapi",
            "identity-keys/other.txt",
        ];
        for name in expected.into_iter().chain(skipped) {
            let path = root.path().join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(&path, [])?;
        }
        let mut seen = BTreeSet::new();
        visit(root.path(), |path| {
            assert!(seen.insert(path.to_owned()));
            let staged = path.with_extension("test-temp");
            fs::write(&staged, [1])?;
            fs::rename(staged, path)?;
            Ok(())
        })?;
        assert_eq!(
            seen,
            expected.map(|n| root.path().join(n)).into_iter().collect()
        );
        for name in skipped {
            assert_eq!(root.path().join(name).metadata()?.len(), 0);
        }
        Ok(())
    }

    #[test]
    fn reject_links_type_mismatches_and_busy_archives() -> Result<()> {
        assert!(check(FILE_ATTRIBUTE_REPARSE_POINT, 1, false).is_err());
        assert!(
            check(
                FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY,
                1,
                true
            )
            .is_err()
        );
        assert!(check(FILE_ATTRIBUTE_DIRECTORY, 1, false).is_err());
        assert!(check(0, 1, true).is_err());
        let root = tempfile::tempdir()?;
        let chat = root.path().join("chat");
        fs::create_dir(&chat)?;
        let marker = chat.join("room.dirty");
        fs::write(&marker, [])?;
        let lock = OpenOptions::new().write(true).share_mode(0).open(&marker)?;
        assert!(visit(root.path(), |_| panic!("unexpected callback")).is_err());
        drop(lock);
        assert!(check(0, 2, false).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "requires permission to create a temporary NTFS hard link"]
    fn reject_actual_ntfs_hard_link() -> Result<()> {
        let root = tempfile::tempdir()?;
        let chat = root.path().join("chat");
        fs::create_dir(&chat)?;
        let original = root.path().join("other.bin");
        fs::write(&original, b"opaque")?;
        fs::hard_link(&original, chat.join("room.dpapi"))?;
        assert!(visit(root.path(), |_| panic!("unexpected callback")).is_err());
        assert_eq!(fs::read(original)?, b"opaque");
        Ok(())
    }

    #[test]
    fn callback_error_stops_walk_and_can_be_retried() -> Result<()> {
        let root = tempfile::tempdir()?;
        visit(root.path(), |_| panic!("empty profile"))?;
        fs::write(root.path().join("wallet.dpapi"), [])?;
        fs::write(root.path().join("rooms.dpapi"), [])?;
        let mut count = 0;
        assert!(
            visit(root.path(), |_| {
                count += 1;
                anyhow::bail!("simulated interruption")
            })
            .is_err()
        );
        assert_eq!(count, 1);
        visit(root.path(), |_| {
            count += 1;
            Ok(())
        })?;
        assert_eq!(count, 3);
        Ok(())
    }
}
