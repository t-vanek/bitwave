//! Encrypted sender and receiver manifests. File data stays at the selected path.
//! Neither that path nor its parent directories are part of the chat message.
#[cfg(test)]
use super::CHUNK;
use super::{Lifetime, Meta, Validity, validate_name, validate_size};
use crate::{net::durable, vault};
use anyhow::{Context, Result, ensure};
use ring::digest::{self, SHA256};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, GetDriveTypeW, GetFileInformationByHandle,
};
use zeroize::Zeroizing;

#[path = "queue_store.rs"]
pub(crate) mod queue_store;

type Scope = [u8; 32];
const DOMAIN: &[u8] = b"BitWave/file-manifest/1\0";
const MAX_PATH_BYTES: usize = 64 * 1024;
// Leave room for the path, file identity, DPAPI and vault envelopes.
const MANIFEST_OVERHEAD: usize = MAX_PATH_BYTES + 10 * 1024 + vault::OVERHEAD;
// Part of the transfer format. Keep this fixed across vault format changes.
pub(super) const MAX_HASHES: usize = 4092 * 1024;
const _: () = assert!(MAX_HASHES * 32 + MANIFEST_OVERHEAD <= vault::MAX_BLOB_BYTES);
fn manifest_bound(meta: &Meta) -> usize {
    meta.blocks() as usize * 32 + MANIFEST_OVERHEAD
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut name = String::with_capacity(2 * bytes.len());
    for byte in bytes {
        write!(name, "{byte:02x}").unwrap();
    }
    name
}

fn binding(scope: &Scope, meta: &Meta) -> [u8; 32] {
    let mut key = digest::Context::new(&SHA256);
    key.update(DOMAIN);
    key.update(scope);
    key.update(&meta.token);
    key.update(&meta.hash);
    key.update(&meta.root);
    key.update(&meta.size.to_le_bytes());
    key.update(meta.name.as_bytes());
    // Old manifests have no validity suffix. The NUL separator cannot be a
    // character in a file name.
    if let Some(tag) = meta.validity.binding() {
        key.update(&[0]);
        key.update(&tag);
    }
    key.finish().as_ref().try_into().unwrap()
}

fn replica_key(scope: Scope, id: Scope, owner: Scope, meta: &Meta) -> Scope {
    let mut key = digest::Context::new(&SHA256);
    key.update(b"BitWave/file-replica/1\0");
    key.update(&id);
    key.update(&owner);
    key.update(&binding(&scope, meta));
    key.finish().as_ref().try_into().unwrap()
}

fn manifest(room: &Path, key: &Scope) -> PathBuf {
    room.join(format!("{}.dpapi", hex(key)))
}

fn open_dir(path: &Path, create: bool) -> Result<File> {
    if create {
        fs::create_dir_all(path)?;
    }
    // Hold each parent without delete sharing so that its name cannot be
    // replaced with a junction between checking and opening a child.
    let dir = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let info = dir.metadata()?;
    ensure!(
        info.is_dir() && info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        io::Error::new(io::ErrorKind::InvalidData, "Neplatná složka příloh.")
    );
    Ok(dir)
}

fn regular(path: &Path, sharing: u32) -> Result<(File, u64)> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(sharing)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let info = file.metadata()?;
    ensure!(
        info.is_file() && info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        io::Error::new(io::ErrorKind::InvalidData, "Vyber běžný soubor bez odkazu.")
    );
    Ok((file, info.len()))
}

fn source_path(path: &Path) -> Result<(&str, u8)> {
    let raw = path.to_str().context("Neplatná cesta k souboru.")?;
    let mut parts = path.components();
    let letter = match parts.next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Some(letter),
            _ => None,
        },
        _ => None,
    }
    .context("Vyber místní disk.")?;
    ensure!(
        matches!(parts.next(), Some(Component::RootDir))
            && parts.all(|p| matches!(p, Component::Normal(_)))
            && raw.len() <= MAX_PATH_BYTES
            && raw.bytes().filter(|&b| b == b':').count() == 1
            && !raw.contains('\0'),
        "Vyber soubor na místním disku bez alternativních datových proudů."
    );
    Ok((raw, letter))
}

