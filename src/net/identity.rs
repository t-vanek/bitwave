//! One signing identity per profile. Room-specific keys are retained only for old revisions.
use super::*;
use archive::Hash;
use iroh::{EndpointId, SecretKey, Signature};
use ring::{aead, pbkdf2};
use std::{
    num::NonZeroU32,
    path::{Path, PathBuf},
    sync::Mutex,
};
use zeroize::{Zeroize, Zeroizing};
const PREVIOUS: &[u8] = b"BitWave/identity/2\0";
const FORMAT: &[u8] = b"BitWave/identity/3\0";
const MAGIC: &[u8] = b"WaveRoom/wallet/1\0";
const PROOF: &[u8] = b"WaveRoom/private-link/1\0";
const MAX: u64 = 4 * 1024 * 1024;
static LOCK: Mutex<()> = Mutex::new(());
// Only contacts explicitly compared using the combined fingerprint may
// attest pre-upgrade history by a different, currently offline author.
static TRUSTED: std::sync::LazyLock<Mutex<std::collections::BTreeSet<(Hash, Hash)>>> =
    std::sync::LazyLock::new(Default::default);
pub(super) fn trusted(room: Hash, ed: Hash) -> bool {
    combined(&ed).is_some_and(|fp| TRUSTED.lock().is_ok_and(|set| set.contains(&(room, fp))))
}

