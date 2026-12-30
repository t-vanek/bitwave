//! A resumable download stays beside the chosen destination. Keep the same
//! exclusive file handle from verification through publication.
#[cfg(test)]
use super::CHUNK;
use super::{Meta, root, validate_name};
use anyhow::{Context, Result, ensure};
use ring::digest::{self, SHA256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    mem::{offset_of, size_of},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::{Component, Path, PathBuf, Prefix},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicU32, Ordering},
    },
};
use windows_sys::Win32::{
    Foundation::{GENERIC_READ, GENERIC_WRITE},
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FILE_RENAME_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, FileDispositionInfo, FileRenameInfo, GetDriveTypeW,
        GetFileInformationByHandle, SetFileInformationByHandle,
    },
};

pub struct Partial {
    source: Arc<Source>,
    _zone: File,
    _parents: Vec<File>,
    path: PathBuf,
    destination: PathBuf,
    bytes: u64,
    digest: digest::Context,
}

struct Source {
    file: Mutex<Option<File>>,
    meta: Meta,
    verified: AtomicU32,
}

impl Source {
    fn with_file<T>(&self, f: impl FnOnce(&mut File) -> io::Result<T>) -> Result<T> {
        let mut guard = self.file.lock().unwrap_or_else(|e| e.into_inner());
        let file = guard.as_mut().context("Stahování již skončilo.")?;
        Ok(f(file)?)
    }

    fn close(&self) -> Option<File> {
        // A reader may already have upgraded its Weak. Revoke the handle
        // even in that case, waiting only for its current seek/read.
        self.verified.store(0, Ordering::Release);
        self.file.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        drop(self.source.close());
    }
}

/// Read-only access to the verified prefix during this particular download.
#[derive(Clone)]
pub struct Shared(Weak<Source>);

impl Shared {
    pub fn available(&self) -> u32 {
        self.0
            .upgrade()
            .map_or(0, |source| source.verified.load(Ordering::Acquire))
    }

    pub fn read(&self, index: u32, expected: [u8; 32]) -> Result<Vec<u8>> {
        let source = self.0.upgrade().context("Stahování již skončilo.")?;
        ensure!(
            index < source.verified.load(Ordering::Acquire),
            "Blok zatím není ověřený."
        );
        let len = source.meta.chunk_len(index).context("Neplatný blok.")?;
        let mut data = vec![0; len];
        source.with_file(|file| {
            file.seek(SeekFrom::Start(
                u64::from(index) * source.meta.block_size() as u64,
            ))?;
            file.read_exact(&mut data)
        })?;
        // Hash outside the cursor lock so the download can continue.
        ensure!(
            digest::digest(&SHA256, &data).as_ref() == expected,
            "Nesouhlasí kontrolní součet sdíleného bloku."
        );
        ensure!(
            index < source.verified.load(Ordering::Acquire),
            "Stahování již skončilo."
        );
        Ok(data)
    }
}

fn regular(file: &File, directory: bool) -> Result<()> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the live file handle and writable output outlive the call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    ensure!(
        info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0
            && (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) == directory
            && (directory || info.nNumberOfLinks == 1),
        "Vyber místní složku a soubor bez odkazů."
    );
    Ok(())
}

fn pin_parents(dest: &Path) -> Result<Vec<File>> {
    let mut parts = dest.components();
    let drive = match parts.next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => letter,
            _ => anyhow::bail!("Vyber místní disk."),
        },
        _ => anyhow::bail!("Vyber úplnou cestu k souboru."),
    };
    ensure!(
        matches!(parts.next(), Some(Component::RootDir))
            && parts.all(|part| matches!(part, Component::Normal(s) if s.to_str()
                .is_some_and(|s| !s.contains([':', '\0']) && !s.ends_with(['.', ' '])))),
        "Neplatná cesta ke stažení."
    );
    validate_name(
        dest.file_name()
            .and_then(|s| s.to_str())
            .context("Chybí název souboru.")?,
    )?;
    let root = [drive as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: root is a NUL-terminated drive root, including the backslash.
    let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
    ensure!(matches!(kind, 2 | 3), "Vyber místní nebo výměnný disk.");

    // Do not share DELETE until the final rename. Open ancestors in order
    // so an intermediate junction cannot redirect the following opens.
    let dirs: Vec<_> = dest
        .parent()
        .context("Chybí cílová složka.")?
        .ancestors()
        .collect();
    let mut pinned = Vec::with_capacity(dirs.len());
    for path in dirs.into_iter().rev() {
        let file = OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        regular(&file, true)?;
        pinned.push(file);
    }
    Ok(pinned)
}