fn pin_parents(path: &Path) -> Result<Vec<File>> {
    let (_, letter) = source_path(path)?;
    let drive = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: drive is a NUL-terminated drive root, live for this call.
    let kind = unsafe { GetDriveTypeW(drive.as_ptr()) };
    // DRIVE_REMOVABLE, DRIVE_FIXED, DRIVE_CDROM and DRIVE_RAMDISK.
    ensure!(matches!(kind, 2 | 3 | 5 | 6), "Vyber místní disk.");
    // Do not follow a junction substituted for a source directory between
    // transfers. Release these guards immediately once the file handle is open.
    let mut guards = Vec::new();
    let mut parents: Vec<_> = path.ancestors().skip(1).collect();
    while let Some(dir) = parents.pop() {
        guards.push(open_dir(dir, false)?);
    }
    Ok(guards)
}

fn original(path: &Path) -> Result<(File, u64)> {
    let _guards = pin_parents(path)?;
    regular(path, FILE_SHARE_READ)
}

// Use the very handle that was hashed or that will supply this block.
// Never identify a file just by path, size or content.
type FileId = [u8; 20];
fn file_id(file: &File) -> Result<FileId> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the live file handle and writable output outlive the call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    let mut bytes = [0; 20];
    let words = [
        info.dwVolumeSerialNumber,
        info.nFileIndexLow,
        info.nFileIndexHigh,
        info.ftCreationTime.dwLowDateTime,
        info.ftCreationTime.dwHighDateTime,
    ];
    for (part, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        part.copy_from_slice(&word.to_le_bytes());
    }
    Ok(bytes)
}

struct Origin {
    root: PathBuf,
    scope: Scope,
    key: Scope,
    id: FileId,
}

// If another process temporarily prevents the removal, fail closed for
// all cached readers and retry on the next access.
static PENDING: Mutex<BTreeSet<Scope>> = Mutex::new(BTreeSet::new());
const RETIRED: &str = "Původní soubor už není dostupný. Sdílení bylo ukončeno.";

impl Origin {
    fn retire(&self) {
        let removed = discard(&self.root, self.scope, Some(self.key)).is_ok();
        let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
        if removed {
            pending.remove(&self.key);
        } else {
            pending.insert(self.key);
        }
    }

    fn active(&self) -> Result<()> {
        let pending = PENDING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&self.key);
        if pending {
            self.retire();
            anyhow::bail!(RETIRED);
        }
        let room = self.root.join("attachments").join(hex(&self.scope));
        let info = manifest(&room, &self.key)
            .symlink_metadata()
            .context(RETIRED)?;
        ensure!(
            info.is_file() && info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            RETIRED
        );
        Ok(())
    }

    fn open(&self, path: &Path, expected_size: u64) -> Result<(File, u64)> {
        self.active()?;
        match original(path) {
            Ok((file, size)) => {
                if size != expected_size || file_id(&file)? != self.id {
                    self.retire();
                    anyhow::bail!(RETIRED);
                }
                Ok((file, size))
            }
            Err(error) => {
                // In particular a sharing violation or offline drive is not
                // evidence of a move. A missing entry or new link is.
                if error.downcast_ref::<io::Error>().is_some_and(|e| {
                    matches!(
                        e.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::InvalidData
                    )
                }) {
                    self.retire();
                    anyhow::bail!(RETIRED);
                }
                Err(error)
            }
        }
    }
}

fn check(cancel: &AtomicBool) -> Result<()> {
    ensure!(!cancel.load(Ordering::Acquire), "Odesílání bylo zrušeno.");
    Ok(())
}

pub fn import_with(
    scope: Scope,
    source: &Path,
    cancel: &AtomicBool,
    progress: impl Fn(u64),
    lifetime: Lifetime,
) -> Result<Meta> {
    import_with_at(&vault::root()?, scope, source, cancel, progress, || {
        lifetime.start()
    })
}

#[cfg(test)]
fn import_at(
    root: &Path,
    scope: Scope,
    source: &Path,
    cancel: &AtomicBool,
    progress: impl Fn(u64),
) -> Result<Meta> {
    import_with_at(root, scope, source, cancel, progress, Validity::default)
}

