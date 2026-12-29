//! Room customization is a separate signed Merkle DAG. Its replaceable heads
//! never enter the immutable message log. A policy is an owner checkpoint.
//! Each delegated head commits to that checkpoint and its own predecessor.
use super::*;
use archive::{Hash, digest};
use history::ambience::{Accent, Pattern, Theme};
use iroh::EndpointId;
use std::path::PathBuf;
const DOMAIN: &[u8] = b"BitWave/room-settings/1\0";
const MAX_PEOPLE: usize = 24;
const MAX_RECORD: usize = 60 * 1024;
const ZERO: Hash = [0; 32];

pub const DESIGN: u8 = 1;
pub const WELCOME: u8 = 2;
pub const PACK: u8 = 4;
pub const SHARE: u8 = 8;
pub const ALL: u8 = DESIGN | WELCOME | PACK | SHARE;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
    pub name: String,
    pub icon: String,
    pub color: [u8; 3],
    pub gradient: Option<[u8; 3]>,
    pub rights: u8,
}
impl Role {
    pub fn new(name: &str, icon: &str, color: [u8; 3], rights: u8) -> Self {
        Self {
            name: name.into(),
            icon: icon.into(),
            color,
            gradient: None,
            rights,
        }
    }
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    pub roles: Vec<Role>,
    pub members: BTreeMap<Hash, u8>,
    pub default: u8,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            roles: vec![
                Role::new("Administrátor", "◆", [125, 201, 255], ALL),
                Role::new("Moderátor", "★", [179, 154, 255], WELCOME | PACK | SHARE),
                Role::new("Člen", "●", [108, 226, 194], SHARE),
                Role::new("Host", "○", [180, 192, 209], 0),
            ],
            members: Default::default(),
            default: 2,
        }
    }
}
impl Policy {
    pub fn role(&self, key: &Hash) -> Option<&Role> {
        self.roles
            .get(*self.members.get(key).unwrap_or(&self.default) as usize)
    }
}
/// Normalized in the importing client. No remote codec, file path or URL.
/// RGB565, zero reserved for transparency. Frames have fixed dimensions.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Art {
    pub data: Vec<u8>,
    pub frames: u8,
}
impl Art {
    pub fn size(&self, banner: bool) -> [usize; 2] {
        match (banner, self.frames > 1) {
            (true, false) => [288, 72],
            (true, true) => [144, 36],
            (false, false) => [48, 48],
            (false, true) => [24, 24],
        }
    }
    fn valid(&self, wide: bool) -> bool {
        let [w, h] = self.size(wide);
        self.frames <= 4 && self.data.len() == w * h * 2 * self.frames as usize
    }
}
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Style {
    pub title: String,
    pub tag: String,
    pub icon: Art,
    pub banner: Art,
    pub theme: Option<Theme>,
    pub accent: Option<Accent>,
    pub pattern: Option<Pattern>,
    pub scheme: Option<u8>,
    pub tint: Option<[u8; 3]>,
    pub glow: Option<u8>,
    pub speed: Option<u8>,
    pub acrylic: Option<u8>,
    pub ambience: Option<u8>,
}
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub description: String,
    pub greeting: String,
    pub rules: String,
    pub image: Art,
}
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pack {
    pub emoji: Vec<(String, Art)>,
    pub sounds: Vec<u8>,
    pub clips: Vec<(String, Vec<u8>)>,
}
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub about: String,
    pub color: Option<[u8; 3]>,
    pub banner: Art,
    pub chime: Option<u8>,
    pub shimmer: bool,
}
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, std::hash::Hash, Serialize, Deserialize,
)]
pub enum Slot {
    Policy,
    Style,
    Welcome,
    Wall,
    Pack,
    Profile(Hash),
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Value {
    Policy(Policy),
    Style(Style),
    Welcome(Welcome),
    Wall(Art),
    Pack(Pack),
    Profile(Profile),
}
fn plain(s: &str, n: usize) -> bool {
    s.chars().count() <= n
        && !s.chars().any(|c| {
            (c.is_control() && c != '\n')
                || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200e}'|'\u{200f}')
        })
}
impl Value {
    pub fn slot(&self, author: Hash) -> Slot {
        match self {
            Self::Policy(_) => Slot::Policy,
            Self::Style(_) => Slot::Style,
            Self::Welcome(_) => Slot::Welcome,
            Self::Wall(_) => Slot::Wall,
            Self::Pack(_) => Slot::Pack,
            Self::Profile(_) => Slot::Profile(author),
        }
    }
    pub fn valid(&self) -> bool {
        match self {
            Self::Policy(p) => {
                (1..=12).contains(&p.roles.len())
                    && p.members.len() <= 128
                    && (p.default as usize) < p.roles.len()
                    && p.members.values().all(|i| (*i as usize) < p.roles.len())
                    && p.roles.iter().enumerate().all(|(i, r)| {
                        valid_title(&r.name)
                            && r.rights & !ALL == 0
                            && plain(&r.icon, 3)
                            && !r.icon.contains('\n')
                            && !r.name.eq_ignore_ascii_case("Zakladatel")
                            && r.name.to_lowercase() != "vlastník"
                            && !p.roles[..i]
                                .iter()
                                .any(|s| s.name.to_lowercase() == r.name.to_lowercase())
                    })
            }
            Self::Style(s) => {
                (s.title.is_empty() || valid_title(&s.title))
                    && s.tag.len() <= 4
                    && s.tag.bytes().all(|c| c.is_ascii_alphanumeric())
                    && s.icon.valid(false)
                    && s.banner.valid(true)
                    && s.scheme.is_none_or(|v| v < 6)
                    && [s.glow, s.acrylic].into_iter().flatten().all(|v| v <= 100)
                    && s.speed.is_none_or(|v| v <= 200)
                    && s.ambience.is_none_or(|v| v < 8)
            }
            Self::Welcome(w) => {
                plain(&w.description, 180)
                    && plain(&w.greeting, 280)
                    && plain(&w.rules, 1200)
                    && w.image.valid(true)
            }
            Self::Wall(a) => a.valid(true),
            Self::Pack(p) => {
                p.emoji.len() <= 8
                    && p.clips.len() <= 4
                    && p.clips.iter().all(|(name, data)| {
                        valid_title(name) && (300..=12000).contains(&data.len())
                    })
                    && p.clips.iter().map(|(_, data)| data.len()).sum::<usize>() <= 12000
                    && p.sounds.len() <= 8
                    && p.sounds.iter().all(|n| *n < 8)
                    && p.emoji
                        .iter()
                        .all(|(s, a)| valid_title(s) && a.frames > 0 && a.valid(false))
            }
            Self::Profile(p) => {
                plain(&p.about, 240) && p.banner.valid(true) && p.chime.is_none_or(|n| n < 4)
            }
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Body {
    scope: Hash,
    author: Hash,
    fingerprint: Hash,
    revision: u64,
    previous: Hash,
    policy: Hash,
    nonce: Hash,
    value: Value,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Record {
    body: Body,
    signature: Vec<u8>,
}
impl Record {
    fn bytes(body: &Body) -> Result<Vec<u8>> {
        Ok(postcard::to_allocvec(&(DOMAIN, body))?)
    }
    fn id(&self) -> Hash {
        digest(&self.signature)
    }
    fn key(&self) -> Slot {
        self.body.value.slot(self.body.author)
    }
    pub(super) fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_RECORD {
            return None;
        }
        let (r, tail) = postcard::take_from_bytes::<Self>(bytes).ok()?;
        (tail.is_empty() && r.signature.len() == hybrid::LEN && r.body.value.valid()).then_some(r)
    }
}

#[derive(Default, Clone)]
pub struct Board {
    rows: BTreeMap<Slot, Arc<Record>>,
    pub scope: Hash,
}
impl Board {
    pub fn get(&self, slot: Slot) -> Option<&Value> {
        self.rows.get(&slot).map(|r| &r.body.value)
    }
    pub fn owner(&self) -> Option<Hash> {
        self.rows.get(&Slot::Policy).map(|r| r.body.author)
    }
    pub fn style(&self) -> Option<&Style> {
        if let Some(Value::Style(v)) = self.get(Slot::Style) {
            Some(v)
        } else {
            None
        }
    }
    pub fn profile(&self, id: Hash) -> Option<&Profile> {
        if let Some(Value::Profile(v)) = self.get(Slot::Profile(id)) {
            Some(v)
        } else {
            None
        }
    }
    pub fn role(&self, key: &Hash) -> Option<&Role> {
        if let Some(Value::Policy(p)) = self.get(Slot::Policy) {
            p.role(key)
        } else {
            None
        }
    }
    pub fn rights(&self, key: &Hash) -> u8 {
        if self.owner() == Some(*key) {
            ALL
        } else {
            self.role(key).map_or(SHARE, |r| r.rights)
        }
    }
    pub fn allows(&self, author: Hash, k: Slot) -> bool {
        match k {
            Slot::Profile(key) => author == key,
            Slot::Policy => self.owner() == Some(author),
            Slot::Style | Slot::Wall => self.rights(&author) & DESIGN != 0,
            Slot::Welcome => self.rights(&author) & WELCOME != 0,
            Slot::Pack => self.rights(&author) & PACK != 0,
        }
    }
    pub fn id(&self, k: Slot) -> Hash {
        self.rows.get(&k).map_or(ZERO, |r| r.id())
    }
    pub fn edit(&self, author: Hash, value: Value) -> Edit {
        Edit {
            scope: self.scope,
            base: self.id(value.slot(author)),
            policy: self.id(Slot::Policy),
            value,
        }
    }
}
pub struct Edit {
    scope: Hash,
    base: Hash,
    policy: Hash,
    value: Value,
}

// Existing DHT descriptors retain their size. A random 256-bit opening stays
// inside the encrypted room. The invitation commits to the founder's TWO keys.
// No first arrival, saved alias, DHT announcer or relay can claim an old room.
fn commitment(owner: Hash, fp: Hash, nonce: Hash, public: bool, live: bool) -> Key {
    digest(
        &postcard::to_allocvec(&(b"BitWave/room-owner/1", owner, fp, nonce, public, live)).unwrap(),
    )[..24]
        .try_into()
        .unwrap()
}
pub(super) fn create(ticket: &mut Ticket) -> Result<Option<Hash>> {
    if !matches!(ticket.1, Route::Live | Route::Dht | Route::Public(_)) {
        return Ok(None);
    }
    let s = identity::profile_key()?;
    let nonce = rand::random();
    let id = commitment(
        *s.public().as_bytes(),
        s.fingerprint(),
        nonce,
        ticket.listing().is_some(),
        ticket.live_only(),
    );
    if let Some(r) = ticket.listing() {
        let mut r = r.clone();
        r.id = id;
        *ticket = r.ticket()?;
    } else {
        ticket.0 = id;
    }
    Ok(Some(nonce))
}
fn bound(ticket: &Ticket, b: &Body) -> bool {
    if let Some(a) = ticket.access() {
        let owner = a.owner();
        return b.nonce == ZERO && owner.ed == b.author && owner.fp == b.fingerprint;
    }
    matches!(ticket.1, Route::Live | Route::Dht | Route::Public(_))
        && commitment(
            b.author,
            b.fingerprint,
            b.nonce,
            ticket.listing().is_some(),
            ticket.live_only(),
        ) == ticket.listing().map_or(ticket.0, |r| r.id)
}
fn scope(t: &Ticket) -> Hash {
    t.access().map_or_else(|| archive::scope(t), |a| a.id())
}

pub(super) struct Store {
    pub view: Board,
    pub dirty: bool,
    file: Option<PathBuf>,
    retry: Option<std::time::Instant>,
    private_profiles: Option<Hash>,
}

pub(super) fn alongside(ticket: &Ticket, archive: &std::path::Path) -> PathBuf {
    // When an access key rotates a new epoch can share the previous archive.
    // Keep distinct credentials for each epoch, even on the same machine.
    if let Some(a) = ticket.access() {
        archive.with_file_name(format!("{}.custom", B64.encode(a.id())))
    } else {
        archive.with_extension("custom")
    }
}
fn location(ticket: &Ticket) -> Result<PathBuf> {
    let archive = crate::vault::root()?
        .join("chat")
        .join(format!("{}.dpapi", B64.encode(archive::scope(ticket))));
    Ok(alongside(ticket, &archive))
}
pub(super) fn validate(t: &Ticket, bytes: &[u8]) -> Result<Board> {
    let mut view = Board {
        scope: scope(t),
        ..Default::default()
    };
    if bytes.is_empty() {
        return Ok(view);
    }
    ensure!(bytes.len() < 3 * 1024 * 1024 && !matches!(t.1, Route::Pair));
    let (records, rest) = postcard::take_from_bytes::<Vec<Record>>(bytes)?;
    ensure!(rest.is_empty() && records.len() <= MAX_PEOPLE + 5);
    for r in records {
        ensure!(
            postcard::to_allocvec(&r)?.len() <= MAX_RECORD && !view.rows.contains_key(&r.key())
        );
        ensure!(view.take(t, Arc::new(r))?);
    }
    Ok(view)
}
pub(super) fn snapshot(t: &Ticket, path: &std::path::Path) -> Result<zeroize::Zeroizing<Vec<u8>>> {
    if !path.try_exists()? {
        return Ok(Default::default());
    }
    ensure!(path.metadata()?.len() < 3 * 1024 * 1024);
    let bytes = zeroize::Zeroizing::new(history::protect(&std::fs::read(path)?, false)?);
    ensure!(!bytes.is_empty());
    validate(t, &bytes)?;
    Ok(bytes)
}
// Endorse a fresh set of heads before the next access epoch becomes durable.
// Never re-sign other people's profiles or act on behalf of a new owner.
fn reissue(old: &Board, next: &Ticket, signer: &hybrid::Signer) -> Result<Board> {
    let me = *signer.public().as_bytes();
    ensure!(old.owner() == Some(me) && next.access().is_some_and(|a| a.owner().ed == me));
    let mut board = Board {
        scope: scope(next),
        ..Default::default()
    };
    for (slot, r) in &old.rows {
        if matches!(slot,Slot::Profile(k) if k!=&me) {
            continue;
        }
        board.issue(next, signer, r.body.value.clone(), ZERO)?;
    }
    Ok(board)
}
pub(super) fn rotate(old: &Ticket, next: &Ticket, signer: &hybrid::Signer) -> Result<()> {
    let source = location(old)?;
    let owner = next.access().context("Chybí nová epocha.")?.owner();
    if owner.ed != *signer.public().as_bytes() {
        return Ok(());
    }
    let bytes = snapshot(old, &source)?;
    let old_view = validate(old, &bytes)?;
    let board = reissue(&old_view, next, signer)?;
    let dest = location(next)?;
    ensure!(!dest.try_exists()?);
    let mut store = Store {
        view: Default::default(),
        dirty: false,
        file: Some(dest),
        retry: None,
        private_profiles: None,
    };
    store.commit(board)
}
pub(super) fn forget(t: &Ticket) -> std::io::Result<()> {
    let p = location(t).map_err(std::io::Error::other)?;
    if p.try_exists()? {
        std::fs::remove_file(p)?;
    }
    Ok(())
}
impl Board {
    fn take(&mut self, t: &Ticket, r: Arc<Record>) -> Result<bool> {
        let b = &r.body;
        let k = r.key();
        ensure!(
            b.scope == self.scope && b.value.valid() && b.revision > 0 && b.revision <= 1_000_000
        );
        if k == Slot::Policy {
            ensure!(
                bound(t, b) && b.policy == ZERO,
                "Neplatný původ správy místnosti."
            );
        } else {
            ensure!(
                b.nonce == ZERO && self.allows(b.author, k),
                "Chybí oprávnění ke změně."
            );
            if matches!(k, Slot::Profile(_)) {
                ensure!(
                    b.policy == ZERO
                        && (self.rows.contains_key(&k)
                            || self
                                .rows
                                .keys()
                                .filter(|k| matches!(k, Slot::Profile(_)))
                                .count()
                                < MAX_PEOPLE),
                    "Limit profilů v místnosti."
                );
            } else {
                ensure!(
                    b.policy != ZERO && b.policy == self.id(Slot::Policy),
                    "Role se změnily."
                );
            }
        }
        ensure!((b.revision == 1) == (b.previous == ZERO));
        // A signed checkpoint lets late participants catch up without old artwork.
        // For simultaneous writes under the same policy the signature digest breaks ties.
        if let Some(old) = self.rows.get(&k)
            && (old.body.revision, old.id()) >= (b.revision, r.id())
        {
            return Ok(false);
        }
        let id = EndpointId::from_bytes(&b.author)?;
        let bytes = Record::bytes(b)?;
        hybrid::verify_binding(id, &bytes, &r.signature, b.fingerprint)?;
        hybrid::verify(id, &bytes, &r.signature)?;
        if k == Slot::Policy {
            self.rows.retain(|slot, _| matches!(slot, Slot::Profile(_)));
        }
        self.rows.insert(k, r);
        Ok(true)
    }
    fn issue(&mut self, t: &Ticket, s: &hybrid::Signer, value: Value, nonce: Hash) -> Result<()> {
        let author = *s.public().as_bytes();
        let k = value.slot(author);
        let body = Body {
            scope: self.scope,
            author,
            fingerprint: s.fingerprint(),
            value,
            nonce,
            revision: self.rows.get(&k).map_or(1, |r| r.body.revision + 1),
            previous: self.id(k),
            policy: if matches!(k, Slot::Policy | Slot::Profile(_)) {
                ZERO
            } else {
                self.id(Slot::Policy)
            },
        };
        let signature = s.sign(&Record::bytes(&body)?)?;
        let r = Arc::new(Record { body, signature });
        ensure!(postcard::to_allocvec(r.as_ref())?.len() <= MAX_RECORD);
        ensure!(self.take(t, r)?);
        Ok(())
    }
    pub(super) fn records(&self) -> impl Iterator<Item = &Arc<Record>> {
        self.rows.values()
    }
}
impl Record {
    pub(super) fn personal(&self) -> Option<Hash> {
        if let Slot::Profile(key) = self.key() {
            Some(key)
        } else {
            None
        }
    }
    pub(super) fn policy(&self) -> bool {
        self.key() == Slot::Policy
    }
}
impl Store {
    pub(super) fn open(
        t: &Ticket,
        nonce: Option<Hash>,
        s: &hybrid::Signer,
        remember: bool,
    ) -> Result<Self> {
        let file = if remember && !cfg!(test) && !matches!(t.1, Route::Pair) {
            Some(location(t)?)
        } else {
            None
        };
        let mut store = Self {
            view: Board {
                scope: scope(t),
                ..Default::default()
            },
            file,
            retry: None,
            dirty: true,
            private_profiles: t.live_only().then_some(*s.public().as_bytes()),
        };
        if let Some(p) = store.file.as_ref()
            && p.try_exists()?
        {
            ensure!(p.metadata()?.len() < 3 * 1024 * 1024);
            let bytes = zeroize::Zeroizing::new(history::protect(&std::fs::read(p)?, false)?);
            ensure!(!bytes.is_empty());
            store.view = validate(t, &bytes)?;
        }
        if store.view.owner().is_none()
            && (nonce.is_some()
                || t.access()
                    .is_some_and(|a| a.owner().ed == *s.public().as_bytes()))
        {
            let mut view = store.view.clone();
            view.issue(
                t,
                s,
                Value::Policy(Policy::default()),
                nonce.unwrap_or(ZERO),
            )?;
            store.commit(view)?;
        }
        Ok(store)
    }
    fn commit(&mut self, view: Board) -> Result<()> {
        if let Some(path) = &self.file {
            let rows = view
                .rows
                .values()
                .filter(|r| {
                    self.private_profiles
                        .is_none_or(|me| r.personal().is_none_or(|author| author == me))
                })
                .map(Arc::as_ref)
                .collect::<Vec<_>>();
            let bytes = zeroize::Zeroizing::new(postcard::to_allocvec(&rows)?);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            durable::atomic(path, &history::protect(&bytes, true)?)?;
        }
        self.retry = None;
        self.view = view;
        self.dirty = true;
        Ok(())
    }
    pub(super) fn unsaved(&self) -> bool {
        self.retry.is_some()
    }
    pub(super) fn retry_write(&mut self) {
        if let Some(last) = self.retry
            && last.elapsed() >= Duration::from_secs(5)
            && self.commit(self.view.clone()).is_err()
        {
            self.retry = Some(std::time::Instant::now());
        }
    }
    pub(super) fn receive(&mut self, t: &Ticket, r: Arc<Record>) -> Result<bool> {
        let mut view = self.view.clone();
        if !view.take(t, r)? {
            return Ok(false);
        }
        // An unavailable disk must not preserve a revoked live grant.
        // Local edits, in contrast, are never advertised before commit.
        if self.unsaved() || self.commit(view.clone()).is_err() {
            self.retry.get_or_insert_with(std::time::Instant::now);
            self.view = view;
            self.dirty = true;
        }
        Ok(true)
    }
    pub(super) fn edit(
        &mut self,
        t: &Ticket,
        s: &hybrid::Signer,
        edit: Edit,
    ) -> Result<Vec<Arc<Record>>> {
        let author = *s.public().as_bytes();
        let k = edit.value.slot(author);
        ensure!(
            self.view.scope == edit.scope
                && self.view.id(k) == edit.base
                && self.view.id(Slot::Policy) == edit.policy,
            "Nastavení se mezitím změnilo. Otevři editor znovu."
        );
        ensure!(self.view.allows(author, k), "Chybí oprávnění.");
        ensure!(
            edit.value.valid(),
            "Zkontroluj názvy, délku textů a přiřazení rolí."
        );
        let mut next = self.view.clone();
        let nonce = if k == Slot::Policy {
            next.rows[&k].body.nonce
        } else {
            ZERO
        };
        next.issue(t, s, edit.value, nonce)?;
        if k == Slot::Policy {
            // The owner re-endorses the currently displayed content. Old grants
            // and all records referring to them stop working together.
            for (slot, old) in &self.view.rows {
                if !matches!(slot, Slot::Policy | Slot::Profile(_)) {
                    next.issue(t, s, old.body.value.clone(), ZERO)?;
                }
            }
        }
        let changed = next
            .rows
            .iter()
            .filter(|(slot, _)| self.view.id(**slot) != next.id(**slot))
            .map(|(_, r)| r.clone())
            .collect();
        self.commit(next)?;
        Ok(changed)
    }
}

#[cfg(test)]
pub(crate) fn fixture(values: Vec<Value>) -> Board {
    let mut t = RoomOptions::Private(false).ticket().unwrap();
    let nonce = create(&mut t).unwrap();
    let s = identity::profile_key().unwrap();
    let mut a = Store::open(&t, nonce, &s, false).unwrap();
    for v in values {
        let change = a.view.edit(a.view.owner().unwrap(), v);
        a.edit(&t, &s, change).unwrap();
    }
    a.view
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_bound_founder_can_delegate_and_revoke() -> Result<()> {
        for option in [
            RoomOptions::Private(false),
            RoomOptions::Public {
                title: "Klub".into(),
                live_only: true,
            },
            RoomOptions::Password {
                password: zeroize::Zeroizing::new("Dostatečně dlouhé heslo".to_string()),
                live_only: false,
            },
        ] {
            let mut t = option.ticket()?;
            let nonce = create(&mut t)?;
            let founder = identity::profile_key()?;
            let b = hybrid::Signer::fresh();
            let id = *b.public().as_bytes();
            let k = *founder.public().as_bytes();
            let mut a = Store::open(&t, nonce, &founder, false)?;
            assert_eq!(a.view.owner(), Some(k));
            let original = a.view.rows[&Slot::Policy].clone();
            let mut guest = Store::open(&t, None, &b, false)?;
            assert!(guest.receive(&t, original.clone())?);
            assert!(!guest.receive(&t, original.clone())?);
            let mut wrong = original.as_ref().clone();
            wrong.body.author = id;
            wrong.body.fingerprint = b.fingerprint();
            wrong.signature = b.sign(&Record::bytes(&wrong.body)?)?;
            assert!(guest.receive(&t, Arc::new(wrong)).is_err());
            let mut role = Policy::default();
            let unauthorized = guest.view.edit(id, Value::Policy(role.clone()));
            assert!(guest.edit(&t, &b, unauthorized).is_err());
            role.members.insert(id, 0);
            let grant = a.view.edit(k, Value::Policy(role.clone()));
            let list = a.edit(&t, &founder, grant)?;
            guest.receive(&t, list[0].clone())?;
            let style = Value::Style(Style {
                title: "Páteční večery".into(),
                ..Default::default()
            });
            let cmd = guest.view.edit(id, style);
            let update = guest.edit(&t, &b, cmd)?[0].clone();
            let mut damaged = update.as_ref().clone();
            damaged.signature[0] ^= 1;
            assert!(a.receive(&t, Arc::new(damaged)).is_err());
            assert!(a.receive(&t, update.clone())?);
            let stale = guest.view.edit(id, Value::Style(Default::default()));
            role.members.insert(id, 3);
            let revoke = a.view.edit(k, Value::Policy(role));
            for r in a.edit(&t, &founder, revoke)? {
                guest.receive(&t, r)?;
            }
            assert_eq!(guest.view.rights(&id), 0);
            assert!(guest.edit(&t, &b, stale).is_err());
            assert!(a.receive(&t, update).is_err());
            assert_eq!(guest.view.style().unwrap().title, "Páteční večery");
            let mut foreign = RoomOptions::Private(false).ticket()?;
            create(&mut foreign)?;
            assert!(
                Store::open(&foreign, None, &b, false)?
                    .receive(&foreign, original)
                    .is_err()
            );
        }
        Ok(())
    }
    #[test]
    fn reissued_settings_keep_design_but_old_records_are_stale() -> Result<()> {
        let mut t = RoomOptions::Private(false).ticket()?;
        let nonce = create(&mut t)?;
        let s = identity::profile_key()?;
        let mut store = Store::open(&t, nonce, &s, false)?;
        let owner = store.view.owner().unwrap();
        let style = store.view.edit(
            owner,
            Value::Style(Style {
                title: "Šachy".into(),
                ..Default::default()
            }),
        );
        let old = store.edit(&t, &s, style)?[0].clone();
        let mut archive = archive::Archive::new(&t);
        archive.use_profile()?;
        let (next, _) = epoch::rotate(
            &t,
            &mut archive,
            epoch::Request {
                expected: archive::scope(&t),
                password: zeroize::Zeroizing::new("Dlouhé heslo pro test".into()),
                transfer: None,
            },
        )?;
        let mut rotated = reissue(&store.view, &next, &s)?;
        assert_eq!(rotated.owner(), Some(owner));
        assert_eq!(rotated.style().unwrap().title, "Šachy");
        assert!(rotated.take(&next, old).is_err());
        assert!(reissue(&store.view, &next, &hybrid::Signer::fresh()).is_err());
        Ok(())
    }
    #[test]
    fn custom_disk_failure_still_revokes_and_local_edits_stay_private() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut t = RoomOptions::Private(false).ticket()?;
        let nonce = create(&mut t)?;
        let a = identity::profile_key()?;
        let b = hybrid::Signer::fresh();
        let k = *b.public().as_bytes();
        let mut owner = Store::open(&t, nonce, &a, false)?;
        let mut peer = Store::open(&t, None, &b, false)?;
        let file = dir.path().join("member.custom");
        peer.file = Some(file.clone());
        peer.receive(&t, owner.view.rows[&Slot::Policy].clone())?;
        let old = std::fs::read(&file)?;
        let change = owner.view.edit(
            owner.view.owner().unwrap(),
            Value::Policy(Policy {
                default: 3,
                ..Default::default()
            }),
        );
        let rec = owner.edit(&t, &a, change)?[0].clone();
        durable::FAIL_RENAME.set(Some("custom"));
        assert!(peer.receive(&t, rec)?);
        assert!(peer.unsaved());
        assert_eq!(peer.view.rights(&k), 0);
        assert_eq!(std::fs::read(&file)?, old);
        peer.retry = Some(std::time::Instant::now() - Duration::from_secs(6));
        peer.retry_write();
        assert!(!peer.unsaved());
        assert_eq!(validate(&t, &snapshot(&t, &file)?)?.rights(&k), 0);
        durable::FAIL_RENAME.set(Some("custom"));
        let edit = peer.view.edit(k, Value::Profile(Profile::default()));
        assert!(peer.edit(&t, &b, edit).is_err());
        assert!(peer.view.profile(k).is_none());
        Ok(())
    }
    #[test]
    fn legacy_no_claim_and_local_profile() -> Result<()> {
        let t = RoomOptions::Private(false).ticket()?;
        let s = identity::profile_key()?;
        let me = *s.public().as_bytes();
        let mut a = Store::open(&t, None, &s, false)?;
        assert_eq!(a.view.owner(), None);
        assert!(
            a.view
                .issue(&t, &s, Value::Policy(Default::default()), rand::random())
                .is_err()
        );
        let v = Value::Profile(Profile {
            about: "Ahoj".into(),
            ..Default::default()
        });
        let edit = a.view.edit(me, v);
        let rec = a.edit(&t, &s, edit)?[0].clone();
        assert_eq!(a.view.profile(me).unwrap().about, "Ahoj");
        let raw = postcard::to_allocvec(rec.as_ref())?;
        assert!(Record::decode(&raw[..raw.len() - 1]).is_none());
        assert!(
            !Value::Wall(Art {
                frames: 255,
                data: vec![0; 4]
            })
            .valid()
        );
        Ok(())
    }
}
