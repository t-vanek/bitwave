//! Device-local room organization, independent of tickets and portable room backups.
use super::*;
use archive::Hash;
use std::collections::{BTreeMap, BTreeSet};

const FORMAT: &[u8] = b"BitWave/folders/1\0";
const UNREADABLE: &str = "Složky nelze načíst. Původní soubor zůstal zachovaný.";

#[derive(Clone, Default, Serialize, Deserialize)]
struct Index {
    names: BTreeSet<String>,
    // Archive scope survives a new invitation, a password change and a room rename.
    rooms: BTreeMap<Hash, String>,
}

#[derive(Default)]
pub struct Folders {
    index: Index,
    path: Option<PathBuf>,
    pub error: Option<&'static str>,
    // Avoid parsing and verifying every protected ticket on each filtered UI frame.
    by_ticket: BTreeMap<Hash, Hash>,
}

impl Folders {
    pub(super) fn open(path: PathBuf, entries: &[Saved]) -> Self {
        match Self::read(&path) {
            Ok(index) => {
                let mut folders = Self {
                    index,
                    path: Some(path),
                    ..Default::default()
                };
                folders.refresh(entries);
                // An interrupted forget (or an older client) can leave a stale mapping.
                let known: BTreeSet<_> = folders.by_ticket.values().copied().collect();
                folders.index.rooms.retain(|id, _| known.contains(id));
                folders
            }
            Err(_) => Self {
                error: Some(UNREADABLE),
                ..Default::default()
            },
        }
    }

    fn read(path: &Path) -> Result<Index> {
        if !path.try_exists()? {
            return Ok(Index::default());
        }
        ensure!(path.metadata()?.len() <= MAX_INDEX as u64);
        let plain = protect(&std::fs::read(path)?, false)?;
        let data = plain.strip_prefix(FORMAT).context(UNREADABLE)?;
        let (index, tail) = postcard::take_from_bytes::<Index>(data)?;
        let mut unique = BTreeSet::new();
        ensure!(
            tail.is_empty()
                && index
                    .names
                    .iter()
                    .all(|n| { n == n.trim() && valid_name(n) && unique.insert(n.to_lowercase()) })
                && index.rooms.values().all(|n| index.names.contains(n))
        );
        Ok(index)
    }

    pub(super) fn refresh(&mut self, entries: &[Saved]) {
        if self.index.rooms.is_empty() {
            self.by_ticket.clear();
            return;
        }
        self.by_ticket = entries
            .iter()
            .filter_map(|s| {
                let key = archive::digest(s.code.as_bytes());
                let room = self
                    .by_ticket
                    .get(&key)
                    .copied()
                    .or_else(|| identity::room_id(&s.code))?;
                Some((key, room))
            })
            .collect();
    }

    pub fn for_code(&self, code: &str) -> Option<&str> {
        if self.by_ticket.is_empty() {
            return None;
        }
        let room = self.by_ticket.get(&archive::digest(code.as_bytes()))?;
        self.get(*room)
    }

    fn commit(&mut self, next: Index) -> Result<()> {
        ensure!(self.error.is_none(), UNREADABLE);
        if let Some(path) = &self.path {
            let mut plain = FORMAT.to_vec();
            plain.extend(postcard::to_allocvec(&next)?);
            let encrypted = protect(&plain, true)?;
            ensure!(
                encrypted.len() <= MAX_INDEX,
                "Seznam složek je příliš velký."
            );
            durable::atomic(path, &encrypted).context("Složky se nepodařilo uložit na disk.")?;
        } else {
            ensure!(cfg!(test), "Složky nelze uložit.");
        }
        self.index = next;
        Ok(())
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.index.names.iter().map(String::as_str)
    }

    pub fn get(&self, room: Hash) -> Option<&str> {
        self.index.rooms.get(&room).map(String::as_str)
    }

    pub fn save_name(&mut self, previous: Option<&str>, name: &str) -> Result<()> {
        let name = name.trim();
        ensure!(valid_name(name), "Název složky musí mít 1 až 24 znaků.");
        let mut next = self.index.clone();
        if let Some(old) = previous {
            ensure!(next.names.remove(old), "Složka už neexistuje.");
            for value in next.rooms.values_mut().filter(|s| s.as_str() == old) {
                name.clone_into(value);
            }
        }
        let lower = name.to_lowercase();
        ensure!(
            !next.names.iter().any(|n| n.to_lowercase() == lower),
            "Složka s tímto názvem už existuje."
        );
        next.names.insert(name.to_owned());
        self.commit(next)
    }