fn key(dest: &Path, meta: &Meta) -> String {
    use std::fmt::Write;
    let mut h = digest::Context::new(&SHA256);
    h.update(b"BitWave/partial/1\0");
    if let Some(binding) = meta.validity.binding() {
        h.update(&binding);
    }
    h.update(&meta.token);
    h.update(&meta.root);
    h.update(&meta.hash);
    h.update(&meta.size.to_le_bytes());
    h.update(meta.name.as_bytes());
    h.update(&[0]);
    h.update(dest.as_os_str().as_encoded_bytes());
    let mut id = String::with_capacity(64);
    for byte in h.finish().as_ref() {
        write!(&mut id, "{byte:02x}").unwrap();
    }
    id
}

fn zone(path: &Path, id: &str, new: bool) -> Result<File> {
    let mut ads = path.as_os_str().to_owned();
    ads.push(":Zone.Identifier");
    // The marker distinguishes even a torn first block from an unrelated
    // file at the same path. Never truncate an unmarked file or stream.
    let tag = format!("[ZoneTransfer]\r\nZoneId=3\r\n[BitWave]\r\nDownload={id}\r\n");
    let mut stream = OpenOptions::new()
        .read(true)
        .write(new)
        .create_new(new)
        .share_mode(FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(ads)
        .context("Chybí označení stahování. Vyber jiný název nebo složku na NTFS.")?;
    if new {
        stream.write_all(tag.as_bytes())?;
        stream.sync_all()?;
    } else {
        let mut bytes = vec![0; tag.len()];
        ensure!(
            stream.metadata()?.len() == tag.len() as u64,
            "Neznámý pracovní soubor."
        );
        stream.read_exact(&mut bytes)?;
        ensure!(
            bytes == tag.as_bytes(),
            "Pracovní soubor patří jinému stahování."
        );
    }
    Ok(stream)
}

fn open_part(path: &Path, id: &str) -> Result<(File, File)> {
    let mut opts = OpenOptions::new();
    opts.read(true)
        .write(true)
        .access_mode(GENERIC_READ | GENERIC_WRITE | DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .share_mode(0);
    let (file, new) = match opts.create_new(true).open(path) {
        Ok(file) => (file, true),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            (opts.create_new(false).open(path)?, false)
        }
        Err(e) => return Err(e.into()),
    };
    regular(&file, false)?;
    match zone(path, id, new) {
        Ok(stream) => Ok((file, stream)),
        Err(error) => {
            if new {
                let info = FILE_DISPOSITION_INFO { DeleteFile: true };
                // SAFETY: discard only the handle created above, never a
                // pre-existing entry. No payload has yet been written.
                unsafe {
                    SetFileInformationByHandle(
                        file.as_raw_handle(),
                        FileDispositionInfo,
                        (&raw const info).cast(),
                        size_of::<FILE_DISPOSITION_INFO>() as u32,
                    );
                }
            }
            Err(error)
        }
    }
}

fn publish(file: &File, destination: &Path) -> Result<()> {
    let name: Vec<_> = destination.as_os_str().encode_wide().collect();
    ensure!(name.len() < 32768, "Příliš dlouhá cílová cesta.");
    let bytes = size_of::<FILE_RENAME_INFO>() + name.len() * 2;
    // The zeroed, pointer-aligned buffer leaves ReplaceIfExists false and
    // RootDirectory null. Supply the entire absolute path by byte length.
    let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
    let raw = storage.as_mut_ptr().cast::<u8>();
    // SAFETY: storage includes the header, UTF-16 name and terminator, and
    // is kept alive along with the exclusively held file for the call.
    let ok = unsafe {
        (*raw.cast::<FILE_RENAME_INFO>()).FileNameLength = (name.len() * 2) as u32;
        let tail = raw
            .add(offset_of!(FILE_RENAME_INFO, FileName))
            .cast::<u16>();
        std::ptr::copy_nonoverlapping(name.as_ptr(), tail, name.len());
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileRenameInfo,
            raw.cast(),
            bytes as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error()).context("Nelze uložit soubor bez přepsání cíle.");
    }
    Ok(())
}