#[derive(Serialize, Deserialize)]
struct Identity {
    legacy: Option<Hash>,
    device: Hash,
    title: String,
}
impl Drop for Identity {
    fn drop(&mut self) {
        self.legacy.zeroize();
        self.device.zeroize();
    }
}
fn public(key: &Hash) -> Hash {
    *SecretKey::from_bytes(key).public().as_bytes()
}
#[derive(Default, Serialize, Deserialize)]
struct Vault {
    root: Option<Hash>,
    rooms: BTreeMap<Hash, Identity>,
    contacts: BTreeMap<(Hash, Hash), String>,
    seeds: BTreeMap<Hash, Hash>,
}
impl Drop for Vault {
    fn drop(&mut self) {
        self.root.zeroize();
        for seed in self.seeds.values_mut() {
            seed.zeroize()
        }
    }
}
#[derive(Clone)]
pub struct Item {
    pub room: Hash,
    pub title: String,
    pub legacy: Option<Hash>,
    pub device: Hash,
}
#[derive(Default)]
pub struct View {
    pub public: Option<Hash>,
    pub hybrid: Option<Hash>,
    pub items: Vec<Item>,
    pub contacts: BTreeMap<(Hash, Hash), String>,
}
pub fn fingerprint(key: &Hash) -> String {
    B64.encode(key)
}
pub fn combined(key: &Hash) -> Option<Hash> {
    hybrid::fingerprint(key)
}
pub fn short(key: &Hash) -> String {
    fingerprint(key)[..12].to_owned()
}
pub fn room_id(code: &str) -> Option<Hash> {
    parse_ticket(code).ok().map(|t| archive::scope(&t))
}
pub(super) fn location() -> Result<PathBuf> {
    ensure!(!cfg!(test), "V testu se používá izolovaná identita.");
    Ok(crate::vault::root()?.join("wallet.dpapi"))
}
fn atomic(file: &Path, bytes: &[u8]) -> Result<()> {
    durable::atomic(file, bytes)
}
impl Vault {
    fn keys(&self) -> impl Iterator<Item = &Hash> {
        self.root
            .iter()
            .chain(self.rooms.values().filter_map(|v| v.legacy.as_ref()))
    }
    fn complete(&mut self) -> bool {
        let keys: Vec<_> = self.keys().map(public).collect();
        let mut changed = false;
        for id in keys {
            self.seeds.entry(id).or_insert_with(|| {
                changed = true;
                rand::random()
            });
        }
        changed
    }
    fn signer(&self, seed: &Hash) -> Result<hybrid::Signer> {
        hybrid::Signer::from_seeds(
            seed,
            self.seeds
                .get(&public(seed))
                .context("Chybí klíč ML-DSA-65.")?,
        )
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.rooms.len() <= 1024 && self.contacts.len() <= 8192,
            "Dosažen limit uložených místností nebo kontaktů."
        );
        let mut keys = std::collections::BTreeSet::new();
        ensure!(self.rooms.is_empty() || self.root.is_some());
        if let Some(key) = &self.root {
            keys.insert(public(key));
        }
        for v in self.rooms.values() {
            ensure!(
                valid_name(&v.title) && v.legacy.as_ref().is_none_or(|k| keys.insert(public(k))),
                "Neplatná nebo duplicitní identita."
            );
        }
        ensure!(self.contacts.values().all(|n| valid_name(n)));
        ensure!(
            self.seeds.keys().all(|id| keys.contains(id)),
            "Neznámý klíč ML-DSA-65."
        );
        Ok(())
    }
    fn read(path: &Path) -> Result<Self> {
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        ensure!(path.metadata()?.len() <= MAX + crate::vault::OVERHEAD as u64);
        let plain = Zeroizing::new(history::protect(&std::fs::read(path)?, false)?);
        Self::decode(&plain)
    }
    fn decode(plain: &[u8]) -> Result<Self> {
        let v = if let Some(data) = plain.strip_prefix(FORMAT) {
            let (v, tail) = postcard::take_from_bytes::<Self>(data)?;
            ensure!(tail.is_empty());
            ensure!(
                v.keys().count() == v.seeds.len(),
                "Chybí část hybridní identity."
            );
            v
        } else if let Some(data) = plain.strip_prefix(PREVIOUS) {
            type Previous = (
                Option<Hash>,
                BTreeMap<Hash, Identity>,
                BTreeMap<(Hash, Hash), String>,
            );
            let ((root, rooms, contacts), tail) = postcard::take_from_bytes::<Previous>(data)?;
            ensure!(tail.is_empty());
            Self {
                root,
                rooms,
                contacts,
                seeds: BTreeMap::new(),
            }
        } else {
            // v1 serialized each room as (root, device, title), ordered by room hash.
            #[derive(Deserialize)]
            struct OldRoom {
                root: Hash,
                device: Hash,
                title: String,
            }
            impl Drop for OldRoom {
                fn drop(&mut self) {
                    self.root.zeroize();
                    self.device.zeroize();
                }
            }
            type Old = (BTreeMap<Hash, OldRoom>, BTreeMap<(Hash, Hash), String>);
            let ((rooms, contacts), tail) = postcard::take_from_bytes::<Old>(plain)?;
            ensure!(tail.is_empty());
            let root = rooms.values().next().map(|r| r.root);
            let rooms = rooms
                .into_iter()
                .map(|(id, mut r)| {
                    (
                        id,
                        Identity {
                            legacy: (Some(r.root) != root).then_some(r.root),
                            device: r.device,
                            title: std::mem::take(&mut r.title),
                        },
                    )
                })
                .collect();
            Self {
                root,
                rooms,
                contacts,
                seeds: BTreeMap::new(),
            }
        };
        v.validate()?;
        Ok(v)
    }
    fn encode(&self) -> Result<Zeroizing<Vec<u8>>> {
        ensure!(self.keys().count() == self.seeds.len());
        let data = Zeroizing::new(postcard::to_allocvec(self)?);
        Ok(Zeroizing::new([FORMAT, data.as_slice()].concat()))
    }
    fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let data = self.encode()?;
        atomic(path, &history::protect(&data, true)?)
    }
    fn adopt(&mut self, room: Hash, old: Option<&SecretKey>, title: String) -> Result<bool> {
        let root = *self
            .root
            .get_or_insert_with(|| old.map_or_else(rand::random, SecretKey::to_bytes));
        let legacy = old
            .filter(|k| k.public().as_bytes() != &public(&root))
            .map(SecretKey::to_bytes);
        if let Some(item) = self.rooms.get(&room) {
            ensure!(
                legacy.is_none() || legacy == item.legacy,
                "Místnost má jiný uložený klíč. Žádný klíč se nepřepsal."
            );
            return Ok(false);
        }
        self.rooms.insert(
            room,
            Identity {
                legacy,
                device: rand::random(),
                title,
            },
        );
        self.complete();
        Ok(true)
    }
    fn view(&self) -> View {
        View {
            public: self.root.as_ref().map(public),
            hybrid: self
                .root
                .as_ref()
                .and_then(|k| self.signer(k).ok())
                .map(|s| s.fingerprint()),
            items: self
                .rooms
                .iter()
                .map(|(&room, k)| Item {
                    room,
                    title: k.title.clone(),
                    legacy: k.legacy.as_ref().map(public),
                    device: *SecretKey::from_bytes(&k.device).public().as_bytes(),
                })
                .collect(),
            contacts: self.contacts.clone(),
        }
    }
    fn merge(&mut self, mut backup: Self) -> Result<usize> {
        backup.validate()?;
        ensure!(
            backup.root.is_some() && (self.root.is_none() || self.root == backup.root),
            "Záloha patří jiné identitě. Stávající klíč zůstal zachovaný."
        );
        for (room, i) in &backup.rooms {
            ensure!(
                self.rooms
                    .get(room)
                    .is_none_or(|current| current.legacy.is_none()
                        || i.legacy.is_none()
                        || current.legacy == i.legacy),
                "Záloha má jinou identitu pro stejnou místnost. Obnova zrušena."
            );
        }
        for (ed, seed) in &backup.seeds {
            ensure!(
                self.seeds.get(ed).is_none_or(|v| v == seed),
                "Záloha má jiný klíč ML-DSA-65. Obnova zrušena."
            );
        }
        self.seeds.extend(std::mem::take(&mut backup.seeds));
        self.root = backup.root;
        let count = self.rooms.len();
        for (room, mut identity) in std::mem::take(&mut backup.rooms) {
            identity.device = rand::random();
            self.rooms
                .entry(room)
                .and_modify(|r| r.legacy = r.legacy.or(identity.legacy))
                .or_insert(identity);
        }
        for (id, name) in std::mem::take(&mut backup.contacts) {
            self.contacts.entry(id).or_insert(name);
        }
        self.complete();
        self.validate()?;
        Ok(self.rooms.len() - count)
    }
}
pub fn verify_proof(value: &str) -> Result<[Hash; 2]> {
    ensure!(value.len() <= 500);
    let bytes = B64.decode(
        value
            .trim()
            .strip_prefix("wrl1-")
            .context("Vlož platný důkaz o propojení identit.")?,
    )?;
    ensure!(bytes.len() > 128);
    let (body, sigs) = bytes.split_at(bytes.len() - 128);
    let ((domain, keys, _), tail) =
        postcard::take_from_bytes::<(&[u8], [Hash; 2], [u8; 16])>(body)?;
    ensure!(tail.is_empty() && domain == PROOF && keys[0] != keys[1]);
    for (key, sig) in keys.iter().zip(sigs.as_chunks::<64>().0) {
        EndpointId::from_bytes(key)?.verify(body, &Signature::from_bytes(sig))?;
    }
    Ok(keys)
}
fn transaction<T>(change: impl FnOnce(&mut Vault) -> Result<(T, bool)>) -> Result<T> {
    let _guard = LOCK
        .lock()
        .map_err(|_| anyhow::anyhow!("Správa identit je nedostupná."))?;
    let path = location()?;
    let mut v = Vault::read(&path)?;
    // A read-only view on a second PC must allow importing the already
    // migrated profile before generating a different ML-DSA key.
    let (value, write) = change(&mut v)?;
    if write {
        v.complete();
        for key in v.keys() {
            v.signer(key)?.check_existing()?;
        }
        v.save(&path)?;
    }
    *TRUSTED
        .lock()
        .map_err(|_| anyhow::anyhow!("Chyba kontaktů."))? = v.contacts.keys().copied().collect();
    Ok(value)
}
pub(super) fn existing_profile()->Result<hybrid::Signer>{
    #[cfg(test)]
    { profile_key() }
    #[cfg(not(test))]
    transaction(|v|{
        let root=v.root.as_ref().context("Nejdřív obnov identitu na kartě Záloha.")?;
        Ok((v.signer(root)?,false))
    })
}
pub fn view() -> Result<View> {
    transaction(|v| Ok((v.view(), false)))
}
#[cfg(not(test))]
pub(super) fn checkpoint_key() -> Result<hybrid::Signer> {
    transaction(|v| {
        let key = match v.root.as_ref() {
            Some(root) if v.seeds.contains_key(&public(root)) => v.signer(root)?,
            _ => hybrid::Signer::fresh(),
        };
        Ok((key, false))
    })
}
#[cfg(test)]
pub(crate) fn test_profile() -> [u8; 32] {
    *profile_key().unwrap().public().as_bytes()
}
#[cfg(test)]
pub(super) fn profile_key() -> Result<hybrid::Signer> {
    // Each loopback session has a dedicated runtime thread and an isolated
    // profile, never access the actual Windows user's signing identity.
    thread_local! { static SIGNER:hybrid::Signer=hybrid::Signer::fresh(); }
    Ok(SIGNER.with(Clone::clone))
}
#[cfg(not(test))]
pub(super) fn profile_key() -> Result<hybrid::Signer> {
    transaction(|v| {
        let changed = v.root.is_none();
        let root = *v.root.get_or_insert_with(rand::random);
        let migrated = v.complete();
        Ok((v.signer(&root)?, changed || migrated))
    })
}
pub(super) fn acquire(
    room: Hash,
    old: Option<&SecretKey>,
    title: String,
) -> Result<(hybrid::Signer, SecretKey, Option<hybrid::Signer>)> {
    transaction(|v| {
        let added = v.adopt(room, old, title)?;
        let changed = v.complete() || added;
        let item = &v.rooms[&room];
        Ok((
            (
                v.signer(v.root.as_ref().context("Chybí identita.")?)?,
                SecretKey::from_bytes(&item.device),
                item.legacy
                    .as_ref()
                    .map(|seed| v.signer(seed))
                    .transpose()?,
            ),
            changed,
        ))
    })
}
// Forgetting the local counter requires a fresh device, never a new room identity.
pub(super) fn reset_device(room: Hash, old: Option<&SecretKey>, title: String) -> Result<()> {
    transaction(|v| {
        v.adopt(room, old, title)?;
        v.rooms.get_mut(&room).unwrap().device = rand::random();
        Ok(((), true))
    })
}
pub fn label(room: Hash, title: &str) -> Result<()> {
    transaction(|v| {
        let Some(i) = v.rooms.get_mut(&room) else {
            return Ok(((), false));
        };
        i.title = title.to_owned();
        Ok(((), true))
    })
}
pub fn remove(room: Option<Hash>, expected: Hash) -> Result<()> {
    let saved = history::History::load();
    ensure!(
        saved.error.is_none(),
        "Seznam místností nelze zkontrolovat."
    );
    transaction(|v| {
        if let Some(room) = room {
            ensure!(
                !saved.entries.iter().any(|e| room_id(&e.code) == Some(room)),
                "Nejdřív zapomeň tuto místnost."
            );
            ensure!(
                v.rooms
                    .get(&room)
                    .and_then(|i| i.legacy.as_ref().map(public))
                    == Some(expected),
                "Klíč se změnil."
            );
            v.rooms.remove(&room);
            if let Some(mut seed) = v.seeds.remove(&expected) {
                seed.zeroize();
            }
            v.contacts.retain(|(r, _), _| r != &room);
        } else {
            ensure!(
                saved.entries.is_empty(),
                "Nejdřív zapomeň všechny uložené místnosti."
            );
            ensure!(
                v.root.as_ref().map(public) == Some(expected),
                "Klíč se změnil."
            );
            *v = Vault::default();
        }
        Ok(((), true))
    })
}
pub fn trust(room: Hash, key: Hash, title: Option<String>) -> Result<()> {
    let pair = combined(&key).context("Chybí hybridní otisk kontaktu.")?;
    transaction(|v| {
        v.contacts.remove(&(room, key));
        let key = pair;
        if let Some(n) = title {
            v.contacts.insert((room, key), n);
        } else {
            v.contacts.remove(&(room, key));
        }
        Ok(((), true))
    })
}
pub(super) fn key(password: &str, salt: &[u8]) -> Result<aead::LessSafeKey> {
    ensure!(
        password.chars().count() >= 12 && password.len() <= 1024,
        "Heslo musí mít nejméně 12 znaků."
    );
    let mut bytes = Zeroizing::new([0u8; 32]);
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(600_000).unwrap(),
        salt,
        password.as_bytes(),
        bytes.as_mut(),
    );
    Ok(aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_256_GCM, &*bytes)
            .map_err(|_| anyhow::anyhow!("Chyba klíče."))?,
    ))
}
fn seal(v: &mut Vault, password: &str) -> Result<Vec<u8>> {
    let salt = rand::random::<[u8; 16]>();
    let nonce = rand::random::<[u8; 12]>();
    let cipher = key(password, &salt)?;
    // Backups never clone a device's signing key or its sequence counter.
    for i in v.rooms.values_mut() {
        i.device.zeroize();
    }
    let mut data = v.encode()?;
    let header = [FORMAT, &salt, &nonce].concat();
    cipher
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(&header),
            &mut *data,
        )
        .map_err(|_| anyhow::anyhow!("Nelze zašifrovat zálohu."))?;
    Ok([header.as_slice(), data.as_slice()].concat())
}
fn unseal(bytes: &mut [u8], password: &str) -> Result<Vault> {
    let magic = if bytes.starts_with(FORMAT) {
        FORMAT
    } else if bytes.starts_with(PREVIOUS) {
        PREVIOUS
    } else {
        MAGIC
    };
    ensure!(
        bytes.starts_with(magic) && bytes.len() > magic.len() + 44,
        "Neplatná záloha."
    );
    let (header, body) = bytes.split_at_mut(magic.len() + 28);
    let cipher = key(password, &header[magic.len()..magic.len() + 16])?;
    let plain = cipher
        .open_in_place(
            aead::Nonce::assume_unique_for_key(header[magic.len() + 16..].try_into()?),
            aead::Aad::from(&*header),
            body,
        )
        .map_err(|_| anyhow::anyhow!("Nesprávné heslo nebo poškozená záloha."))?;
    ensure!(
        plain.starts_with(FORMAT) == (magic == FORMAT)
            && plain.starts_with(PREVIOUS) == (magic == PREVIOUS)
    );
    Vault::decode(plain)
}
pub fn backup(file: &Path, password: &str) -> Result<usize> {
    let mut copy = transaction(|v| {
        let changed = v.complete();
        Ok((Vault::decode(&v.encode()?)?, changed))
    })?;
    ensure!(copy.root.is_some(), "Identita zatím nevznikla.");
    ensure!(
        file.extension().is_some_and(
            |s| s.eq_ignore_ascii_case("bwidentity") || s.eq_ignore_ascii_case("wridentity")
        ),
        "Ulož zálohu identity s příponou .bwidentity."
    );
    atomic(file, &seal(&mut copy, password)?)?;
    Ok(copy.rooms.len())
}
pub fn recover(file: &Path, password: &str) -> Result<usize> {
    ensure!(file.metadata()?.len() < MAX, "Příliš velká záloha.");
    let mut bytes = Zeroizing::new(std::fs::read(file)?);
    let v = unseal(&mut bytes, password)?;
    transaction(|old| Ok((old.merge(v)?, true)))
}

