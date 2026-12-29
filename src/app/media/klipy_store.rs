//! Device-local KLIPY settings. Only references belong here, never media or queries.
use crate::{
    klipy::{Id, valid_key},
    net::durable,
    vault,
};
use anyhow::{Context, ensure};
use std::{fs, path::Path};
use zeroize::Zeroizing;

const FILE: &str = "klipy.dpapi";
const FORMAT: &[u8] = b"BitWave/klipy/1\0";
const MAX_FILE: usize = 64 * 1024;
const MAX_FAVORITES: usize = 60;

#[derive(Clone)]
pub(super) struct Store {
    pub(super) enabled: bool,
    pub(super) favorites: Vec<Id>,
}

impl Default for Store {
    fn default() -> Self {
        Self {
            enabled: true,
            favorites: Vec::new(),
        }
    }
}

impl Store {
    pub(super) fn load() -> Result<Self, String> {
        if cfg!(test) {
            return Ok(Self::default());
        }
        vault::root()
            .and_then(|dir| Self::read(&dir.join(FILE)))
            .map_err(|_| {
                "Nastavení KLIPY se nepodařilo načíst. Původní soubor zůstal zachovaný.".into()
            })
    }

    pub(super) fn save(&self) -> Result<(), String> {
        if cfg!(test) {
            return Ok(());
        }
        vault::root()
            .and_then(|dir| self.write(&dir.join(FILE)))
            .map_err(|_| "Nastavení KLIPY se nepodařilo uložit.".into())
    }

    pub(super) fn toggle(&mut self, id: &Id) -> Result<(), String> {
        if let Some(at) = self.favorites.iter().position(|v| v.same_item(id)) {
            self.favorites.remove(at);
        } else {
            if self.favorites.len() >= MAX_FAVORITES {
                return Err(format!(
                    "V oblíbených KLIPY už máš {MAX_FAVORITES} položek. Nejdřív některou odeber."
                ));
            }
            self.favorites.insert(0, id.clone());
        }
        Ok(())
    }

    fn valid(&self) -> bool {
        self.favorites.len() <= MAX_FAVORITES
            && self.favorites.iter().enumerate().all(|(i, id)| {
                Id::new(id.kind, &id.slug).as_ref() == Some(id) && !self.favorites[..i].contains(id)
            })
    }

    fn read(path: &Path) -> anyhow::Result<Self> {
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        ensure!(path.metadata()?.len() <= MAX_FILE as u64);
        let plain = Zeroizing::new(vault::protect(&fs::read(path)?, false)?);
        let body = plain
            .strip_prefix(FORMAT)
            .context("Neznámý formát KLIPY.")?;
        // Borrow the retired per-device key only for v1 validation. Its bytes
        // are cleared with the decrypted buffer and never enter the settings.
        let ((enabled, legacy_key, favorites), tail) =
            postcard::take_from_bytes::<(bool, &str, Vec<Id>)>(body)?;
        ensure!(legacy_key.is_empty() || valid_key(legacy_key));
        let store = Self { enabled, favorites };
        ensure!(tail.is_empty() && store.valid());
        Ok(store)
    }

