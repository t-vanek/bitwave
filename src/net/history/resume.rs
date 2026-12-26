//! Device-local open tabs. Never put access credentials, nicknames or media
//! state in this list. Resolve each room against the current saved index.
use super::*;
use archive::Hash;
use std::collections::{BTreeMap, BTreeSet};

const FORMAT: &[u8] = b"BitWave/tabs/1\0";

#[derive(Default, Serialize, Deserialize, Clone, PartialEq, Eq)]
struct Tabs {
    order: Vec<Hash>,
    selected: Option<Hash>,
    disabled: BTreeSet<Hash>,
}

#[derive(Default)]
pub struct Resume {
    tabs: Tabs,
    path: Option<PathBuf>,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Startup {
    pub rooms: Vec<Saved>,
    pub selected: usize,
}

impl History {
    pub fn startup(&self) -> Startup {
        if self.error.is_some() || self.resume.tabs.order.is_empty() {
            return Startup::default();
        }
        let wanted: BTreeSet<_> = self.resume.tabs.order.iter().copied().collect();
        let mut available = BTreeMap::new();
        for e in &self.entries {
            if e.nickname.is_some()
                && let Some(id) = identity::room_id(&e.code)
                && wanted.contains(&id)
                && !available.contains_key(&id)
                && !epoch::expired(&e.code)
            {
                available.insert(id, e);
            }
        }
        let mut plan = Startup::default();
        for id in &self.resume.tabs.order {
            if let Some(e) = available.remove(id) {
                if Some(*id) == self.resume.tabs.selected {
                    plan.selected = plan.rooms.len();
                }
                plan.rooms.push(e.clone());
            }
        }
        plan
    }
}

impl Resume {
    pub(super) fn open(path: PathBuf, entries: &[Saved]) -> Self {
        match Self::read(&path, entries) {
            Ok(tabs) => Self {
                tabs,
                path: Some(path),
                error: None,
            },
            Err(_) => Self {
                error: Some(
                    "Seznam otevřených místností nelze načíst. Původní soubor zůstal zachovaný."
                        .into(),
                ),
                ..Default::default()
            },
        }
    }

    fn read(path: &Path, entries: &[Saved]) -> Result<Tabs> {
        if !path.try_exists()? {
            // Before 0.59 only one explicitly chosen room could start automatically.
            let selected = entries
                .iter()
                .find(|e| e.auto.is_some())
                .and_then(|e| identity::room_id(&e.code));
            return Ok(Tabs {
                order: selected.into_iter().collect(),
                selected,
                ..Default::default()
            });
        }
        ensure!(path.metadata()?.len() <= MAX_INDEX as u64);
        let plain = protect(&std::fs::read(path)?, false)?;
        let data = plain
            .strip_prefix(FORMAT)
            .context("Neznámý formát karet.")?;
        let (mut tabs, tail) = postcard::take_from_bytes::<Tabs>(data)?;
        ensure!(tail.is_empty());
        let known: BTreeSet<_> = entries
            .iter()
            .filter_map(|e| identity::room_id(&e.code))
            .collect();
        let mut seen = BTreeSet::new();
        tabs.disabled.retain(|id| known.contains(id));
        tabs.order
            .retain(|id| known.contains(id) && !tabs.disabled.contains(id) && seen.insert(*id));
        tabs.selected = tabs.selected.filter(|id| seen.contains(id));
        Ok(tabs)
    }

    fn update(&mut self, edit: impl FnOnce(&mut Tabs)) {
        let mut tabs = self.tabs.clone();
        edit(&mut tabs);
        if self.tabs == tabs {
            return;
        }
        if let Some(path) = &self.path {
            let write = || -> Result<()> {
                let mut plain = FORMAT.to_vec();
                plain.extend(postcard::to_allocvec(&tabs)?);
                let bytes = protect(&plain, true)?;
                ensure!(bytes.len() <= MAX_INDEX);
                durable::atomic(path, &bytes)
            };
            if write().is_err() {
                self.error = Some("Změnu otevřených místností se nepodařilo uložit. Po restartu může platit předchozí seznam.".into());
                return;
            }
            self.error = None;
        } else if self.error.is_some() {
            return;
        }
        self.tabs = tabs;
    }

