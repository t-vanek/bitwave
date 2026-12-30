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
    #[serde(default)]
    pub layout: Layout,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
}

// Old clients derive the engine root from versions/<version>. Keep that
// location only for the fallback across the first launcher upgrade.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    #[default]
    Legacy,
    Bridge,
    Current,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Transition {
    Stage(Slot),
    Rollback,
    Promote,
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
        self.check_in(&self.path(root)?)
    }
    fn check_in(&self, dir: &Path) -> Result<PathBuf> {
        plain(dir, true)?;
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
    pub fn active_dir(&self, root: &Path) -> PathBuf {
        match self.layout {
            Layout::Legacy => root.join("versions").join(&self.current.version),
            Layout::Bridge | Layout::Current => root.join("current"),
        }
    }
    pub fn checked_app(&self, root: &Path) -> Result<PathBuf> {
        ensure!(self.transition.is_none(), "Probíhá přepnutí verze.");
        if self.layout == Layout::Legacy {
            return self.current.checked_app(root);
        }
        self.current.check_in(&self.active_dir(root))
    }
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
        ensure!(s.layout != Layout::Bridge || s.previous.is_some());
        match &s.transition {
            Some(Transition::Stage(next)) => {
                ensure!(!s.trial && stable(&next.version)? > stable(&s.highest)?)
            }
            Some(Transition::Rollback) => ensure!(s.previous.is_some()),
            Some(Transition::Promote) => ensure!(s.layout == Layout::Legacy && !s.trial),
            None => (),
        }
        Ok(s)
    }
    pub fn save(&self, root: &Path) -> Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(root)?;
        tmp.write_all(&serde_json::to_vec(self)?)?;
        tmp.as_file().sync_all()?;
        let path = tmp.into_temp_path();
        publish(&path, &root.join(STATE), true)
    }
    fn commit(&mut self, root: &Path, next: Self) -> Result<()> {
        next.save(root)?;
        *self = next;
        Ok(())
    }
    fn begin(&mut self, root: &Path, transition: Transition) -> Result<()> {
        ensure!(self.transition.is_none());
        self.commit(
            root,
            Self {
                transition: Some(transition),
                ..self.clone()
            },
        )
    }
    // The intent is durable before either directory rename. On restart undo
    // incomplete staging, but finish a requested rollback or same-build move.
    pub fn recover(&mut self, root: &Path) -> Result<()> {
        let mut next = self.clone();
        let Some(intent) = next.transition.take() else {
            return Ok(());
        };
        let active = root.join("current");
        let retired = match intent {
            Transition::Stage(candidate) => {
                restore(
                    root,
                    &self.current,
                    self.layout == Layout::Legacy,
                    &candidate,
                )?;
                Some(candidate)
            }
            Transition::Rollback => {
                let old = next.previous.take().context("Chybí záložní verze.")?;
                let legacy = self.layout != Layout::Current;
                if self.layout == Layout::Legacy {
                    old.checked_app(root)?;
                } else {
                    restore(root, &old, legacy, &self.current)?;
                }
                next.layout = if legacy {
                    Layout::Legacy
                } else {
                    Layout::Current
                };
                next.current = old;
                next.trial = false;
                Some(self.current.clone())
            }
            Transition::Promote => {
                let archived = self.current.path(root)?;
                if archived.try_exists()? {
                    self.current.checked_app(root)?;
                    publish(&archived, &active, false)?;
                }
                self.current.check_in(&active)?;
                next.layout = if self.previous.is_some() {
                    Layout::Bridge
                } else {
                    Layout::Current
                };
                None
            }
        };
        self.commit(root, next)?;
        if let Some(slot) = retired {
            let _ = slot.retire(root);
        }
        Ok(())
    }
    pub fn promote(&mut self, root: &Path) -> Result<()> {
        if self.layout == Layout::Legacy {
            ensure!(
                !root.join("current").try_exists()?,
                "Složka current je obsazená."
            );
            self.checked_app(root)?;
            self.begin(root, Transition::Promote)?;
            self.recover(root)?;
        }
        Ok(())
    }
    pub fn rollback(&mut self, root: &Path) -> Result<()> {
        let old = self.previous.as_ref().context("Chybí záložní verze.")?;
        old.checked_app(root)
            .context("Nelze ověřit ani předchozí verzi.")?;
        if self.layout != Layout::Legacy {
            ensure!(
                !self.current.path(root)?.try_exists()?,
                "Cílová složka je obsazená."
            );
        }
        self.begin(root, Transition::Rollback)?;
        self.recover(root)?;
        engine::event(root, &self.current.version, "Obnovena předchozí verze");
        let _ = engine::record_exit(root, &self.current, false);
        Ok(())
    }
    pub fn stage(&mut self, root: &Path, release: Release<'_>) -> Result<()> {
        ensure!(
            !self.trial && release.version > stable(&self.highest)?,
            "Vyžadována novější verze."
        );
        self.checked_app(root)?;
        let active = root.join("current");
        let legacy = self.layout == Layout::Legacy;
        let destination = if legacy {
            active.clone()
        } else {
            root.join("versions").join(&self.current.version)
        };
        ensure!(!destination.try_exists()?, "Cílová složka je obsazená.");
        let slot = unpack(root, &release.version.to_string(), release.package)?;
        let candidate = slot.path(root)?;
        let next = Self {
            current: slot.clone(),
            highest: release.version.to_string(),
            previous: Some(self.current.clone()),
            trial: true,
            layout: if legacy {
                Layout::Bridge
            } else {
                Layout::Current
            },
            transition: None,
        };
        let obsolete = self.previous.clone();
        self.begin(root, Transition::Stage(slot))?;
        let result = (|| {
            if !legacy {
                publish(&active, &destination, false)?;
            }
            publish(&candidate, &active, false)?;
            next.checked_app(root)?;
            self.commit(root, next)
        })();
        if let Err(e) = result {
            self.recover(root)?;
            return Err(e);
        }
        if let Some(obsolete) = obsolete {
            let _ = obsolete.retire(root);
        }
        Ok(())
    }
}

fn restore(root: &Path, old: &Slot, legacy: bool, failed: &Slot) -> Result<()> {
    let active = root.join("current");
    let backup = old.path(root)?;
    if !legacy && !backup.try_exists()? {
        // Either the first rename never happened, or recovery already finished it.
        old.check_in(&active)?;
        return Ok(());
    }
    old.checked_app(root)?;
    if active.try_exists()? {
        plain(&active, true)?;
        publish(&active, &failed.path(root)?, false)?;
    }
    if !legacy {
        publish(&backup, &active, false)?;
    }
    Ok(())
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