#[derive(Default, PartialEq, Clone)]
pub struct Status {
    pub storage: super::archive::storage::Usage,
    pub room: Hash,
    pub own: Hash,
    pub device: Hash,
    pub members: Vec<(String, Hash, Hash)>,
    pub devices: Vec<(Hash, bool)>,
    pub heads: usize,
    pub events: usize,
    pub classical: usize,
    pub wait_for_trust: bool,
    pub archived: usize,
    pub remaining: u64,
    pub syncing: bool,
    pub older: bool,
    pub persistent: bool,
    pub failed: bool,
    pub repairing: Option<usize>,
    pub missing: usize,
    pub conflicts: usize,
    pub edits: usize,
    pub confirmed: usize,
    pub records: usize,
    pub checkpoint: Hash,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrate_old_room_keys_and_keep_public_key() -> Result<()> {
        let x: Hash = rand::random();
        let y: Hash = rand::random();
        let old = BTreeMap::from([
            ([1u8; 32], (x, [3u8; 32], "A")),
            ([2; 32], (y, [4; 32], "B")),
        ]);
        let data = postcard::to_allocvec(&(old, BTreeMap::<(Hash, Hash), String>::new()))?;
        let mut v = Vault::decode(&data)?;
        assert_eq!(v.view().public, Some(public(&x)));
        assert_eq!(v.rooms[&[2; 32]].legacy, Some(y));
        v.adopt([5; 32], None, "C".into())?;
        let mut reread = Vault::decode(&v.encode()?)?;
        assert_eq!(reread.view().public, v.view().public);
        assert_eq!(reread.merge(Vault::decode(&data)?)?, 0);
        assert_eq!(reread.rooms[&[2; 32]].device, [4; 32]);
        assert!(reread.rooms[&[5; 32]].legacy.is_none());
        Ok(())
    }
    #[test]
    fn v2_to_v3_does_not_replace_an_existing_pair() -> Result<()> {
        let seed: Hash = rand::random();
        let data = postcard::to_allocvec(&(
            Some(seed),
            BTreeMap::<Hash, Identity>::new(),
            BTreeMap::<(Hash, Hash), String>::new(),
        ))?;
        let old = [PREVIOUS, &data].concat();
        let mut v = Vault::decode(&old)?;
        assert!(v.complete());
        let fp = v.view().hybrid.unwrap();
        assert_eq!(v.view().public, Some(public(&seed)));
        let mut second = Vault::decode(&old)?;
        assert!(second.view().hybrid.is_none());
        second.merge(Vault::decode(&v.encode()?)?)?;
        assert_eq!(second.view().hybrid, Some(fp));
        let mut restored = Vault::decode(&v.encode()?)?;
        assert!(!restored.complete());
        restored.merge(Vault::decode(&old)?)?;
        assert_eq!(restored.view().hybrid, Some(fp));
        let mut collision = Vault::decode(&old)?;
        collision.complete();
        assert!(restored.merge(collision).is_err());
        assert_eq!(restored.view().hybrid, Some(fp));
        assert!(Vault::decode(&[FORMAT, &data].concat()).is_err());
        Ok(())
    }
    #[test]
    fn vault_migration_preserves_hybrid_identity_and_room_devices() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("wallet.dpapi");
        let mut v = Vault::default();
        let old = SecretKey::from_bytes(&rand::random());
        v.adopt([1; 32], None, "První".into())?;
        v.adopt([2; 32], Some(&old), "Druhá".into())?;
        v.save(&path)?;
        let before = v.view();
        let fixture = v.encode()?;
        crate::vault::test_migrate(dir.path())?;
        crate::vault::lock();
        let encrypted = std::fs::read(&path)?;
        assert!(Vault::read(&path).is_err());
        assert!(v.save(&path).is_err());
        assert_eq!(std::fs::read(&path)?, encrypted);
        crate::vault::test_unlock();
        let mut after = Vault::read(&path)?;
        assert!(after.encode()? == fixture);
        assert!(before.hybrid.is_some() && after.view().hybrid == before.hybrid);
        assert!(after.rooms[&[2; 32]].legacy == Some(old.to_bytes()));
        after.adopt([3; 32], None, "Třetí".into())?;
        after.save(&path)?;
        assert_eq!(Vault::read(&path)?.view().hybrid, before.hybrid);
        Ok(())
    }

    #[test]
    fn encrypted_identity_restore_and_collision() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("wallet.dpapi");
        let (a, b) = (rand::random(), rand::random());
        let mut v = Vault::default();
        let old = SecretKey::from_bytes(&rand::random());
        v.adopt(a, Some(&old), "Modrá".into())?;
        v.adopt(b, None, "Zelená".into())?;
        v.save(&path)?;
        let mut original = Vault::read(&path)?;
        let x = original.view().public;
        let fp = original.view().hybrid.unwrap();
        assert_eq!(x, Some(*old.public().as_bytes()));
        assert!(original.rooms.values().all(|i| i.legacy.is_none()));
        assert_ne!(original.rooms[&a].device, original.rooms[&b].device);
        let device = original.rooms[&a].device;
        let password = "testovací heslo pouze pro testy";
        let mut bytes = seal(&mut original, password)?;
        assert!(
            !bytes
                .windows(32)
                .any(|s| s == old.to_bytes() || s == device)
        );
        assert!(unseal(&mut bytes.clone(), "nesprávné heslo").is_err());
        let mut tampered = bytes.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(unseal(&mut tampered, password).is_err());
        let mut empty = Vault::default();
        assert_eq!(empty.merge(unseal(&mut bytes, password)?)?, 2);
        assert_eq!(empty.view().public, x);
        assert_eq!(empty.view().hybrid, Some(fp));
        assert_ne!(empty.rooms[&a].device, device);
        let mut conflicting = Vault::default();
        conflicting.adopt(b, None, "Zelená".into())?;
        assert!(empty.merge(conflicting).is_err());
        assert_eq!(empty.view().public, x);
        assert_eq!(empty.view().hybrid, Some(fp));
        Ok(())
    }
}
