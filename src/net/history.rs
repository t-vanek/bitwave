use super::*;
use std::path::{Path, PathBuf};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};

pub mod ambience;
mod folders;
mod reads;
mod resume;
pub use folders::Folders;
pub use reads::Reads;
pub use resume::{Resume, Startup};

const FORMAT: &[u8] = b"WaveRoom/rooms/2\0";
// This bounds files on disk, including the outer device envelope. Existing
// indexes up to the previous DPAPI limit must remain readable after migration.
const MAX_INDEX: usize = 16 * 1024 * 1024 + crate::vault::OVERHEAD;
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Saved {
    pub title: String,
    pub code: String,
    pub pinned: bool,
    pub icon: String,
    // Legacy startup preference. Only used until the first local tab list is saved.
    pub auto: Option<String>,
    // Stored in the local index extension only, never in a shared room backup.
    #[serde(skip)]
    pub nickname: Option<String>,
}
impl Saved {
    pub fn valid(&self) -> bool {
        self.tag().is_some()
            && valid_name(&self.title)
            && self.nickname.as_deref().is_none_or(valid_name)
            && (self.icon.is_empty() || (valid_name(&self.icon) && self.icon.chars().count() <= 3))
            && self
                .auto
                .as_deref()
                .is_none_or(|name| self.code.starts_with("oz5-") && valid_name(name))
    }
    pub fn tag(&self) -> Option<nearby::Tag> {
        parse_ticket(&self.code).ok().map(|t| nearby::tag(&t))
    }
}

#[derive(Default)]
pub struct History {
    pub entries: Vec<Saved>,
    pub reads: Reads,
    pub resume: Resume,
    pub ambiences: ambience::Ambiences,
    pub folders: Folders,
    path: Option<PathBuf>,
    pub error: Option<String>,
}

// All local identity, history and room data pass through this gate. Bootstrap
// settings for the lock itself have to remain readable before opening it.
pub(crate) fn protect(input: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    crate::vault::protect(input, encrypt)
}

