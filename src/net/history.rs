use super::*;
pub(crate) use crate::bue_package::protection::dpapi;
use std::path::{Path, PathBuf};

pub mod ambience;
mod drafts;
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
    favorites: FavoriteOrder,
    pub reads: Reads,
    pub resume: Resume,
    pub ambiences: ambience::Ambiences,
    pub folders: Folders,
    path: Option<PathBuf>,
    pub error: Option<String>,
}

// Do not change the main index order: the recent-room list uses it, and older
// versions read that index too. Only stable room identifiers go in the sidecar.
#[derive(Default)]
struct FavoriteOrder {
    rooms: Vec<archive::Hash>,
    ranks: std::collections::BTreeMap<nearby::Tag, usize>,
    unreadable: bool,
}

impl FavoriteOrder {
    const PREFIX: &'static [u8] = b"BitWave/favorites/1\0";

    fn read(path: &Path) -> Result<Vec<archive::Hash>> {
        if !path.try_exists()? {
            return Ok(Vec::new());
        }
        ensure!(path.metadata()?.len() <= MAX_INDEX as u64);
        let data = protect(&std::fs::read(path)?, false)?;
        let body = data
            .strip_prefix(Self::PREFIX)
            .context("Neznámý formát oblíbených.")?;
        let (ids, tail) = postcard::take_from_bytes::<Vec<archive::Hash>>(body)?;
        let mut unique = std::collections::BTreeSet::new();
        ensure!(tail.is_empty() && ids.iter().all(|id| unique.insert(*id)));
        Ok(ids)
    }

    fn open(path: &Path, entries: &[Saved]) -> Self {
        let mut order = Self::default();
        match Self::read(&path.with_extension("favorites")) {
            Ok(rooms) => order.rooms = rooms,
            Err(_) => order.unreadable = true,
        }
        order.reindex(entries);
        order
    }

    // Rebuild only when the room index changes. A password change may alter
    // the invitation and its tag while preserving the archive identity.
    fn reindex(&mut self, entries: &[Saved]) {
        let old: std::collections::BTreeMap<_, _> = self
            .rooms
            .iter()
            .copied()
            .enumerate()
            .map(|(i, id)| (id, i))
            .collect();
        let mut live: Vec<_> = entries
            .iter()
            .filter(|e| e.pinned)
            .filter_map(|e| Some((identity::room_id(&e.code)?, e.tag()?)))
            .collect();
        live.sort_by_key(|(id, _)| old.get(id).copied().unwrap_or(usize::MAX));
        self.rooms.clear();
        self.ranks.clear();
        let mut seen = std::collections::BTreeMap::new();
        for (room, tag) in live {
            let rank = *seen.entry(room).or_insert_with(|| {
                self.rooms.push(room);
                self.rooms.len() - 1
            });
            self.ranks.insert(tag, rank);
        }
    }

    fn write(&self, path: Option<&Path>, rooms: &[archive::Hash]) -> Result<()> {
        ensure!(
            !self.unreadable,
            "Pořadí oblíbených nelze načíst. Původní soubor zůstal zachovaný."
        );
        if let Some(path) = path {
            let mut plain = Self::PREFIX.to_vec();
            plain.extend(postcard::to_allocvec(rooms)?);
            let data = protect(&plain, true)?;
            ensure!(data.len() <= MAX_INDEX);
            durable::atomic(&path.with_extension("favorites"), &data)
                .context("Pořadí se nepodařilo uložit.")?;
        } else {
            ensure!(cfg!(test), "Nelze zapsat pořadí oblíbených.");
        }
        Ok(())
    }
}

// All local identity, history and room data pass through this gate. Bootstrap
// settings for the lock itself have to remain readable before opening it.
pub(crate) fn protect(input: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    crate::vault::protect(input, encrypt)
}