    pub fn contains(&self, id: Hash) -> bool {
        self.tabs.order.contains(&id)
    }

    pub fn connected(&mut self, id: Hash, active: bool) {
        self.update(|t| {
            if !t.disabled.contains(&id) {
                t.open(id, active);
            }
        });
    }

    pub fn select(&mut self, id: Hash) {
        if self.contains(id) {
            self.update(|t| t.selected = Some(id));
        }
    }

    pub fn leave(&mut self, id: Hash) {
        self.update(|t| t.remove(id));
    }

    pub fn enable(&mut self, id: Hash, enabled: bool) {
        self.update(|t| {
            if enabled {
                t.disabled.remove(&id);
                t.open(id, true);
            } else {
                t.remove(id);
                t.disabled.insert(id);
            }
        });
    }

    pub(super) fn forget(&mut self, id: Hash) {
        self.update(|t| {
            t.remove(id);
            t.disabled.remove(&id);
        });
    }
}

impl Tabs {
    fn open(&mut self, id: Hash, active: bool) {
        if !self.order.contains(&id) {
            self.order.push(id);
        }
        if active {
            self.selected = Some(id);
        }
    }

    fn remove(&mut self, id: Hash) {
        self.order.retain(|k| *k != id);
        if self.selected == Some(id) {
            self.selected = self.order.last().copied();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_opt_out_survives_reopen_and_forget_clears_it() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("rooms.dpapi");
        let mut h = History::open(path.clone());
        let a = Ticket(rand::random(), Route::Dht).code()?;
        let b = Ticket(rand::random(), Route::Dht).code()?;
        let id = identity::room_id(&a).unwrap();
        let other = identity::room_id(&b).unwrap();
        h.remember(a.clone(), None, Some("A"));
        h.remember(b.clone(), None, Some("B"));
        h.resume.connected(id, true);
        h.resume.connected(other, true);
        h.resume.enable(id, false);
        h.resume.leave(id);
        let mut h = History::open(path.clone());
        h.resume.connected(id, true);
        assert_eq!(h.startup().rooms.len(), 1);
        assert_eq!(h.startup().rooms[0].code, b);
        h.resume.enable(id, true);
        h.resume.connected(other, false);
        h.set_nickname(&a, "Alex")?;
        let mut h = History::open(path.clone());
        let plan = h.startup();
        assert_eq!(plan.rooms.len(), 2);
        assert_eq!(plan.rooms[plan.selected].nickname.as_deref(), Some("Alex"));
        h.resume.enable(id, false);
        h.forget(nearby::room_tag(&a).unwrap());
        let mut h = History::open(path);
        h.remember(a, None, Some("A"));
        h.resume.connected(id, true);
        assert_eq!(h.startup().rooms.len(), 2);
        Ok(())
    }

    #[test]
    fn tabs_are_protected_and_damage_does_not_trigger_legacy_rejoin() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("rooms.dpapi");
        let tabs = path.with_extension("tabs");
        let code = Ticket(rand::random(), Route::Dht).code()?;
        let id = identity::room_id(&code).unwrap();
        let mut h = History::open(path.clone());
        h.remember(code.clone(), None, Some("Nikola"));
        h.entries[0].auto = h.entries[0].nickname.clone();
        h.save();
        let mut h = History::open(path.clone());
        assert_eq!(h.startup().rooms.len(), 1);
        h.resume.leave(id);
        let mut h = History::open(path.clone());
        assert!(h.startup().rooms.is_empty());
        h.resume.connected(id, true);
        let bytes = std::fs::read(&tabs)?;
        assert!(!bytes.windows(id.len()).any(|w| w == id));
        let plain = protect(&bytes, false)?;
        assert!(!plain.windows(code.len()).any(|w| w == code.as_bytes()));
        assert!(!plain.windows(6).any(|w| w == b"Nikola"));
        std::fs::write(&tabs, b"broken")?;
        let mut h = History::open(path);
        assert!(h.error.is_none() && h.resume.error.is_some());
        assert_eq!(h.entries.len(), 1);
        assert!(h.startup().rooms.is_empty());
        h.resume.connected(id, true);
        assert_eq!(std::fs::read(&tabs)?, b"broken");
        Ok(())
    }
}