fn import_with_at(
    root: &Path,
    scope: Scope,
    source: &Path,
    cancel: &AtomicBool,
    progress: impl Fn(u64),
    start: impl FnOnce() -> Validity,
) -> Result<Meta> {
    check(cancel)?;
    let name = source
        .file_name()
        .and_then(|n| n.to_str())
        .context("Neplatný název souboru.")?;
    validate_name(name)?;
    let (mut input, size) = original(source)?;
    validate_size(size)?;
    let mut meta = Meta {
        name: name.to_owned(),
        size,
        token: rand::random(),
        hash: [0; 32],
        root: [0; 32],
        validity: Validity::default(),
    };
    let mut hash = digest::Context::new(&SHA256);
    let mut written = 0u64;
    let blocks = meta.blocks();
    let mut hashes = Vec::<[u8; 32]>::new();
    hashes.try_reserve_exact(blocks as usize)?;
    let mut buffer = Zeroizing::new(vec![0u8; meta.block_size()]);
    for index in 0..blocks {
        check(cancel)?;
        let len = meta.chunk_len(index).context("Chybná velikost bloku.")?;
        let block = &mut buffer[..len];
        input.read_exact(block)?;
        hash.update(block);
        hashes.push(digest::digest(&SHA256, block).as_ref().try_into()?);
        written += len as u64;
        progress(written);
    }
    ensure!(
        written == size && input.read(&mut [0])? == 0,
        "Soubor se změnil."
    );
    check(cancel)?;
    meta.hash = hash.finish().as_ref().try_into()?;
    meta.root = super::root(&hashes);
    meta.validity = start();

    let record = Record::sender(scope, &meta);
    record.save(root, &hashes, source, false, Some((&input, cancel)))?;
    Ok(meta)
}

struct Record<'a> {
    scope: Scope,
    key: Scope,
    meta: &'a Meta,
    receiver: bool,
}

impl<'a> Record<'a> {
    fn sender(scope: Scope, meta: &'a Meta) -> Self {
        Self {
            scope,
            key: binding(&scope, meta),
            meta,
            receiver: false,
        }
    }

    fn receiver(scope: Scope, id: Scope, owner: Scope, meta: &'a Meta) -> Self {
        Self {
            scope,
            key: replica_key(scope, id, owner, meta),
            meta,
            receiver: true,
        }
    }

    fn save(
        &self,
        root: &Path,
        hashes: &[Scope],
        path: &Path,
        partial: bool,
        sender: Option<(&File, &AtomicBool)>,
    ) -> Result<()> {
        self.meta.ensure_active()?;
        ensure!(
            !self.receiver || !self.meta.original_only(),
            "Soubor může sdílet pouze odesílatel."
        );
        let raw = source_path(path)?.0;
        if self.receiver {
            validate_name(&self.meta.name)?;
            ensure!(
                self.meta.chunk_len(0).is_some()
                    && hashes.len() == self.meta.blocks() as usize
                    && super::root(hashes) == self.meta.root,
                "Neplatné otisky bloků."
            );
            check_replica_path(path, partial)?;
            let _guards = pin_parents(path)?;
            // A live Partial owns an exclusive handle. Only inspect metadata
            // here. All reads reopen and authenticate the requested block.
            let info = path.symlink_metadata()?;
            ensure!(info.is_file() && info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0);
            blocks_available(self.meta, partial, info.len())?;
        }
        // Legacy layout is unchanged. The encrypted strict-mode sender
        // record additionally stores the identity of the file we just hashed.
        let mut plain = Zeroizing::new(Vec::with_capacity(52 + hashes.len() * 32 + raw.len()));
        plain.extend_from_slice(&self.key);
        plain.extend_from_slice(hashes.as_flattened());
        if self.receiver {
            plain.push(u8::from(partial));
        } else if self.meta.original_only() {
            let (input, _) = sender.context("Chybí původní soubor.")?;
            plain.extend_from_slice(&file_id(input)?);
        }
        plain.extend_from_slice(raw.as_bytes());
        let sealed = vault::protect(&plain, true)?;
        ensure!(
            sealed.len() <= manifest_bound(self.meta),
            "Neplatná velikost záznamu přílohy."
        );
        let _root = open_dir(root, true)?;
        let base = root.join("attachments");
        let _base = open_dir(&base, true)?;
        let room = base.join(hex(&self.scope));
        let _room = open_dir(&room, true)?;
        let mut tmp = tempfile::NamedTempFile::new_in(&room)?;
        tmp.write_all(&sealed)?;
        tmp.as_file().sync_all()?;
        let staged = tmp.into_temp_path();
        if let Some((_, cancel)) = sender {
            check(cancel)?;
        }
        self.meta.ensure_active()?;
        durable::publish(&staged, &manifest(&room, &self.key), self.receiver)
    }

