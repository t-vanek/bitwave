use super::*;
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Read, Write};
use std::os::windows::{ffi::OsStrExt, fs::MetadataExt};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, GetDiskFreeSpaceExW, MOVEFILE_REPLACE_EXISTING,
    MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

pub const APP: &str = "BitWave.exe";
pub const MEDIA: &str = "media/BitWave.Media.dll";
pub const FILES: [&str; 7] = [
    APP,
    MEDIA,
    "README.md",
    "media/SpeexDSP-LICENSE.txt",
    "media/CPAL-LICENSE.txt",
    "media/NOTICE.md",
    "media/nnnoiseless-COPYING.txt",
];
const MAX_EXPANDED: u64 = 384 << 20;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    pub version: String,
    app: String,
    media: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub current: Slot,
    // Activation is monotonic even if health checks restore an older binary.
    pub highest: String,
    pub previous: Option<Slot>,
    pub trial: bool,
}
fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
pub fn plain(p: &Path, dir: bool) -> Result<()> {
    let m = fs::symlink_metadata(p)?;
    ensure!(
        m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
            && if dir { m.is_dir() } else { m.is_file() },
        "Neplatná cesta BitWave v {}.",
        p.display()
    );
    Ok(())
}
pub fn read_file(p: &Path, limit: u64) -> Result<Vec<u8>> {
    plain(p, false)?;
    let mut bytes = Vec::new();
    fs::File::open(p)?.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "Soubor je příliš velký.");
    Ok(bytes)
}
pub fn sha(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub fn publish(from: &Path, to: &Path, replace: bool) -> Result<()> {
    let flags = MOVEFILE_WRITE_THROUGH
        | if replace {
            MOVEFILE_REPLACE_EXISTING
        } else {
            0
        };
    // Both buffers live through the synchronous call. No cross-volume copying.
    if unsafe { MoveFileExW(wide(from).as_ptr(), wide(to).as_ptr(), flags) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
pub fn write_new(path: &Path, data: &[u8]) -> Result<()> {
    let mut f = fs::File::create_new(path)?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}
pub fn space(root: &Path, bytes: u64) -> Result<()> {
    let mut free = 0;
    let mut path = wide(root);
    path.pop();
    path.extend([92, 0]);
    if unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    ensure!(
        free >= bytes + (32 << 20),
        "Pro aktualizaci není dost volného místa."
    );
    Ok(())
}

impl Slot {
    // ZIP manifests use uppercase hex. Keep the original serialization for receipts.
    pub fn same_files(&self, other: &Self) -> bool {
        self.version == other.version
            && self.app.eq_ignore_ascii_case(&other.app)
            && self.media.eq_ignore_ascii_case(&other.media)
    }
    pub fn receipt(&self) -> Result<String> {
        Ok(policy::hash(&serde_json::to_vec(self)?))
    }
    fn path(&self, root: &Path) -> Result<PathBuf> {
        stable(&self.version)?;
        let versions = root.join("versions");
        plain(&versions, true)?;
        Ok(versions.join(&self.version))
    }
    pub fn checked_app(&self, root: &Path) -> Result<PathBuf> {
        let dir = self.path(root)?;
        plain(&dir, true)?;
        plain(&dir.join("media"), true)?;
        for (name, expected) in [(APP, &self.app), (MEDIA, &self.media)] {
            let bytes = read_file(&dir.join(name), MAX_EXPANDED)?;
            ensure!(
                sha(&bytes).eq_ignore_ascii_case(expected),
                "Nesouhlasí kontrolní součet souboru {name}."
            );
        }
        Ok(dir.join(APP))
    }

    // Only delete the files we installed. Never recursively follow a profile or junction.
    pub fn retire(&self, root: &Path) -> Result<()> {
        let dir = self.path(root)?;
        plain(&dir, true)?;
        plain(&dir.join("media"), true)?;
        for name in FILES {
            let path = dir.join(name);
            if path.try_exists()? {
                plain(&path, false)?;
                fs::remove_file(path)?;
            }
        }
        fs::remove_dir(dir.join("media"))?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}
impl State {
    pub fn read(root: &Path) -> Result<Self> {
        let s: Self = serde_json::from_slice(&read_file(&root.join(STATE), 8192)?)?;
        ensure!(stable(&s.highest)? >= stable(&s.current.version)?);
        if s.trial {
            ensure!(s.highest == s.current.version);
        }
        if let Some(old) = &s.previous {
            ensure!(stable(&old.version)? < stable(&s.current.version)?);
        }
        ensure!(!s.trial || s.previous.is_some());
        Ok(s)
    }
    pub fn save(&self, root: &Path) -> Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(root)?;
        tmp.write_all(&serde_json::to_vec(self)?)?;
        tmp.as_file().sync_all()?;
        let path = tmp.into_temp_path();
        publish(&path, &root.join(STATE), true)
    }
    pub fn rollback(&mut self, root: &Path) -> Result<()> {
        let old = self.previous.clone().context("Chybí záložní verze.")?;
        old.checked_app(root)
            .context("Nelze ověřit ani předchozí verzi.")?;
        let failed = self.current.clone();
        let recovered = Self {
            current: old,
            highest: self.highest.clone(),
            previous: None,
            trial: false,
        };
        recovered.save(root)?;
        engine::event(root, &failed.version, "Obnovena předchozí verze");
        let _ = engine::record_exit(root, &recovered.current, false);
        *self = recovered;
        let _ = failed.retire(root);
        Ok(())
    }
    pub fn stage(&mut self, root: &Path, release: Release<'_>) -> Result<()> {
        ensure!(
            !self.trial && release.version > stable(&self.highest)?,
            "Vyžadována novější verze."
        );
        self.current.checked_app(root)?;
        let slot = unpack(root, &release.version.to_string(), release.package)?;
        let next = Self {
            current: slot,
            highest: release.version.to_string(),
            previous: Some(self.current.clone()),
            trial: true,
        };
        next.save(root)?;
        if let Some(obsolete) = self.previous.take() {
            let _ = obsolete.retire(root);
        }
        *self = next;
        Ok(())
    }
}

pub fn unpack(root: &Path, version: &str, bytes: &[u8]) -> Result<Slot> {
    stable(version)?;
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    ensure!(archive.len() == FILES.len(), "Nesprávný počet souborů.");
    let mut seen = std::collections::BTreeSet::new();
    let mut total = 0u64;
    for i in 0..archive.len() {
        let f = archive.by_index(i)?;
        ensure!(
            FILES.contains(&f.name())
                && seen.insert(f.name().to_owned())
                && f.is_file()
                && !f.is_symlink()
                && !f.encrypted(),
            "Nepovolený soubor v balíčku."
        );
        total = total
            .checked_add(f.size())
            .context("Příliš velký archiv.")?;
        ensure!(f.size() > 0 && total <= MAX_EXPANDED);
    }
    space(root, total)?;
    let versions = root.join("versions");
    if !versions.try_exists()? {
        fs::create_dir(&versions)?;
    }
    plain(&versions, true)?;
    let tmp = tempfile::Builder::new()
        .prefix(".stage-")
        .tempdir_in(&versions)?;
    fs::create_dir(tmp.path().join("media"))?;
    let mut slot = Slot {
        version: version.into(),
        app: String::new(),
        media: String::new(),
    };
    for name in FILES {
        let file = archive.by_name(name)?;
        let size = file.size();
        let mut data = Vec::new();
        file.take(size + 1).read_to_end(&mut data)?;
        ensure!(data.len() as u64 == size);
        if matches!(name, APP | MEDIA) {
            ensure!(
                data.starts_with(b"MZ"),
                "Poškozená aplikace nebo knihovna videa."
            );
            if name == APP {
                slot.app = sha(&data)
            } else {
                slot.media = sha(&data)
            }
        }
        write_new(&tmp.path().join(name), &data)?;
    }
    let dest = slot.path(root)?;
    if dest.try_exists()? {
        // Retry after a power loss between the directory and pointer commits.
        slot.checked_app(root)
            .context("Ve složce cílové verze už jsou odlišná data.")?;
    } else {
        publish(tmp.path(), &dest, false)?;
    }
    Ok(slot)
}