    fn write(&self, path: &Path) -> anyhow::Result<()> {
        ensure!(self.valid());
        // A locked or unreadable profile must not be overwritten with defaults.
        Self::read(path)?;
        let mut plain = Zeroizing::new(FORMAT.to_vec());
        // Keep v1 readable by older clients, leaving the legacy field empty.
        let record = (self.enabled, "", &self.favorites);
        plain.extend_from_slice(&Zeroizing::new(postcard::to_allocvec(&record)?));
        let data = vault::protect(&plain, true)?;
        ensure!(data.len() <= MAX_FILE);
        durable::atomic(path, &data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::klipy::Kind;

    #[test]
    #[ignore = "Live KLIPY API requests using the app default on a fresh profile"]
    fn klipy_live_catalog() -> Result<(), String> {
        let client = crate::klipy::Client::new(Store::default().api_key()?)?;
        let mut errors = Vec::new();
        for kind in [Kind::Gif, Kind::Meme, Kind::Sticker] {
            let test = || -> Result<(), String> {
                let page = client.list(kind, "hello", 1)?;
                let item = page.items.first().ok_or("Žádné výsledky")?;
                let thumbnail = client.media(item, true)?;
                let still = crate::picture::klipy(&thumbnail, true).map_err(|_| "Náhled")?;
                assert_eq!(still.frames.len(), 1);
                let opened = client.item(&item.id)?;
                assert!(opened.id.same_item(&item.id));
                let full = client.media(&opened, false)?;
                let picture = crate::picture::klipy(&full, false).map_err(|_| "Přehrávání")?;
                let trending = client.list(kind, "", 1)?;
                eprintln!(
                    "{kind:?} · {} výsledků, {} populárních, {} snímků",
                    page.items.len(),
                    trending.items.len(),
                    picture.frames.len()
                );
                assert!(!trending.items.is_empty());
                Ok(())
            };
            if let Err(e) = test() {
                errors.push(format!("{kind:?} · {e}"));
            }
        }
        if !errors.is_empty() {
            return Err(errors.join(", "));
        }
        Ok(())
    }

    #[test]
    fn favorites_keep_order_and_remove_only_the_requested_kind() {
        let mut store = Store::default();
        let gif = Id::new(Kind::Gif, "wave").unwrap();
        let meme = Id::new(Kind::Meme, "wave").unwrap();
        store.toggle(&gif).unwrap();
        store.toggle(&meme).unwrap();
        assert!(store.favorites == [meme.clone(), gif.clone()]);
        store
            .toggle(&Id::new(Kind::Gif, "wave--kSecondSearch").unwrap())
            .unwrap();
        assert!(store.favorites == [meme.clone()]);
        for i in 1..MAX_FAVORITES {
            store
                .toggle(&Id::new(Kind::Sticker, &format!("wave-{i}")).unwrap())
                .unwrap();
        }
        assert!(store.toggle(&gif).is_err());
        assert!(store.favorites.last() == Some(&meme));
        store.toggle(&meme).unwrap();
        assert!(store.valid());
    }

    #[derive(serde::Serialize, serde::Deserialize)]
    struct LegacyStore {
        enabled: bool,
        key: String,
        favorites: Vec<Id>,
    }

    fn write_legacy(path: &Path, key: &str) -> anyhow::Result<()> {
        let legacy = LegacyStore {
            enabled: false,
            key: key.to_owned(),
            favorites: vec![Id::new(Kind::Gif, "hello-world").unwrap()],
        };
        let mut bytes = FORMAT.to_vec();
        bytes.extend_from_slice(&postcard::to_allocvec(&legacy)?);
        fs::write(path, vault::protect(&bytes, true)?)?;
        Ok(())
    }

    #[test]
    fn encrypted_settings_survive_migration_and_failed_save() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(FILE);
        let fresh = Store::read(&path)?;
        assert!(fresh.enabled && fresh.favorites.is_empty());
        write_legacy(&path, "test-key_bitwave")?;
        let store = Store::read(&path)?;
        assert!(!store.enabled);
        assert!(store.api_key().is_err());
        assert_eq!(
            store.favorites,
            [Id::new(Kind::Gif, "hello-world").unwrap()]
        );
        store.write(&path)?;
        let data = fs::read(&path)?;
        let plain = Zeroizing::new(vault::protect(&data, false)?);
        let (saved, tail) =
            postcard::take_from_bytes::<LegacyStore>(plain.strip_prefix(FORMAT).unwrap())?;
        assert!(tail.is_empty() && saved.key.is_empty() && !saved.enabled);
        assert_eq!(saved.favorites, store.favorites);
        vault::test_migrate(dir.path())?;
        let original = fs::read(&path)?;
        assert_ne!(data, original);
        let restored = Store::read(&path)?;
        assert!(!restored.enabled && restored.favorites == store.favorites);
        durable::FAIL_RENAME.set(Some("dpapi"));
        assert!(Store::default().write(&path).is_err());
        assert_eq!(fs::read(&path)?, original);
        vault::lock();
        assert!(Store::read(&path).is_err());
        assert!(store.write(&path).is_err());
        Ok(())
    }

    #[test]
    fn malformed_settings_are_rejected_and_preserved() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(FILE);
        write_legacy(&path, "bad/key")?;
        let original = fs::read(&path)?;
        assert!(Store::read(&path).is_err());
        assert!(Store::default().write(&path).is_err());
        assert_eq!(fs::read(&path)?, original);
        let mut store = Store::default();
        store.favorites.push(Id::new(Kind::Gif, "hello").unwrap());
        store.favorites.push(store.favorites[0].clone());
        assert!(!store.valid());
        store.favorites[0].slug = "../bad".into();
        assert!(!store.valid());
        fs::write(&path, b"broken")?;
        assert!(Store::read(&path).is_err());
        assert!(Store::default().write(&path).is_err());
        assert_eq!(fs::read(&path)?, b"broken");
        Ok(())
    }
}
