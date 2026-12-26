//! Room-scoped presentation data. Neither the signed chat documents nor
//! the DAG node IDs depend on this independently verifiable register.
use super::*;

const LIMIT: usize = 4096;
const AVATAR_LIMIT: usize = 1024;
pub(crate) const BATCH: usize = 10;

pub(crate) trait Value: Serialize + Ord {
    const DOMAIN: &'static [u8];
    const MAX_KEYS: usize;
    fn valid(&self) -> bool;
}
impl Value for String {
    const DOMAIN: &'static [u8] = b"BitWave/room-name/1\0";
    const MAX_KEYS: usize = LIMIT;
    fn valid(&self) -> bool {
        valid_name(self)
            && self.trim() == self
            && !self
                .chars()
                .any(|c| matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    }
}
impl Value for Vec<u8> {
    const DOMAIN: &'static [u8] = b"BitWave/room-avatar/1\0";
    const MAX_KEYS: usize = AVATAR_LIMIT;
    fn valid(&self) -> bool {
        // An empty signed value is a removal, which supersedes older images.
        self.is_empty() || self.len() == crate::picture::AVATAR_BYTES
    }
}
pub(crate) type Record = Signed<String>;
pub(crate) type Avatar = Signed<Vec<u8>>;
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Signed<T> {
    pub author: Hash,
    device: Hash,
    version: u64,
    value: T,
    signature: Vec<u8>,
    device_signature: Vec<u8>,
}
impl Avatar {
    pub fn pixels(&self) -> &[u8] {
        &self.value
    }
}
impl<T: Value> Signed<T> {
    pub(crate) fn hybrid(&self) -> bool {
        self.signature.len() == hybrid::LEN
    }
    fn payload(&self, room: &Hash) -> Result<Vec<u8>> {
        Ok(postcard::to_allocvec(&(
            T::DOMAIN,
            room,
            self.author,
            self.device,
            self.version,
            &self.value,
        ))?)
    }
    fn check(&self, room: &Hash) -> Result<()> {
        ensure!(self.version > 0 && self.author != self.device && self.value.valid());
        let data = self.payload(room)?;
        hybrid::stored(
            EndpointId::from_bytes(&self.author)?,
            &data,
            &self.signature,
        )?;
        EndpointId::from_bytes(&self.device)?.verify(
            &data,
            &Signature::from_bytes(self.device_signature.as_slice().try_into()?),
        )?;
        Ok(())
    }
    fn order(&self) -> (u64, &T, Hash) {
        (self.version, &self.value, self.device)
    }
}

#[derive(Clone, Default)]
struct Register<T>(Arc<BTreeMap<Hash, Arc<Signed<T>>>>);
impl<T: Value> Register<T> {
    fn restore(room: &Hash, rows: Vec<Signed<T>>) -> Result<Self> {
        ensure!(rows.len() <= T::MAX_KEYS);
        let mut map = BTreeMap::new();
        for r in rows {
            r.check(room)?;
            ensure!(map.insert(r.author, Arc::new(r)).is_none());
        }
        Ok(Self(Arc::new(map)))
    }
    fn merge(&mut self, room: &Hash, r: Signed<T>) -> Result<bool> {
        ensure!(r.signature.len() == hybrid::LEN);
        if let Some(old) = self.0.get(&r.author) {
            if r.order() <= old.order() {
                return Ok(false);
            }
        } else {
            ensure!(
                self.0.len() < T::MAX_KEYS,
                "V místnosti je příliš mnoho uložených profilů."
            );
        }
        ensure!(r.version <= now() + 300_000);
        r.check(room)?;
        Arc::make_mut(&mut self.0).insert(r.author, Arc::new(r));
        Ok(true)
    }
    fn sign(
        &mut self,
        room: &Hash,
        key: &hybrid::Signer,
        device: &SecretKey,
        value: T,
    ) -> Result<bool> {
        let author = *key.public().as_bytes();
        let old = self.0.get(&author);
        if old.is_some_and(|r| r.value == value && r.signature.len() == hybrid::LEN) {
            return Ok(false);
        }
        let version = old.map_or_else(now, |r| now().max(r.version.saturating_add(1)));
        let mut record = Signed {
            author,
            device: *device.public().as_bytes(),
            version,
            value,
            signature: vec![],
            device_signature: vec![],
        };
        let data = record.payload(room)?;
        record.signature = key.sign(&data)?;
        record.device_signature = device.sign(&data).to_bytes().to_vec();
        self.merge(room, record)
    }
}

#[derive(Clone, Default)]
pub(crate) struct Names {
    names: Register<String>,
    avatars: Register<Vec<u8>>,
}
impl Names {
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.names.0, &other.names.0) && Arc::ptr_eq(&self.avatars.0, &other.avatars.0)
    }
    pub fn get(&self, author: &Hash) -> Option<&str> {
        self.record(author).map(|r| r.value.as_str())
    }
    pub fn records(&self) -> impl Iterator<Item = &Record> {
        self.names.0.values().map(Arc::as_ref)
    }
    pub fn record(&self, key: &Hash) -> Option<&Record> {
        self.names.0.get(key).map(Arc::as_ref)
    }
    pub fn avatar(&self, key: &Hash) -> Option<&Arc<Avatar>> {
        self.avatars.0.get(key)
    }
    pub fn avatars(&self) -> impl Iterator<Item = &Avatar> {
        self.avatars.0.values().map(Arc::as_ref)
    }
    pub(super) fn encode(&self) -> Result<Vec<u8>> {
        if self.names.0.is_empty() && self.avatars.0.is_empty() {
            return Ok(vec![]);
        }
        let mut data = postcard::to_allocvec(&(*b"NAM1", self.records().collect::<Vec<_>>()))?;
        if !self.avatars.0.is_empty() {
            data.extend(postcard::to_allocvec(&(
                *b"AVA1",
                self.avatars().collect::<Vec<_>>(),
            ))?);
        }
        Ok(data)
    }
    pub(super) fn decode(room: &Hash, bytes: &[u8]) -> Result<Self> {
        if bytes.is_empty() {
            return Ok(Self::default());
        }
        let data = bytes
            .strip_prefix(b"NAM1")
            .context("Neplatná data přezdívek.")?;
        let (records, rest) = postcard::take_from_bytes::<Vec<Record>>(data)?;
        let names = Register::restore(room, records)?;
        let avatars = if rest.is_empty() {
            Register::default()
        } else {
            let data = rest
                .strip_prefix(b"AVA1")
                .context("Neplatná data profilových obrázků.")?;
            let (images, tail) = postcard::take_from_bytes::<Vec<Avatar>>(data)?;
            ensure!(tail.is_empty());
            Register::restore(room, images)?
        };
        Ok(Self { names, avatars })
    }
}
impl Archive {
    pub fn names(&self) -> &Names {
        &self.graph.names
    }
    // A first visit with no own history must not create a durable roster
    // of people who never wrote a message or changed their nickname.
    pub fn has_name_history(&self) -> bool {
        let me = self.secret.public();
        let old = self.legacy.as_ref().map(hybrid::Signer::public);
        self.names().get(me.as_bytes()).is_some()
            || self
                .entries
                .iter()
                .any(|e| e.author == me || Some(e.author) == old)
    }
    pub fn set_name(&mut self, name: &str) -> Result<Vec<Hash>> {
        self.sign_profile(name.to_owned(), |p| &mut p.names)
    }
    pub fn set_avatar(&mut self, pixels: Vec<u8>) -> Result<Vec<Hash>> {
        ensure!(pixels.valid(), "Neplatná velikost profilového obrázku.");
        self.sign_profile(pixels, |p| &mut p.avatars)
    }
    pub fn merge_avatar(&mut self, r: Avatar) -> bool {
        if self.writable()
            && !self.is_blocked(r.author, r.device)
            && self
                .graph
                .names
                .avatars
                .merge(&self.scope, r)
                .unwrap_or(false)
        {
            self.checkpoint();
            return true;
        }
        false
    }
    fn sign_profile<T: Value + Clone>(
        &mut self,
        value: T,
        select: impl FnOnce(&mut Names) -> &mut Register<T>,
    ) -> Result<Vec<Hash>> {
        ensure!(self.writable(), "Archiv je dočasně nedostupný.");
        let mut names = self.graph.names.clone();
        let register = select(&mut names);
        let mut changed = vec![];
        for key in std::iter::once(&self.secret).chain(self.legacy.iter()) {
            ensure!(
                !self.graph.blocked(key.public(), self.device.public()),
                "Pozastavený klíč zařízení."
            );
            if register.sign(&self.scope, key, &self.device, value.clone())? {
                changed.push(*key.public().as_bytes());
            }
        }
        if !changed.is_empty() {
            self.graph.names = names;
            self.checkpoint();
        }
        Ok(changed)
    }
    pub fn merge_names(&mut self, records: Vec<Record>) -> Vec<Hash> {
        if !self.writable() || records.len() > BATCH {
            return vec![];
        }
        let mut changed = vec![];
        for r in records {
            let author = r.author;
            if !self.is_blocked(author, r.device)
                && self
                    .graph
                    .names
                    .names
                    .merge(&self.scope, r)
                    .unwrap_or(false)
            {
                changed.push(author);
            }
        }
        if !changed.is_empty() {
            self.checkpoint();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rename_keeps_documents_ids_dag_and_cold_pages() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("archive.dpapi");
        let ticket = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&ticket);
        let mut other = Archive::new(&ticket);
        let foreign = other.create("Eva", "jiný klíč", &[], None)?;
        other.insert(foreign.clone(), Origin::Local)?;
        a.insert(foreign, Origin::History)?;
        assert!(!a.has_name_history());
        let mut original = vec![];
        for i in 0..(2 * PAGE + 3) {
            let raw = a.create("Eva", &format!("zpráva {i}"), &[], None)?;
            let id = a.insert(raw.clone(), Origin::Local)?.unwrap().details.id;
            original.push((id, raw));
        }
        assert!(a.has_name_history());
        let heads = a.graph.heads();
        let prefix = a.graph.prefix(a.graph.len());
        let nodes = postcard::to_allocvec(&a.graph.range(0, a.graph.len())?)?;
        let hashes = a.ids();
        let key = a.public();
        let portrait = crate::picture::avatar(&crate::picture::fixture(false))?;
        assert_eq!(a.set_avatar(portrait.clone())?, vec![key]);
        assert_eq!(a.set_name("Ela")?, vec![key]);
        assert!(a.set_name("Ela")?.is_empty());
        assert_eq!(a.names().get(&other.public()), None);
        assert_eq!(a.ids(), hashes);
        segments::commit(&path, &a.entries, a.graph.freeze(a.scope))?;
        let (_, records, graph) = load(&path, &a.scope)?;
        a.graph = graph;
        a.install_records(records)?;
        assert_eq!(a.names().avatar(&key).unwrap().pixels(), portrait);
        assert!(a.names().avatar(&other.public()).is_none());
        assert_eq!(a.graph.heads(), heads);
        assert_eq!(a.graph.prefix(a.graph.len()), prefix);
        assert_eq!(
            postcard::to_allocvec(&a.graph.range(0, a.graph.len())?)?,
            nodes
        );
        for (id, raw) in &original {
            let still = a.find(*id)?;
            assert_eq!(raw, &still);
            assert_eq!(Bundle::parse(&a.scope, &still)?.doc.id, *id);
        }
        let cold = a
            .select(Direction::Older(a.entries[PAGE].cursor()))
            .read()?;
        assert_eq!(cold.posts.len(), PAGE);
        for post in cold.posts {
            assert_eq!(post.name, "Eva");
            assert_eq!(a.names().get(&post.key), (post.key == key).then_some("Ela"));
        }
        let edit = a.revise(original[0].0, Some("po přejmenování"))?;
        let changed = a.insert(edit, Origin::Local)?.unwrap();
        assert_eq!(changed.details.id, original[0].0);
        assert_eq!(changed.name, "Eva");
        assert_eq!(a.names().get(&changed.key), Some("Ela"));
        Ok(())
    }
    #[test]
    fn avatars_are_room_bound_signed_and_removal_wins() -> Result<()> {
        let t = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&t);
        a.legacy = Some(hybrid::Signer::fresh());
        let mut b = Archive::new(&t);
        let mut other = Archive::new(&Ticket(rand::random(), Route::Dht));
        let image = crate::picture::avatar(&crate::picture::fixture(true))?;
        assert!(a.set_avatar(vec![0; 30]).is_err());
        let keys = a.set_avatar(image.clone())?;
        assert_eq!(keys.len(), 2);
        let old = a.names().avatar(&a.public()).unwrap().as_ref().clone();
        assert!(!other.merge_avatar(old.clone()));
        for i in 0..5 {
            let mut r = old.clone();
            match i {
                0 => r.value[0] ^= 1,
                1 => r.author = b.public(),
                2 => r.version += 1,
                3 => r.signature[0] ^= 1,
                _ => r.device_signature[0] ^= 1,
            }
            assert!(!b.merge_avatar(r));
        }
        assert!(b.merge_avatar(old.clone()));
        a.set_name("Eva")?;
        assert_eq!(a.names().avatar(&keys[1]).unwrap().pixels(), image);
        let newer = crate::picture::avatar(&crate::picture::fixture(false))?;
        assert_eq!(a.set_avatar(newer.clone())?, keys);
        assert!(b.merge_avatar(a.names().avatar(&a.public()).unwrap().as_ref().clone()));
        assert_eq!(b.names().avatar(&a.public()).unwrap().pixels(), newer);
        assert_eq!(a.set_avatar(vec![])?, keys);
        assert!(b.merge_avatar(a.names().avatar(&a.public()).unwrap().as_ref().clone()));
        let encoded = b.names().encode()?;
        b.graph.names = Names::decode(&b.scope, &encoded)?;
        assert!(!b.merge_avatar(old));
        assert!(b.names().avatar(&a.public()).unwrap().pixels().is_empty());
        assert_eq!(a.names().get(&a.public()), Some("Eva"));
        Ok(())
    }
    #[test]
    fn profile_is_room_bound_replay_safe_and_covers_legacy_authors() -> Result<()> {
        let ticket = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&ticket);
        let mut b = Archive::new(&ticket);
        let mut other = Archive::new(&Ticket(rand::random(), Route::Dht));
        a.legacy = Some(hybrid::Signer::fresh());
        let keys = a.set_name("Jan")?;
        assert_eq!(keys.len(), 2);
        let old = a.names().records().cloned().collect::<Vec<_>>();
        a.set_name("Honza")?;
        let updates = a.names().records().cloned().collect::<Vec<_>>();
        assert!(other.merge_names(updates.clone()).is_empty());
        for i in 0..5 {
            let mut r = updates[0].clone();
            match i {
                0 => r.value = "Cizí".into(),
                1 => r.author = b.public(),
                2 => r.version += 1,
                3 => r.signature[0] ^= 1,
                _ => r.device_signature[0] ^= 1,
            }
            assert!(b.merge_names(vec![r]).is_empty());
        }
        assert_eq!(b.merge_names(updates.clone()).len(), 2);
        assert!(b.merge_names(old).is_empty());
        assert!(b.merge_names(updates).is_empty());
        for key in keys {
            assert_eq!(b.names().get(&key), Some("Honza"));
        }
        assert!(a.set_name("   ").is_err());
        assert!(a.set_name("x\ny").is_err());
        assert!(Names::decode(&other.scope, &a.names().encode()?).is_err());
        Ok(())
    }
}