    fn open(&self, root: &Path) -> Result<Source> {
        let meta = self.meta;
        meta.ensure_active()?;
        ensure!(
            !self.receiver || !meta.original_only(),
            "Soubor může sdílet pouze odesílatel."
        );
        validate_name(&meta.name)?;
        validate_size(meta.size)?;
        let _root = open_dir(root, false)?;
        let base = root.join("attachments");
        let _base = open_dir(&base, false)?;
        let room = base.join(hex(&self.scope));
        let _room = open_dir(&room, false)?;
        let (mut file, len) = regular(
            &manifest(&room, &self.key),
            FILE_SHARE_READ | FILE_SHARE_DELETE,
        )?;
        ensure!((1..=manifest_bound(meta) as u64).contains(&len));
        let mut sealed = vec![0; len as usize];
        file.read_exact(&mut sealed)?;
        let plain = Zeroizing::new(vault::protect(&sealed, false)?);
        let end = 32 + meta.blocks() as usize * 32;
        let start = end
            + if meta.original_only() {
                std::mem::size_of::<FileId>()
            } else {
                self.receiver as usize
            };
        ensure!(
            (start + 1..=start + MAX_PATH_BYTES).contains(&plain.len())
                && plain.starts_with(&self.key),
            "Záznam nepatří k požadovanému souboru."
        );
        let hashes = plain[32..end].as_chunks::<32>().0.to_vec();
        ensure!(
            super::root(&hashes) == meta.root,
            "Nesouhlasí otisky bloků."
        );
        let path = PathBuf::from(std::str::from_utf8(&plain[start..])?);
        let partial = if self.receiver {
            ensure!(plain[end] <= 1, "Neplatný stav přílohy.");
            let partial = plain[end] == 1;
            check_replica_path(&path, partial)?;
            partial
        } else {
            ensure!(path.file_name().and_then(|n| n.to_str()) == Some(meta.name.as_str()));
            false
        };
        let origin = if meta.original_only() {
            Some(Origin {
                root: root.to_owned(),
                scope: self.scope,
                key: self.key,
                id: plain[end..start].try_into()?,
            })
        } else {
            None
        };
        let source = Source {
            path,
            meta: meta.clone(),
            hashes,
            partial,
            origin,
        };
        let (_, size) = source.checked_file()?;
        blocks_available(meta, partial, size)?;
        Ok(source)
    }
}

fn check_replica_path(path: &Path, partial: bool) -> Result<()> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .context("Neplatný název souboru.")?;
    validate_name(name)?;
    if partial {
        ensure!(
            name.starts_with(".bitwave-") && name.ends_with(".bwpart"),
            "Neplatný pracovní soubor."
        );
    }
    Ok(())
}

fn blocks_available(meta: &Meta, partial: bool, bytes: u64) -> Result<u32> {
    if bytes == meta.size {
        return Ok(meta.blocks());
    }
    ensure!(partial && bytes < meta.size, "Velikost souboru se změnila.");
    Ok((bytes / meta.block_size() as u64) as u32)
}

pub struct Source {
    path: PathBuf,
    meta: Meta,
    hashes: Vec<[u8; 32]>,
    partial: bool,
    origin: Option<Origin>,
}

impl Source {
    fn checked_file(&self) -> Result<(File, u64)> {
        self.meta.ensure_active()?;
        match &self.origin {
            Some(origin) => origin.open(&self.path, self.meta.size),
            None => original(&self.path),
        }
    }

    pub fn confirm_origin(&self) -> Result<()> {
        self.meta.ensure_active()?;
        if let Some(origin) = &self.origin {
            origin.open(&self.path, self.meta.size)?;
        }
        Ok(())
    }

    pub fn hashes(&self) -> &[[u8; 32]] {
        &self.hashes
    }

    pub fn available(&self) -> u32 {
        // A cached full manifest can outlive a moved, locked or truncated
        // file. Verify accessibility without reading the payload.
        self.checked_file()
            .and_then(|(_, size)| blocks_available(&self.meta, self.partial, size))
            .unwrap_or(0)
    }