impl Partial {
    pub fn open(
        destination: &Path,
        meta: &Meta,
        hashes: &[[u8; 32]],
        check: impl Fn() -> Result<()>,
        progress: impl Fn(u64),
    ) -> Result<Self> {
        check()?;
        meta.ensure_active()?;
        ensure!(
            meta.chunk_len(0).is_some()
                && hashes.len() == meta.blocks() as usize
                && root(hashes) == meta.root,
            "Neplatný seznam bloků souboru."
        );
        let parents = pin_parents(destination)?;
        match fs::symlink_metadata(destination) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
            Ok(_) => anyhow::bail!("Soubor již existuje. Vyber jiný název."),
        }
        let id = key(destination, meta);
        let path = destination.with_file_name(format!(".bitwave-{id}.bwpart"));
        let (mut file, zone) = open_part(&path, &id)?;
        let mut next = 0;
        let mut bytes = 0;
        let mut digest = digest::Context::new(&SHA256);
        let len = file.metadata()?.len();
        ensure!(
            len <= meta.size,
            "Neplatná velikost rozpracovaného souboru."
        );
        if len != 0 {
            let mut buffer = vec![0u8; meta.block_size()];
            for expected in hashes {
                check()?;
                let n = meta.chunk_len(next).context("Neplatná délka bloku.")?;
                if bytes + n as u64 > len {
                    break;
                }
                file.read_exact(&mut buffer[..n])?;
                if digest::digest(&SHA256, &buffer[..n]).as_ref() != expected {
                    break;
                }
                digest.update(&buffer[..n]);
                bytes += n as u64;
                next += 1;
                progress(bytes);
            }
            if bytes < len {
                check()?;
                file.set_len(bytes)?;
            }
        }
        Ok(Self {
            source: Arc::new(Source {
                file: Mutex::new(Some(file)),
                meta: meta.clone(),
                verified: AtomicU32::new(next),
            }),
            _zone: zone,
            _parents: parents,
            path,
            destination: destination.to_owned(),
            bytes,
            digest,
        })
    }

    pub fn next(&self) -> u32 {
        self.source.verified.load(Ordering::Acquire)
    }

    pub fn shared(&self) -> Shared {
        Shared(Arc::downgrade(&self.source))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn append(&mut self, data: &[u8], expected: [u8; 32]) -> Result<()> {
        self.source.meta.ensure_active()?;
        let next = self.next();
        ensure!(
            self.source.meta.chunk_len(next) == Some(data.len())
                && digest::digest(&SHA256, data).as_ref() == expected,
            "Nesouhlasí velikost nebo kontrolní součet bloku."
        );
        self.source.with_file(|file| {
            file.seek(SeekFrom::Start(self.bytes))?;
            file.write_all(data)
        })?;
        self.digest.update(data);
        self.bytes += data.len() as u64;
        self.source.verified.store(next + 1, Ordering::Release);
        Ok(())
    }

    #[cfg(test)]
    pub fn finish(self) -> Result<()> {
        self.finish_checked(|| Ok(()))
    }

    pub fn finish_checked(mut self, check: impl FnOnce() -> Result<()>) -> Result<()> {
        let next = self.next();
        let file = self.source.close().context("Stahování již skončilo.")?;
        let meta = &self.source.meta;
        let digest = std::mem::replace(&mut self.digest, digest::Context::new(&SHA256));
        ensure!(
            next == meta.blocks()
                && self.bytes == meta.size
                && file.metadata()?.len() == meta.size
                && digest.finish().as_ref() == meta.hash,
            "Soubor je neúplný nebo nesouhlasí jeho kontrolní součet."
        );
        regular(&file, false)?;
        file.sync_all()?;
        check()?;
        meta.ensure_active()?;
        publish(&file, &self.destination)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash(data: &[u8]) -> [u8; 32] {
        digest::digest(&SHA256, data).as_ref().try_into().unwrap()
    }

    fn fixture(data: &[u8]) -> (Meta, Vec<[u8; 32]>) {
        let mut hashes: Vec<_> = data.chunks(CHUNK).map(hash).collect();
        if hashes.is_empty() {
            hashes.push(hash(&[]));
        }
        let meta = Meta {
            validity: Default::default(),
            name: "Dovolená.zip".into(),
            size: data.len() as u64,
            token: [5; 32],
            root: root(&hashes),
            hash: hash(data),
        };
        (meta, hashes)
    }

    fn open(dest: &Path, meta: &Meta, hashes: &[[u8; 32]]) -> Result<Partial> {
        Partial::open(dest, meta, hashes, || Ok(()), |_| {})
    }

    fn temporary(dest: &Path, meta: &Meta) -> PathBuf {
        dest.with_file_name(format!(".bitwave-{}.bwpart", key(dest, meta)))
    }

    #[test]
    fn readers_only_see_verified_blocks_and_cannot_move_the_append_position() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dest = dir.path().join("stream.bin");
        let mut data = vec![3; 3 * CHUNK + 19];
        data[CHUNK..2 * CHUNK].fill(5);
        data[2 * CHUNK..].fill(7);
        let (meta, hashes) = fixture(&data);
        let mut p = open(&dest, &meta, &hashes)?;
        assert_eq!(p.path(), temporary(&dest, &meta));
        let shared = p.shared();
        assert_eq!(shared.available(), 0);
        assert!(shared.read(0, hashes[0]).is_err());
        p.append(&data[..CHUNK], hashes[0])?;
        assert!(p.append(&data[CHUNK..2 * CHUNK], hashes[0]).is_err());
        assert_eq!(shared.available(), 1);
        assert!(shared.read(1, hashes[1]).is_err());
        assert!(shared.read(0, hashes[1]).is_err());
        p.append(&data[CHUNK..2 * CHUNK], hashes[1])?;
        assert_eq!(shared.read(0, hashes[0])?, data[..CHUNK]);
        std::thread::scope(|scope| -> Result<()> {
            let reader = scope.spawn(|| -> Result<()> {
                for _ in 0..3 {
                    assert_eq!(shared.read(1, hashes[1])?, data[CHUNK..2 * CHUNK]);
                }
                Ok(())
            });
            p.append(&data[2 * CHUNK..3 * CHUNK], hashes[2])?;
            p.append(&data[3 * CHUNK..], hashes[3])?;
            reader.join().unwrap()
        })?;
        assert_eq!(shared.available(), 4);
        assert_eq!(shared.read(3, hashes[3])?, data[3 * CHUNK..]);
        p.finish()?;
        assert_eq!(shared.available(), 0);
        assert!(shared.read(1, hashes[1]).is_err());
        assert_eq!(fs::read(dest)?, data);
        Ok(())
    }

    #[test]
    fn old_readers_cannot_keep_a_handle_or_follow_a_resumed_download() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dest = dir.path().join("resume.bin");
        let (meta, hashes) = fixture(b"data");
        let mut p = open(&dest, &meta, &hashes)?;
        p.append(b"data", hashes[0])?;
        let stale = p.shared().clone();
        // Simulate a reader that obtained a strong reference just before drop.
        let in_flight = stale.0.upgrade().unwrap();
        drop(p);
        assert_eq!(stale.available(), 0);
        assert!(stale.read(0, hashes[0]).is_err());
        let p = open(&dest, &meta, &hashes)?;
        assert_eq!(p.shared().available(), 1);
        assert_eq!(p.shared().read(0, hashes[0])?, b"data");
        assert!(stale.read(0, hashes[0]).is_err());
        drop(in_flight);
        p.finish()
    }

    #[test]
    fn resumes_verified_prefix_and_marks_the_completed_download() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dest = dir.path().join("Příjem.zip");
        let data = vec![47; CHUNK + 25];
        let (meta, hashes) = fixture(&data);
        let mut p = open(&dest, &meta, &hashes)?;
        assert!(open(&dest, &meta, &hashes).is_err());
        p.append(&data[..CHUNK], hashes[0])?;
        p.source.with_file(|file| file.write_all(b"torn"))?;
        drop(p);
        assert!(!dest.exists());

        let seen = std::cell::Cell::new(0);
        let mut p = Partial::open(&dest, &meta, &hashes, || Ok(()), |n| seen.set(n))?;
        assert_eq!(seen.get(), CHUNK as u64);
        assert_eq!(p.next(), 1);
        assert_eq!(
            p.source.with_file(|file| file.metadata())?.len(),
            CHUNK as u64
        );
        assert_eq!(p.shared().available(), 1);
        assert!(p.shared().read(1, hashes[1]).is_err());
        assert!(p.append(&data[CHUNK..], hashes[0]).is_err());
        assert!(p.append(&[], hashes[1]).is_err());
        p.append(&data[CHUNK..], hashes[1])?;
        p.finish()?;
        assert_eq!(fs::read(&dest)?, data);
        let tag = fs::read_to_string(dir.path().join("Příjem.zip:Zone.Identifier"))?;
        assert!(tag.starts_with("[ZoneTransfer]\r\nZoneId=3\r\n"));
        assert!(!temporary(&dest, &meta).exists());
        Ok(())
    }

    #[test]
    fn cancellation_and_corruption_do_not_publish_data() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dest = dir.path().join("dokument.txt");
        let (meta, hashes) = fixture(b"data");
        let tmp = temporary(&dest, &meta);
        assert!(open(&dest, &meta, &[]).is_err());
        assert!(open(&dest, &meta, &[[0; 32]]).is_err());
        assert!(!tmp.exists());
        let p = open(&dest, &meta, &hashes)?;
        p.source.with_file(|file| file.write_all(b"oops"))?;
        drop(p);
        let stopped = std::cell::Cell::new(false);
        let cancel = || {
            ensure!(!stopped.replace(true), "cancel");
            Ok(())
        };
        assert!(Partial::open(&dest, &meta, &hashes, cancel, |_| {}).is_err());
        assert_eq!(fs::read(&tmp)?, b"oops");
        let p = open(&dest, &meta, &hashes)?;
        assert_eq!(p.next(), 0);
        assert_eq!(p.source.with_file(|file| file.metadata())?.len(), 0);
        assert!(p.finish().is_err());
        let mut bad = meta.clone();
        bad.hash = [0; 32];
        let mut p = open(&dest, &bad, &hashes)?;
        p.append(b"data", hashes[0])?;
        assert!(p.finish().is_err());
        assert!(temporary(&dest, &bad).exists());
        assert!(!dest.exists());
        Ok(())
    }

    #[test]
    fn never_replaces_an_existing_or_late_destination() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dest = dir.path().join("data.txt");
        let (meta, hashes) = fixture(b"test");
        let mut p = open(&dest, &meta, &hashes)?;
        p.append(b"test", hashes[0])?;
        fs::write(&dest, b"existing")?;
        assert!(p.finish().is_err());
        assert!(open(&dest, &meta, &hashes).is_err());
        assert_eq!(fs::read(&dest)?, b"existing");
        assert_eq!(fs::read(temporary(&dest, &meta))?, b"test");
        Ok(())
    }

    #[test]
    fn refuses_unrecognized_partials_links_and_alternate_streams() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dest = dir.path().join("data.txt");
        let (meta, hashes) = fixture(b"test");
        let tmp = temporary(&dest, &meta);
        fs::write(&tmp, b"x")?;
        assert!(open(&dest, &meta, &hashes).is_err());
        assert_eq!(fs::read(&tmp)?, b"x");
        let other = dir.path().join("other.txt");
        let p = open(&other, &meta, &hashes)?;
        p.source.with_file(|file| file.write_all(b"x"))?;
        drop(p);
        let link = dir.path().join("link.txt");
        fs::hard_link(temporary(&other, &meta), &link)?;
        assert!(open(&other, &meta, &hashes).is_err());
        assert!(open(&dir.path().join("link.txt:stream"), &meta, &hashes).is_err());
        assert_eq!(fs::read(link)?, b"x");
        Ok(())
    }

    #[test]
    fn zero_byte_download_requires_the_empty_block() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dest = dir.path().join("prázdný.txt");
        let (meta, hashes) = fixture(&[]);
        let mut p = open(&dest, &meta, &hashes)?;
        assert_eq!(p.next(), 0);
        p.append(&[], hashes[0])?;
        assert_eq!(p.shared().available(), 1);
        assert!(p.shared().read(0, hashes[0])?.is_empty());
        p.finish()?;
        assert_eq!(dest.metadata()?.len(), 0);
        Ok(())
    }

    #[test]
    fn large_offer_resumes_without_preallocating_payload() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dest = dir.path().join("archive.zip");
        let (mut meta, _) = fixture(b"");
        meta.size = 101 << 30;
        let first = vec![3; CHUNK];
        let mut hashes = vec![[9u8; 32]; meta.blocks() as usize];
        hashes[0] = hash(&first);
        meta.root = root(&hashes);
        assert_eq!(meta.chunk_len(meta.blocks() - 1), Some(CHUNK));
        let mut p = open(&dest, &meta, &hashes)?;
        assert_eq!(p.source.with_file(|file| file.metadata())?.len(), 0);
        p.append(&first, hashes[0])?;
        drop(p);
        let resumed = open(&dest, &meta, &hashes)?;
        assert_eq!(resumed.next(), 1);
        assert_eq!(resumed.shared().read(0, hashes[0])?, first);
        drop(resumed);
        meta.size += 1;
        assert!(open(&dest, &meta, &hashes).is_err());
        assert!(!dest.exists());
        Ok(())
    }
}