pub(crate) fn save_bootstrap(path: &Path, plain: &[u8]) -> Result<()> {
    durable::atomic(path, &dpapi(plain, true)?)
}
impl History {
    pub fn load() -> Self {
        if cfg!(test) {
            return Self::default();
        }
        let Ok(dir) = crate::vault::root() else {
            return Self {
                error: Some("Chybí složka pro uložení místností.".into()),
                ..Default::default()
            };
        };
        let mut h = Self::open(dir.join("rooms.dpapi"));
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
                favorites: FavoriteOrder::open(&path, &entries),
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
        self.refresh_favorites();
    }
    fn refresh_favorites(&mut self) {
        let previous = self.favorites.rooms.clone();
        self.favorites.reindex(&self.entries);
        if self.error.is_none()
            && self.favorites.rooms != previous
            && let Err(e) = self
                .favorites
                .write(self.path.as_deref(), &self.favorites.rooms)
        {
            self.error = Some(e.to_string());
        }
    }
    pub fn favorite_rank(&self, tag: Option<nearby::Tag>) -> Option<usize> {
        self.favorites.ranks.get(&tag?).copied()
    }
    pub fn adjacent_favorite(&self, tag: nearby::Tag, offset: isize) -> Option<nearby::Tag> {
        let wanted = self.favorite_rank(Some(tag))?.checked_add_signed(offset)?;
        self.favorites
            .ranks
            .iter()
            .find_map(|(id, &index)| (index == wanted).then_some(*id))
    }
    pub fn move_favorite(&mut self, source: nearby::Tag, target: nearby::Tag) -> Result<()> {
        let find = |tag| {
            self.favorite_rank(Some(tag))
                .context("Místnost už není v oblíbených.")
        };
        let (from, to) = (find(source)?, find(target)?);
        if from == to {
            return Ok(());
        }
        let mut rooms = self.favorites.rooms.clone();
        let selected = rooms.remove(from);
        rooms.insert(to, selected);
        self.favorites.write(self.path.as_deref(), &rooms)?;
        self.favorites.rooms = rooms;
        self.favorites.reindex(&self.entries);
        Ok(())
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
    fn write_index(&self, entries: &[Saved]) -> Result<()> {
        if let Some(path) = &self.path {
            Self::persist(path, entries)?;
        } else {
            ensure!(cfg!(test), "Nelze zapsat seznam místností.");
        }
        Ok(())
    }
    fn apply_index(&mut self, entries: Vec<Saved>) {
        self.entries = entries;
        self.folders.refresh(&self.entries);
        self.error = None;
        self.refresh_favorites();
    }
    pub(super) fn replace(&mut self, entries: Vec<Saved>) -> Result<()> {
        self.write_index(&entries)?;
        self.apply_index(entries);
        Ok(())
    }
    pub fn forget(&mut self, tag: nearby::Tag) {
        self.forget_with(tag, archive::forget);
    }

    fn forget_with(
        &mut self,
        tag: nearby::Tag,
        remove_archive: impl FnOnce(&str) -> std::io::Result<()>,
    ) {
        let Some(index) = self.entries.iter().position(|s| s.tag() == Some(tag)) else {
            return;
        };
        let mut next = self.entries.clone();
        let old = next.remove(index);
        let ambient_key = identity::room_id(&old.code);
        // Commit the index before touching the archive or any sidecar. A failed
        // replacement must leave both the saved invitation and its data intact.
        if self.write_index(&next).is_err() {
            self.error = Some("Seznam místností nelze uložit. Místnost zůstala zachovaná.".into());
            return;
        }
        if remove_archive(&old.code).is_err() {
            // Keep the entry available for an explicit retry. Never schedule a
            // deferred deletion that could affect a later visit to this room.
            self.error = Some(if self.write_index(&self.entries).is_err() {
                self.apply_index(next);
                "Pozvánka byla odebrána, ale místní historii nelze zcela odstranit.".into()
            } else {
                "Místní historii nelze zcela odstranit. Zkus to znovu.".into()
            });
            return;
        }
        self.apply_index(next);
        let relay_error = bootstrap::forget(tag).is_err();
        self.reads.forget(tag);
        if let Some(key) = ambient_key
            && !self
                .entries
                .iter()
                .any(|e| identity::room_id(&e.code) == Some(key))
        {
            if self.store_draft(key, "").is_err() {
                self.error = Some("Místní koncept nelze odstranit.".into());
            }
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
    fn forget_commits_index_before_cleanup_and_allows_retry() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("rooms.dpapi");
        let mut history = History::open(path.clone());
        let code = Ticket(rand::random(), Route::Dht).code()?;
        let tag = nearby::room_tag(&code).unwrap();
        let key = identity::room_id(&code).unwrap();
        history.remember(code.clone(), None, None);
        history.preferences(&code, String::new(), true, None)?;
        history.store_draft(key, "Koncept")?;
        let lock = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path)?;
        history.forget_with(tag, |_| panic!("archive removed before index commit"));
        drop(lock);
        assert!(history.error.is_some());
        assert_eq!(history.entries[0].code, code);
        assert_eq!(history.favorite_rank(Some(tag)), Some(0));
        assert_eq!(History::read(&path)?[0].code, code);
        history.forget_with(tag, |_| {
            assert!(History::read(&path).unwrap().is_empty());
            Err(std::io::ErrorKind::PermissionDenied.into())
        });
        assert!(history.error.is_some());
        let mut reopened = History::open(path.clone());
        assert_eq!(reopened.entries[0].code, code);
        assert_eq!(reopened.load_draft(key)?.as_deref(), Some("Koncept"));
        reopened.forget(tag);
        assert!(reopened.error.is_none());
        assert!(History::read(&path)?.is_empty());
        assert!(reopened.load_draft(key)?.is_none());
        Ok(())
    }
    #[test]
    fn favorite_order_is_private_stable_and_separate_from_recent_visits() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("rooms.dpapi");
        let order = path.with_extension("favorites");
        let mut h = History::open(path.clone());
        let mut codes = Vec::new();
        let mut tags = Vec::new();
        for _ in 0..3 {
            let code = Ticket(rand::random(), Route::Dht).code()?;
            h.remember(code.clone(), None, None);
            h.preferences(&code, String::new(), true, None)?;
            tags.push(nearby::room_tag(&code).unwrap());
            codes.push(code);
        }
        let before = std::fs::read(&path)?;
        h.move_favorite(tags[0], tags[2])?;
        assert_eq!(before, std::fs::read(&path)?);
        let disk = std::fs::read(&order)?;
        for code in &codes {
            let id = identity::room_id(code).unwrap();
            assert!(!disk.windows(id.len()).any(|w| w == id));
        }
        h.remember(codes[0].clone(), Some("Nový název".into()), None);
        let mut h = History::open(path.clone());
        assert_eq!(h.entries[0].code, codes[0]);
        assert_eq!(h.favorite_rank(Some(tags[0])), Some(2));
        assert_eq!(h.adjacent_favorite(tags[0], -1), Some(tags[2]));
        assert_eq!(h.adjacent_favorite(tags[1], -1), None);
        h.preferences(&codes[2], String::new(), false, None)?;
        assert!(h.move_favorite(tags[0], tags[2]).is_err());
        h.forget(tags[1]);
        assert_eq!(
            FavoriteOrder::read(&order)?,
            [identity::room_id(&codes[0]).unwrap()]
        );
        let h = History::open(path);
        assert_eq!(h.favorite_rank(Some(tags[0])), Some(0));
        assert_eq!(h.favorite_rank(Some(tags[1])), None);
        Ok(())
    }

    #[test]
    fn unreadable_favorite_order_does_not_overwrite_data_or_hide_saved_rooms() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("rooms.dpapi");
        let order = path.with_extension("favorites");
        let mut h = History::open(path.clone());
        for _ in 0..2 {
            let code = Ticket(rand::random(), Route::Dht).code()?;
            h.remember(code.clone(), None, None);
            h.preferences(&code, String::new(), true, None)?;
        }
        std::fs::write(&order, b"broken")?;
        let mut h = History::open(path);
        assert_eq!(h.entries.len(), 2);
        let a = h.entries[0].tag().unwrap();
        let b = h.entries[1].tag().unwrap();
        let before = h.favorite_rank(Some(a));
        assert!(h.move_favorite(a, b).is_err());
        assert_eq!(h.favorite_rank(Some(a)), before);
        assert_eq!(std::fs::read(order)?, b"broken");
        Ok(())
    }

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