    pub fn read(&self, index: u32) -> Result<Vec<u8>> {
        let expected = self
            .meta
            .chunk_len(index)
            .context("Neplatné číslo bloku.")?;
        let wanted = self
            .hashes
            .get(index as usize)
            .context("Chybí otisk bloku.")?;
        let (mut file, size) = self.checked_file()?;
        ensure!(
            index < blocks_available(&self.meta, self.partial, size)?,
            "Blok ještě není dostupný."
        );
        file.seek(SeekFrom::Start(
            u64::from(index) * self.meta.block_size() as u64,
        ))?;
        let mut block = vec![0u8; expected];
        file.read_exact(&mut block)?;
        if digest::digest(&SHA256, &block).as_ref() != wanted {
            if let Some(origin) = &self.origin {
                origin.retire();
            }
            anyhow::bail!("Obsah souboru se změnil.");
        }
        self.meta.ensure_active()?;
        if let Some(origin) = &self.origin {
            origin.active()?;
        }
        Ok(block)
    }
}

pub fn open(scope: Scope, meta: &Meta) -> Result<Source> {
    Record::sender(scope, meta).open(&vault::root()?)
}

pub fn remember(
    scope: Scope,
    id: Scope,
    owner: Scope,
    meta: &Meta,
    hashes: &[Scope],
    path: &Path,
    partial: bool,
) -> Result<()> {
    Record::receiver(scope, id, owner, meta).save(&vault::root()?, hashes, path, partial, None)
}

pub fn replica(scope: Scope, id: Scope, owner: Scope, meta: &Meta) -> Result<Source> {
    Record::receiver(scope, id, owner, meta).open(&vault::root()?)
}

pub fn unshare(scope: Scope, id: Scope, owner: Scope, meta: &Meta) {
    if let Ok(root) = vault::root() {
        let _ = discard(&root, scope, Some(replica_key(scope, id, owner, meta)));
    }
}

pub fn remove(scope: Scope, meta: &Meta) {
    if let Ok(root) = vault::root() {
        let _ = discard(&root, scope, Some(binding(&scope, meta)));
    }
}

pub fn forget(scope: Scope) -> Result<()> {
    discard(&vault::root()?, scope, None)
}

