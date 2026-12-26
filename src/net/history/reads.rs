//! Device-local reading progress. Separate from rooms.dpapi so older clients
//! can still open their invitations, and shared backups contain no receipts.
use super::*;
use archive::Cursor;
use nearby::Tag;
use std::collections::BTreeSet;
use std::time::Instant;

const FORMAT: &[u8] = b"BitWave/read/1\0";

#[derive(Clone, Serialize, Deserialize)]
struct Progress {
    through: Cursor,
    // Only outstanding identifiers. Arrival order can differ from chat order.
    pending: BTreeSet<Cursor>,
}

#[derive(Default)]
pub struct Reads {
    rooms: BTreeMap<Tag, Progress>,
    path: Option<PathBuf>,
    dirty: Option<Instant>,
    pub error: Option<String>,
}

impl Reads {
    pub(super) fn open(path: PathBuf, entries: &[Saved]) -> Self {
        match Self::load(&path) {
            Ok(mut rooms) => {
                let saved: BTreeSet<_> = entries.iter().filter_map(Saved::tag).collect();
                rooms.retain(|tag, _| saved.contains(tag));
                Self {
                    rooms,
                    path: Some(path),
                    dirty: None,
                    error: None,
                }
            }
            Err(_) => Self {
                error: Some("Stav přečtení nelze načíst. Původní soubor zůstává zachovaný.".into()),
                rooms: BTreeMap::new(),
                path: None,
                dirty: None,
            },
        }
    }

    fn load(path: &Path) -> Result<BTreeMap<Tag, Progress>> {
        if !path.try_exists()? {
            return Ok(BTreeMap::new());
        }
        ensure!(path.metadata()?.len() <= MAX_INDEX as u64);
        let plain = protect(&std::fs::read(path)?, false)?;
        let data = plain
            .strip_prefix(FORMAT)
            .context("Neznámý formát stavu přečtení.")?;
        let (rooms, tail) = postcard::take_from_bytes(data)?;
        ensure!(tail.is_empty());
        Ok(rooms)
    }

    pub fn begin(&mut self, tag: Tag, baseline: Cursor) -> Cursor {
        self.rooms
            .entry(tag)
            .or_insert_with(|| {
                self.dirty.get_or_insert_with(Instant::now);
                Progress {
                    through: baseline,
                    pending: BTreeSet::new(),
                }
            })
            .through
    }

    pub fn count(&self, tag: Tag) -> u32 {
        self.rooms.get(&tag).map_or(0, |p| p.pending.len() as u32)
    }

    pub fn first(&self, tag: Tag) -> Option<Cursor> {
        self.rooms.get(&tag)?.pending.first().copied()
    }

    pub fn receive(&mut self, tag: Tag, key: Cursor, deleted: bool) -> bool {
        let Some(p) = self.rooms.get_mut(&tag) else {
            return false;
        };
        let changed = if deleted {
            p.pending.remove(&key)
        } else {
            p.pending.insert(key)
        };
        if changed {
            self.dirty.get_or_insert_with(Instant::now);
        }
        changed
    }

    pub fn read_until(&mut self, tag: Tag, last: Cursor) {
        let Some(p) = self.rooms.get_mut(&tag) else {
            return;
        };
        let before = p.pending.len();
        while p.pending.first().is_some_and(|x| *x <= last) {
            p.pending.pop_first();
        }
        if p.through < last || p.pending.len() != before {
            p.through = p.through.max(last);
            self.dirty.get_or_insert_with(Instant::now);
        }
    }

    pub(in crate::net) fn transition(&mut self, old: Tag, new: Tag) -> Result<()> {
        if let Some(progress) = self.rooms.get(&old).cloned() {
            self.rooms.insert(new, progress);
            self.dirty = Some(Instant::now());
            self.flush();
            ensure!(self.error.is_none(), "Nelze uložit stav přečtení.");
        }
        Ok(())
    }

    pub(super) fn forget(&mut self, tag: Tag) {
        if self.rooms.remove(&tag).is_some() {
            self.dirty = Some(Instant::now());
            self.flush();
        }
    }