// DPAPI allocates the result with LocalAlloc. No machine-wide flag is set.
pub(crate) fn dpapi(input: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    let data = CRYPT_INTEGER_BLOB {
        cbData: input.len().try_into()?,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: data is readable for cbData bytes. Both synchronous calls only
    // read their input, and write the result into an initialized descriptor.
    let ok = unsafe {
        if encrypt {
            CryptProtectData(
                &data,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &data,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    ensure!(!out.pbData.is_null());
    // SAFETY: DPAPI returned cbData valid bytes, released exactly once below.
    unsafe {
        let result = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        if !encrypt {
            use zeroize::Zeroize;
            std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize).zeroize();
        }
        LocalFree(out.pbData.cast());
        Ok(result)
    }
}
pub(crate) fn save_bootstrap(path: &Path, plain: &[u8]) -> Result<()> {
    durable::atomic(path, &dpapi(plain, true)?)
}
impl History {
    pub fn load() -> Self {
        if cfg!(test) {
            return Self::default();
        }
        let Some(dir) = std::env::var_os("LOCALAPPDATA") else {
            return Self {
                error: Some("Chybí složka pro uložení místností.".into()),
                ..Default::default()
            };
        };
        let mut h = Self::open(PathBuf::from(dir).join("OzvenaP2P").join("rooms.dpapi"));
        if h.error.is_none()
            && let Err(e) = epoch::recover(&mut h)
        {
            h.error = Some(format!("Obnova změny přístupu selhala. {e}"));
        }
        h
    }
    pub(crate) fn open(path: PathBuf) -> Self {
        match Self::read(&path) {
            Ok(entries) => Self {
                resume: Resume::open(path.with_extension("tabs"), &entries),
                ambiences: ambience::Ambiences::open(path.with_extension("ambience")),
                folders: Folders::open(path.with_extension("folders"), &entries),
                reads: Reads::open(path.with_extension("read"), &entries),
                entries,
                path: Some(path),
                error: None,
            },
            Err(_) => Self {
                error: Some(
                    "Uložené místnosti nelze načíst. Původní soubor zůstává zachovaný.".into(),
                ),
                ..Default::default()
            },
        }
    }
    fn read(path: &Path) -> Result<Vec<Saved>> {
        if !path.try_exists()? {
            return Ok(Vec::new());
        }
        ensure!(path.metadata()?.len() <= MAX_INDEX as u64);
        let plain = protect(&std::fs::read(path)?, false)?;
        let entries: Vec<Saved> = if let Some(data) = plain.strip_prefix(FORMAT) {
            let (mut rows, tail) = postcard::take_from_bytes::<Vec<Saved>>(data)?;
            if tail.is_empty() {
                for row in &mut rows {
                    row.nickname = row.auto.clone();
                }
            } else {
                let (names, rest) = postcard::take_from_bytes::<Vec<Option<String>>>(tail)?;
                ensure!(rest.is_empty() && names.len() == rows.len());
                for (row, name) in rows.iter_mut().zip(names) {
                    ensure!(row.auto.is_none() || row.auto == name);
                    row.nickname = name;
                }
            }
            rows
        } else {
            let rows: Vec<(String, String)> = postcard::from_bytes(&plain)?;
            rows.into_iter()
                .map(|(title, code)| Saved {
                    title,
                    code,
                    ..Default::default()
                })
                .collect()
        };
        let mut seen = std::collections::BTreeSet::new();
        ensure!(
            entries.iter().all(|e| e.valid() && seen.insert(e.tag()))
                && entries.iter().filter(|e| e.auto.is_some()).count() <= 1
        );
        Ok(entries)
    }
    fn save(&mut self) {
        self.folders.refresh(&self.entries);
        if let Some(path) = &self.path {
            self.error = Self::persist(path, &self.entries)
                .err()
                .map(|_| "Změny místností se nepodařilo uložit na disk.".into());
        }
    }
    fn persist(path: &Path, entries: &[Saved]) -> Result<()> {
        let dir = path.parent().context("Chybí složka")?;
        std::fs::create_dir_all(dir)?;
        let mut plain = FORMAT.to_vec();
        plain.extend(postcard::to_allocvec(entries)?);
        plain.extend(postcard::to_allocvec(
            &entries.iter().map(|e| &e.nickname).collect::<Vec<_>>(),
        )?);
        let encrypted = protect(&plain, true)?;
        ensure!(encrypted.len() <= MAX_INDEX);
        durable::atomic(path, &encrypted)
    }
    pub fn remember(&mut self, code: String, title: Option<String>, name: Option<&str>) {
        let Some(key) = nearby::room_tag(&code) else {
            return;
        };
        let mut old = self
            .entries
            .iter()
            .find(|e| e.tag() == Some(key))
            .cloned()
            .unwrap_or_default();
        let title = title
            .filter(|n| valid_name(n))
            .or_else(|| (!old.title.is_empty()).then(|| old.title.clone()))
            .unwrap_or_else(|| nearby::label(key));
        self.entries.retain(|e| e.tag() != Some(key));
        if !cfg!(test)
            && let Some(room) = identity::room_id(&code)
            && let Err(e) = identity::label(room, &title)
        {
            self.error = Some(format!("Název místnosti nelze uložit. {e}"));
        }
        if let Some(name) = name.filter(|n| valid_name(n)) {
            old.nickname = Some(name.trim().to_owned());
            if old.auto.is_some() {
                old.auto = old.nickname.clone();
            }
        }
        self.entries.insert(0, Saved { code, title, ..old });
        self.save();
    }
    pub fn set_nickname(&mut self, code: &str, name: &str) -> Result<()> {
        ensure!(valid_name(name));
        let mut entries = self.entries.clone();
        let entry = entries
            .iter_mut()
            .find(|e| e.code == code)
            .context("Místnost není uložená.")?;
        entry.nickname = Some(name.to_owned());
        if entry.auto.is_some() {
            entry.auto = entry.nickname.clone();
        }
        self.replace(entries)
    }
    pub fn preferences(
        &mut self,
        code: &str,
        icon: String,
        pinned: bool,
        nickname: Option<String>,
    ) -> Result<()> {
        let mut entries = self.entries.clone();
        let pos = entries
            .iter()
            .position(|v| v.code == code)
            .context("Místnost není uložená.")?;
        let e = &mut entries[pos];
        e.icon = icon;
        e.pinned = pinned;
        e.nickname = nickname;
        if e.auto.is_some() {
            e.auto = e.nickname.clone();
        }
        ensure!(e.valid(), "Ikona může mít až tři znaky.");
        self.replace(entries)
    }
    pub(super) fn replace(&mut self, entries: Vec<Saved>) -> Result<()> {
        if let Some(path) = &self.path {
            Self::persist(path, &entries)?;
        } else {
            ensure!(cfg!(test), "Nelze zapsat seznam místností.");
        }
        self.entries = entries;
        self.folders.refresh(&self.entries);
        self.error = None;
        Ok(())
    }
    pub fn forget(&mut self, tag: nearby::Tag) {
        if let Some(old) = self.entries.iter().find(|s| s.tag() == Some(tag))
            && archive::forget(&old.code).is_err()
        {
            self.error = Some("Místní historii nelze odstranit.".into());
            return;
        }
        let ambient_key = self
            .entries
            .iter()
            .find(|e| e.tag() == Some(tag))
            .and_then(|e| identity::room_id(&e.code));
        let relay_error = bootstrap::forget(tag).is_err();
        self.entries.retain(|s| s.tag() != Some(tag));
        self.reads.forget(tag);
        self.save();
        if self.error.is_none()
            && let Some(key) = ambient_key
            && !self
                .entries
                .iter()
                .any(|e| identity::room_id(&e.code) == Some(key))
        {
            self.resume.forget(key);
            self.ambiences.forget(key);
            if let Some(msg) = &self.ambiences.error {
                self.error = Some(msg.clone());
            }
            if let Err(e) = self.folders.forget(key) {
                self.error = Some(e.to_string());
            }
        }
        if relay_error {
            self.error = Some("Nepodařilo se odstranit uložené kontakty TCP.".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrate_ten_rooms_without_eviction() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("rooms.dpapi");
        let code = Ticket(rand::random(), Route::Dht).code()?;
        let old = vec![("Janův klub".to_owned(), code.clone())];
        std::fs::write(&path, protect(&postcard::to_allocvec(&old)?, true)?)?;
        let mut history = History::open(path.clone());
        history.preferences(&code, "JK".into(), true, Some("Jan".into()))?;
        history
            .resume
            .connected(identity::room_id(&code).unwrap(), true);
        for _ in 0..27 {
            history.remember(Ticket(rand::random(), Route::Dht).code()?, None, None);
        }
        history.remember(code.clone(), None, None);
        let mut h = History::open(path.clone());
        assert_eq!(h.entries.len(), 28);
        let first = &h.entries[0];
        assert!(first.pinned && first.icon == "JK" && first.nickname.as_deref() == Some("Jan"));
        let other = h.entries[1].code.clone();
        h.preferences(&other, "".into(), false, Some("Eva".into()))?;
        h.resume.connected(identity::room_id(&other).unwrap(), true);
        let again = History::open(path.clone());
        assert_eq!(again.entries[0].nickname.as_deref(), Some("Jan"));
        assert_eq!(again.entries[1].nickname.as_deref(), Some("Eva"));
        let plan = again.startup();
        assert_eq!(plan.rooms.len(), 2);
        assert_eq!(plan.rooms[0].code, code);
        assert_eq!(plan.rooms[plan.selected].code, other);
        Ok(())
    }
    #[test]
    fn previous_index_keeps_auto_nickname_and_new_visits_are_per_room() -> Result<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join("rooms.dpapi");
        let code = Ticket(rand::random(), Route::Dht).code()?;
        let other = Ticket(rand::random(), Route::Dht).code()?;
        let entries = vec![Saved {
            title: "Klub".into(),
            code: code.clone(),
            auto: Some("Tom".into()),
            ..Default::default()
        }];
        let bytes = [FORMAT, &postcard::to_allocvec(&entries)?].concat();
        std::fs::write(&path, protect(&bytes, true)?)?;
        let mut h = History::open(path.clone());
        assert_eq!(h.entries[0].nickname.as_deref(), Some("Tom"));
        h.remember(other, None, Some("T"));
        h.remember(code.clone(), None, Some("Tom"));
        h.set_nickname(&code, "Tomáš")?;
        let h = History::open(path);
        assert_eq!(h.entries[0].nickname.as_deref(), Some("Tomáš"));
        assert_eq!(h.entries[0].auto, h.entries[0].nickname);
        assert_eq!(h.entries[1].nickname.as_deref(), Some("T"));
        assert!(h.entries[1].auto.is_none());
        let plan = h.startup();
        assert_eq!(plan.rooms.len(), 1);
        assert_eq!(plan.rooms[0].nickname.as_deref(), Some("Tomáš"));
        Ok(())
    }
    #[test]
    fn encrypted_roundtrip_and_forget() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("rooms.dpapi");
        let mut h = History::open(path.clone());
        let code = format!(
            "oz4-{}",
            B64.encode(postcard::to_allocvec(&Ticket(
                rand::random(),
                Route::Legacy
            ))?)
        );
        for _ in 0..2 {
            h.remember(code.clone(), Some("Klub".into()), Some("Klára"));
        }
        assert!(h.error.is_none());
        let disk = std::fs::read(&path)?;
        assert!(!disk.windows(code.len()).any(|w| w == code.as_bytes()));
        let mut h = History::open(path.clone());
        assert_eq!(h.entries.len(), 1);
        assert_eq!(h.entries[0].code, code);
        h.forget(h.entries[0].tag().unwrap());
        assert!(History::open(path).entries.is_empty());
        Ok(())
    }
}