fn discard(root: &Path, scope: Scope, key: Option<Scope>) -> Result<()> {
    let base = root.join("attachments");
    if !base.try_exists()? {
        return Ok(());
    }
    let _root = open_dir(root, false)?;
    let _base = open_dir(&base, false)?;
    let room = base.join(hex(&scope));
    if !room.try_exists()? {
        return Ok(());
    }
    if let Some(key) = key {
        let _room = open_dir(&room, false)?;
        let path = manifest(&room, &key);
        if path.try_exists()? {
            fs::remove_file(path)?;
        }
    } else {
        drop(open_dir(&room, false)?);
        fs::remove_dir_all(room)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn encrypted_manifests_work_beyond_the_win32_path_limit() -> Result<()> {
        use std::os::windows::ffi::OsStrExt;
        let temp = tempfile::tempdir()?;
        let mut root = temp.path().to_owned();
        while root.as_os_str().encode_wide().count() < 135 {
            root.push("dlouhý-profil");
        }
        let source = temp.path().join("čísla.bin");
        let content = b"BitWave";
        fs::write(&source, content)?;
        let scope = [11; 32];
        let meta = import_at(&root, scope, &source, &AtomicBool::new(false), |_| {})?;
        let sender = Record::sender(scope, &meta).open(&root)?;
        assert_eq!(sender.read(0)?, content);
        let receiver = Record::receiver(scope, [1; 32], [2; 32], &meta);
        let path = manifest(&root.join("attachments").join(hex(&scope)), &receiver.key);
        assert!(path.as_os_str().encode_wide().count() >= 260);
        let copy = temp.path().join("kopie.bin");
        fs::write(&copy, content)?;
        receiver.save(&root, sender.hashes(), &copy, false, None)?;
        receiver.save(&root, sender.hashes(), &copy, false, None)?;
        assert_eq!(receiver.open(&root)?.read(0)?, content);
        Ok(())
    }

    #[test]
    fn small_encrypted_manifest_is_bound_to_room_and_descriptor() -> Result<()> {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<Source>();
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let source = root.join("Žlutý soubor.bin");
        let mut data = vec![0x67; CHUNK * 2 + 19];
        data[CHUNK] = 0x13;
        fs::write(&source, &data)?;
        let scope = [11; 32];
        let count = Cell::new(0);
        let meta = import_at(root, scope, &source, &AtomicBool::new(false), |n| {
            assert!(n >= count.get());
            count.set(n)
        })?;
        assert_eq!(meta.size, count.get());
        assert_eq!(
            meta.hash.as_slice(),
            digest::digest(&SHA256, &data).as_ref()
        );
        let attached = Record::sender(scope, &meta).open(root)?;
        assert_eq!(attached.hashes().len(), 3);
        assert_eq!(attached.available(), 3);
        for (i, chunk) in data.chunks(CHUNK).enumerate() {
            assert_eq!(attached.read(i as u32)?, chunk);
            assert_eq!(
                attached.hashes()[i].as_slice(),
                digest::digest(&SHA256, chunk).as_ref()
            );
        }
        assert!(attached.read(3).is_err());
        let room = root.join("attachments").join(hex(&scope));
        let path = manifest(&room, &binding(&scope, &meta));
        assert_eq!(fs::read_dir(&room)?.count(), 1);
        let sealed = fs::read(&path)?;
        assert!(sealed.len() < 16 * 1024);
        let needle = source.to_str().unwrap().as_bytes();
        assert!(!sealed.windows(needle.len()).any(|s| s == needle));

        let mut other = meta.clone();
        other.token[0] ^= 0x13;
        fs::write(manifest(&room, &binding(&scope, &other)), &sealed)?;
        assert!(Record::sender(scope, &other).open(root).is_err());
        let scope2 = [22; 32];
        let other_room = root.join("attachments").join(hex(&scope2));
        fs::create_dir(&other_room)?;
        fs::write(manifest(&other_room, &binding(&scope2, &meta)), &sealed)?;
        assert!(Record::sender(scope2, &meta).open(root).is_err());
        fs::write(&path, &sealed[..sealed.len() / 2])?;
        assert!(Record::sender(scope, &meta).open(root).is_err());
        discard(root, scope, Some(binding(&scope, &meta)))?;
        assert!(!path.exists() && other_room.exists());
        discard(root, scope2, None)?;
        assert!(!other_room.exists());
        assert_eq!(fs::read(source)?, data);
        Ok(())
    }

    #[test]
    fn cached_source_rechecks_original_before_returning_data() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let source = root.join("original.bin");
        fs::write(&source, b"original")?;
        let scope = [33; 32];
        let meta = import_at(root, scope, &source, &AtomicBool::new(false), |_| {})?;
        let cached = Record::sender(scope, &meta).open(root)?;
        fs::write(&source, b"modified")?;
        assert!(cached.read(0).is_err());
        fs::write(&source, b"short")?;
        assert_eq!(cached.available(), 0);
        assert!(cached.read(0).is_err());
        fs::write(&source, b"original")?;
        assert_eq!(cached.available(), 1);
        assert_eq!(cached.read(0)?, b"original");
        fs::rename(&source, root.join("moved.bin"))?;
        assert_eq!(cached.available(), 0);
        assert!(cached.read(0).is_err());
        assert!(Record::sender(scope, &meta).open(root).is_err());
        Ok(())
    }

    #[test]
    fn accepts_local_absolute_paths_without_streams() {
        for path in [r"C:\a\file", r"\\?\D:\folder\file"] {
            assert!(source_path(Path::new(path)).is_ok());
        }
        for path in [
            r"C:file",
            r"dir\file",
            r"C:\a\..\file",
            r"\\host\share\file",
            r"\\.\pipe\file",
            r"C:\a.bin:stream",
            r"C:\test:ads\file",
        ] {
            assert!(source_path(Path::new(path)).is_err());
        }
    }

    #[test]
    fn canceled_import_never_publishes_and_empty_files_roundtrip() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let source = root.join("empty.txt");
        fs::write(&source, [])?;
        let scope = [44; 32];
        let cancel = AtomicBool::new(false);
        assert!(
            import_at(root, scope, &source, &cancel, |_| {
                cancel.store(true, Ordering::Release);
            })
            .is_err()
        );
        assert!(!root.join("attachments").exists());
        cancel.store(false, Ordering::Release);
        let meta = import_at(root, scope, &source, &cancel, |_| {})?;
        let attached = Record::sender(scope, &meta).open(root)?;
        assert_eq!(attached.hashes().len(), 1);
        assert!(attached.read(0)?.is_empty());
        assert!(attached.read(1).is_err());
        Ok(())
    }

    #[test]
    fn encrypted_replica_is_scoped_to_owner_document_and_room() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let original = root.join("original.bin");
        let downloaded = root.join("Přejmenováno.bin");
        let (scope, id, owner) = ([1; 32], [2; 32], [3; 32]);
        fs::write(&original, b"example")?;
        let meta = import_at(root, scope, &original, &AtomicBool::new(false), |_| {})?;
        let sender = Record::sender(scope, &meta);
        let source = sender.open(root)?;
        fs::copy(&original, &downloaded)?;
        let replica = Record::receiver(scope, id, owner, &meta);
        replica.save(root, source.hashes(), &downloaded, false, None)?;
        assert_eq!(replica.open(root)?.read(0)?, b"example");
        assert_ne!(replica.key, sender.key);
        let room = root.join("attachments").join(hex(&scope));
        let sealed = fs::read(manifest(&room, &replica.key))?;
        let path = downloaded.to_str().unwrap().as_bytes();
        assert!(!sealed.windows(path.len()).any(|s| s == path));
        let other = [4; 32];
        for wrong in [
            Record::receiver(scope, id, other, &meta),
            Record::receiver(scope, other, owner, &meta),
            Record::receiver(other, id, owner, &meta),
        ] {
            let other_room = root.join("attachments").join(hex(&wrong.scope));
            fs::create_dir_all(&other_room)?;
            fs::write(manifest(&other_room, &wrong.key), &sealed)?;
            assert!(wrong.open(root).is_err());
        }
        let cached = replica.open(root)?;
        fs::write(&downloaded, b"changed")?;
        assert!(cached.read(0).is_err());
        fs::write(&downloaded, b"small")?;
        assert_eq!(cached.available(), 0);
        assert!(cached.read(0).is_err());
        assert!(replica.open(root).is_err());
        discard(root, scope, Some(replica.key))?;
        assert!(!manifest(&room, &replica.key).exists());
        assert_eq!(sender.open(root)?.read(0)?, b"example");
        assert_eq!(fs::read(&downloaded)?, b"small");
        Ok(())
    }

    #[test]
    fn encrypted_manifest_above_one_hundred_gib_roundtrips_with_a_partial_replica() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let work = root.join(".bitwave-large.bwpart");
        let first = vec![8; CHUNK];
        fs::write(&work, &first)?;
        let mut meta = Meta {
            validity: Validity::default(),
            name: "large.bin".into(),
            size: (101 << 30) + 1,
            hash: [1; 32],
            token: [2; 32],
            root: [0; 32],
        };
        let mut hashes = vec![[3; 32]; meta.blocks() as usize];
        hashes[0] = digest::digest(&SHA256, &first).as_ref().try_into()?;
        meta.root = crate::files::root(&hashes);
        let record = Record::receiver([1; 32], [2; 32], [3; 32], &meta);
        record.save(root, &hashes, &work, true, None)?;
        let part = record.open(root)?;
        assert_eq!(part.available(), 1);
        assert_eq!(part.read(0)?, first);
        assert_eq!(part.hashes(), hashes);
        Ok(())
    }

    #[test]
    fn partial_replica_serves_only_whole_verified_blocks_and_can_be_replaced() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let source = root.join("data.bin");
        let work = root.join(".bitwave-test.bwpart");
        let final_path = root.join("saved.bin");
        let scope = [11; 32];
        let mut data = vec![0x67; CHUNK + 19];
        fs::write(&source, &data)?;
        let meta = import_at(root, scope, &source, &AtomicBool::new(false), |_| {})?;
        let sender = Record::sender(scope, &meta).open(root)?;
        let record = Record::receiver(scope, [1; 32], [2; 32], &meta);
        let hashes = sender.hashes();
        fs::write(&work, &data[..CHUNK - 1])?;
        assert!(record.save(root, hashes, &work, false, None).is_err());
        assert!(record.save(root, &[[0; 32]; 2], &work, true, None).is_err());
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&work)?;
        record.save(root, hashes, &work, true, None)?;
        drop(lock);
        let part = record.open(root)?;
        assert_eq!(part.available(), 0);
        assert!(part.read(0).is_err());
        fs::write(&work, &data[..CHUNK + 3])?;
        assert_eq!(part.available(), 1);
        assert_eq!(part.read(0)?, &data[..CHUNK]);
        assert!(part.read(1).is_err());
        fs::write(&work, &data)?;
        assert_eq!(part.available(), 2);
        assert_eq!(part.read(1)?, &data[CHUNK..]);
        data[CHUNK] ^= 1;
        fs::write(&work, &data)?;
        assert!(part.read(1).is_err());
        data[CHUNK] ^= 1;
        data.push(0);
        fs::write(&work, &data)?;
        assert_eq!(part.available(), 0);
        assert!(part.read(0).is_err());
        data.pop();
        fs::write(&work, &data)?;
        fs::rename(&work, &final_path)?;
        record.save(root, hashes, &final_path, false, None)?;
        assert_eq!(record.open(root)?.read(1)?, &data[CHUNK..]);
        Ok(())
    }

    #[test]
    fn missing_original_retires_all_readers_even_after_move_back() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let path = root.join("original.bin");
        let moved = root.join("renamed.bin");
        let scope = [71; 32];
        fs::write(&path, b"immutable")?;
        let meta = import_with_at(
            root,
            scope,
            &path,
            &AtomicBool::new(false),
            |_| {},
            || Validity::Original,
        )?;
        let sender = Record::sender(scope, &meta);
        let source = sender.open(root)?;
        let cached = sender.open(root)?;
        source.confirm_origin()?;
        assert_eq!(source.read(0)?, b"immutable");
        let replica = Record::receiver(scope, [1; 32], [2; 32], &meta);
        assert!(
            replica
                .save(root, source.hashes(), &path, false, None)
                .is_err()
        );
        assert!(replica.open(root).is_err());
        let locked = OpenOptions::new().read(true).share_mode(0).open(&path)?;
        assert!(source.confirm_origin().is_err());
        drop(locked);
        assert_eq!(source.available(), 1);
        assert_eq!(sender.open(root)?.read(0)?, b"immutable");
        fs::rename(&path, &moved)?;
        assert!(source.confirm_origin().is_err());
        fs::rename(&moved, &path)?;
        assert!(source.read(0).is_err());
        assert_eq!(cached.available(), 0);
        assert!(cached.confirm_origin().is_err());
        assert!(cached.read(0).is_err());
        assert!(sender.open(root).is_err());
        assert_eq!(fs::read(path)?, b"immutable");
        Ok(())
    }

    #[test]
    fn identical_content_in_another_file_cannot_reactivate_an_offer() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let path = root.join("original.bin");
        let moved = root.join("moved.bin");
        let scope = [72; 32];
        fs::write(&path, b"same bytes")?;
        let meta = import_with_at(
            root,
            scope,
            &path,
            &AtomicBool::new(false),
            |_| {},
            || Validity::Original,
        )?;
        let sender = Record::sender(scope, &meta);
        let source = sender.open(root)?;
        fs::rename(&path, &moved)?;
        fs::copy(&moved, &path)?;
        assert!(source.read(0).is_err());
        assert_eq!(fs::read(&path)?, b"same bytes");
        fs::rename(&path, root.join("copy.bin"))?;
        fs::rename(&moved, &path)?;
        assert!(sender.open(root).is_err());
        assert_eq!(fs::read(&path)?, b"same bytes");
        Ok(())
    }

    #[test]
    fn validity_is_bound_and_checked_for_cached_and_new_records() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let path = root.join("timed.bin");
        let scope = [73; 32];
        fs::write(&path, b"time")?;
        let mut meta = import_at(root, scope, &path, &AtomicBool::new(false), |_| {})?;
        let mut cached = Record::sender(scope, &meta).open(root)?;
        let legacy = binding(&scope, &meta);
        meta.validity = Validity::Original;
        assert_ne!(legacy, binding(&scope, &meta));
        meta.validity = Validity::Until(1);
        assert_ne!(legacy, binding(&scope, &meta));
        cached.meta.validity = Validity::Until(1);
        assert_eq!(cached.available(), 0);
        assert!(cached.confirm_origin().is_err());
        assert!(cached.read(0).is_err());
        assert!(Record::sender(scope, &meta).open(root).is_err());
        let replica = Record::receiver(scope, [3; 32], [4; 32], &meta);
        assert!(
            replica
                .save(root, cached.hashes(), &path, false, None)
                .is_err()
        );
        assert!(replica.open(root).is_err());
        Ok(())
    }
}