    pub fn delay(&self) -> Option<Duration> {
        self.dirty.map(|since| {
            let wait = if self.error.is_some() {
                Duration::from_secs(8)
            } else {
                Duration::from_millis(450)
            };
            wait.saturating_sub(since.elapsed())
        })
    }

    pub fn flush(&mut self) {
        if self.dirty.take().is_none() {
            return;
        }
        let Some(path) = &self.path else {
            return;
        };
        let write = || -> Result<()> {
            let mut plain = FORMAT.to_vec();
            plain.extend(postcard::to_allocvec(&self.rooms)?);
            let encrypted = protect(&plain, true)?;
            ensure!(encrypted.len() <= MAX_INDEX);
            durable::atomic(path, &encrypted)
        };
        if write().is_err() {
            self.dirty = Some(Instant::now());
            self.error = Some("Stav přečtení se nepodařilo uložit. Zkusím to znovu.".into());
        } else {
            self.error = None;
        }
    }
}

impl Drop for Reads {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(n: u8) -> Cursor {
        (100, [n; 32])
    }

    #[test]
    fn protected_progress_survives_restart_reorder_and_partial_read() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("rooms.dpapi");
        let a = Ticket(rand::random(), Route::Dht).code()?;
        let b = Ticket(rand::random(), Route::Dht).code()?;
        let ta = nearby::room_tag(&a).unwrap();
        let tb = nearby::room_tag(&b).unwrap();
        let mut h = History::open(path.clone());
        h.remember(a.clone(), Some("První".into()), None);
        h.remember(b.clone(), Some("Druhá".into()), None);
        let rooms = std::fs::read(&path)?;
        assert_eq!(h.reads.begin(ta, item(1)), item(1));
        h.reads.begin(tb, item(0));
        for n in [5, 2, 4, 3] {
            assert!(h.reads.receive(ta, item(n), false));
        }
        assert!(!h.reads.receive(ta, item(5), false));
        h.reads.receive(tb, item(2), false);
        h.reads.read_until(ta, item(3));
        drop(h);
        assert_eq!(std::fs::read(&path)?, rooms);
        let disk = std::fs::read(path.with_extension("read"))?;
        assert!(!disk.windows(32).any(|w| w == [5; 32]));
        let mut h = History::open(path.clone());
        h.remember(a.clone(), Some("Nový název".into()), Some("Eva"));
        assert_eq!(h.reads.begin(ta, item(9)), item(3));
        assert_eq!(h.reads.count(ta), 2);
        assert_eq!(h.reads.first(ta), Some(item(4)));
        assert_eq!(h.reads.count(tb), 1);
        assert!(h.reads.receive(ta, item(4), true));
        assert_eq!(h.reads.first(ta), Some(item(5)));
        h.reads.read_until(tb, item(2));
        h.reads.flush();
        assert!(h.reads.error.is_none());
        let mut h = History::open(path.clone());
        assert_eq!(h.reads.count(ta), 1);
        assert_eq!(h.reads.count(tb), 0);
        h.forget(ta);
        h.remember(a, None, None);
        let mut h = History::open(path);
        assert_eq!(h.reads.count(ta), 0);
        assert_eq!(h.reads.begin(ta, item(9)), item(9));
        assert_eq!(h.reads.begin(tb, item(9)), item(2));
        Ok(())
    }

    #[test]
    fn damaged_read_index_does_not_hide_rooms_or_get_overwritten() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("rooms.dpapi");
        let code = Ticket(rand::random(), Route::Dht).code()?;
        History::open(path.clone()).remember(code.clone(), None, None);
        let data = path.with_extension("read");
        std::fs::write(&data, b"broken")?;
        let mut h = History::open(path);
        assert_eq!(h.entries[0].code, code);
        assert!(h.error.is_none() && h.reads.error.is_some());
        h.reads.begin(h.entries[0].tag().unwrap(), item(9));
        drop(h);
        assert_eq!(std::fs::read(data)?, b"broken");
        Ok(())
    }
}