    pub fn remove(&mut self, name: &str) -> Result<()> {
        let mut next = self.index.clone();
        ensure!(next.names.remove(name), "Složka už neexistuje.");
        next.rooms.retain(|_, value| value != name);
        self.commit(next)
    }

    pub(super) fn forget(&mut self, room: Hash) -> Result<()> {
        if self.index.rooms.contains_key(&room) {
            let mut next = self.index.clone();
            next.rooms.remove(&room);
            self.commit(next)?;
        }
        Ok(())
    }
}

impl History {
    pub fn assign_folder(&mut self, code: &str, name: Option<&str>) -> Result<()> {
        ensure!(
            self.entries.iter().any(|s| s.code == code),
            "Místnost není uložená."
        );
        let room = identity::room_id(code).context("Neplatná místnost.")?;
        let Some(name) = name else {
            return self.folders.forget(room);
        };
        let mut next = self.folders.index.clone();
        ensure!(next.names.contains(name), "Složka už neexistuje.");
        next.rooms.insert(room, name.to_owned());
        self.folders.commit(next)?;
        self.folders.refresh(&self.entries);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_private_and_follow_a_room_across_restart_and_rename() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("rooms.dpapi");
        let a = Ticket(rand::random(), Route::Dht).code()?;
        let b = Ticket(rand::random(), Route::Dht).code()?;
        let key = identity::room_id(&a).unwrap();
        let mut h = History::open(file.clone());
        h.remember(a.clone(), Some("Klub".into()), Some("Ela"));
        h.remember(b.clone(), Some("Klub".into()), None);
        h.preferences(&a, "K".into(), true, Some("Ela".into()))?;
        let before = std::fs::read(&file)?;
        h.folders.save_name(None, " Hry ")?;
        h.folders.save_name(None, "Škola")?;
        h.assign_folder(&a, Some("Hry"))?;
        h.folders.save_name(Some("Hry"), "Večerní klub")?;
        assert_eq!(h.folders.for_code(&a), Some("Večerní klub"));
        assert_eq!(std::fs::read(&file)?, before);
        let disk = std::fs::read(file.with_extension("folders"))?;
        let name = "Večerní klub".as_bytes();
        assert!(!disk.windows(name.len()).any(|w| w == name));
        h.remember(a.clone(), Some("Nový název".into()), None);
        let mut h = History::open(file.clone());
        assert!(h.entries[0].pinned);
        assert_eq!(h.entries[0].nickname.as_deref(), Some("Ela"));
        assert_eq!(h.folders.get(key), Some("Večerní klub"));
        assert_eq!(h.folders.for_code(&a), Some("Večerní klub"));
        assert_eq!(h.folders.get(identity::room_id(&b).unwrap()), None);
        h.assign_folder(&a, Some("Škola"))?;
        h.folders.remove("Škola")?;
        assert!(h.folders.for_code(&a).is_none());
        let mut h = History::open(file.clone());
        assert_eq!(h.entries.len(), 2);
        assert!(h.entries[0].pinned);
        assert_eq!(h.folders.get(key), None);
        assert!(h.folders.names().eq(["Večerní klub"]));
        h.assign_folder(&a, Some("Večerní klub"))?;
        h.forget(nearby::room_tag(&a).unwrap());
        h.remember(a, None, None);
        assert!(History::open(file).folders.get(key).is_none());
        Ok(())
    }

    #[test]
    fn failed_folder_edits_leave_existing_folders_and_rooms_intact() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("rooms.dpapi");
        let code = Ticket(rand::random(), Route::Dht).code()?;
        let mut h = History::open(file.clone());
        h.remember(code.clone(), None, None);
        h.folders.save_name(None, "Práce")?;
        h.folders.save_name(None, "Hry")?;
        let folder_file = file.with_extension("folders");
        let original = std::fs::read(&folder_file)?;
        assert!(h.folders.save_name(Some("Hry"), " PRÁCE ").is_err());
        assert!(h.folders.save_name(None, " ").is_err());
        assert!(h.assign_folder(&code, Some("Jiná")).is_err());
        durable::FAIL_RENAME.set(Some("folders"));
        assert!(h.folders.remove("Hry").is_err());
        assert!(h.folders.names().eq(["Hry", "Práce"]));
        assert_eq!(std::fs::read(&folder_file)?, original);
        std::fs::write(&folder_file, b"broken")?;
        let mut h = History::open(file);
        assert_eq!(h.entries[0].code, code);
        assert!(h.folders.error.is_some());
        assert!(h.folders.save_name(None, "Další").is_err());
        assert_eq!(std::fs::read(folder_file)?, b"broken");
        Ok(())
    }
}
