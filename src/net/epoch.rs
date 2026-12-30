//! Signed access generations. Only the encrypted envelope and public chain
//! are shareable. The local archive slot and clear access key never travel.
use super::*;
use archive::{Hash, digest};
use iroh::EndpointId;
use password::Envelope;
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};
use zeroize::Zeroizing;

pub const PREFIX: &str = "bw2-";
pub const MAX_CODE: usize = 1_048_576;
const MAX_CHAIN: usize = 128;
const ZERO: Hash = [0; 32];
const STALE: &str = "Přístup byl zneplatněn. Vyžádej si novou pozvánku a heslo.";
const FORK: &str = "Rozporná historie přístupů. Ověř vlastníka a pozvánku jinou cestou.";

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Owner {
    pub ed: Hash,
    pub fp: Hash,
}
impl Owner {
    fn signer(s: &hybrid::Signer) -> Self {
        Self {
            ed: *s.public().as_bytes(),
            fp: s.fingerprint(),
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct Change {
    room: Hash,
    live: bool,
    migration: bool,
    number: u64,
    previous: Hash,
    signer: Owner,
    owner: Owner,
    key: Hash,
    envelope: Hash,
    count: u64,
    root: Hash,
    heads: Hash,
    at: u64,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Seal {
    change: Change,
    signature: Vec<u8>,
}
impl Change {
    fn bytes(&self) -> Result<Vec<u8>> {
        Ok(postcard::to_allocvec(&(b"BitWave/epoch/1", self))?)
    }
}
impl Seal {
    fn id(&self) -> Hash {
        digest(&self.change.bytes().expect("fixed schema"))
    }
    fn check(&self, previous: Option<&Seal>) -> Result<()> {
        let c = &self.change;
        if let Some(p) = previous {
            ensure!(
                c.number == p.change.number + 1
                    && c.previous == p.id()
                    && c.room == p.change.room
                    && c.live == p.change.live
                    && c.signer == p.change.owner
                    && c.migration == p.change.migration
                    && c.key != p.change.key
                    && c.count >= p.change.count,
                FORK
            );
        } else {
            ensure!(
                c.number == 1 && c.previous == ZERO && c.signer == c.owner,
                FORK
            );
            if !c.migration {
                ensure!(
                    c.count == 0 && c.room == origin(c.owner, c.key, c.live)?,
                    FORK
                );
            }
        }
        ensure!(c.count <= 16_777_216 && (c.count != 0 || c.root == digest(&[])));
        EndpointId::from_bytes(&c.owner.ed)?;
        hybrid::verify_binding(
            EndpointId::from_bytes(&c.signer.ed)?,
            &c.bytes()?,
            &self.signature,
            c.signer.fp,
        )
    }
}
fn origin(owner: Owner, key: Hash, live: bool) -> Result<Hash> {
    Ok(digest(&postcard::to_allocvec(&(
        b"BitWave/genesis/1",
        owner,
        key,
        live,
    ))?))
}
fn commitment(key: &Key) -> Hash {
    continuity::tag(key, b"BitWave/access-key/1")
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Invitation {
    pub envelope: Envelope,
    chain: Vec<Seal>,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Access {
    pub invite: Invitation,
    // Only the issuer keeps writing to its previous, fully flushed journal.
    pub slot: Option<Hash>,
}
impl Ticket {
    pub(super) fn access(&self) -> Option<&Access> {
        if let Route::Managed(a) = &self.1 {
            Some(a)
        } else {
            None
        }
    }
}
impl Invitation {
    fn last(&self) -> &Seal {
        self.chain.last().expect("validated chain")
    }
    pub fn id(&self) -> Hash {
        self.last().id()
    }
    fn verify(&self, key: &Key) -> Result<()> {
        ensure!((1..=MAX_CHAIN).contains(&self.chain.len()));
        let last = &self.last().change;
        ensure!(
            last.key == commitment(key)
                && last.live == self.envelope.live_only
                && last.envelope == digest(&postcard::to_allocvec(&self.envelope)?),
            "Pozvánka a klíč nesouhlasí."
        );
        for (i, s) in self.chain.iter().enumerate() {
            s.check(i.checked_sub(1).map(|p| &self.chain[p]))?;
        }
        Ok(())
    }
}
impl Access {
    pub(super) fn owner(&self) -> Owner {
        self.invite.last().change.owner
    }
    pub fn scope(&self) -> Hash {
        self.invite.last().change.room
    }
    pub fn id(&self) -> Hash {
        self.invite.id()
    }
    pub fn validate(&self, key: &Key) -> Result<()> {
        self.invite.verify(key)?;
        match self.slot {
            Some(id) => ensure!(self.invite.chain.iter().any(|e| e.id() == id)),
            None => ensure!(self.invite.last().change.migration),
        }
        Ok(())
    }
}
pub struct Request {
    pub password: Zeroizing<String>,
    pub transfer: Option<Owner>,
    pub expected: Hash,
}
pub struct Info {
    pub owner: Option<Owner>,
    pub expected: Hash,
    pub log: Vec<(u64, Owner, u64, Hash)>,
}
pub fn info(code: &str) -> Option<Info> {
    let t = parse_ticket(code).ok()?;
    if !matches!(
        t.1,
        Route::Dht | Route::Live | Route::Protected(_) | Route::Managed(_)
    ) {
        return None;
    }
    let mut info = Info {
        owner: None,
        expected: archive::scope(&t),
        log: vec![],
    };
    if let Some(a) = t.access() {
        info.expected = a.id();
        info.owner = Some(a.invite.last().change.owner);
        for s in &a.invite.chain {
            info.log
                .push((s.change.at, s.change.owner, s.change.count, s.id()));
        }
    }
    Some(info)
}

pub(super) fn create(password: &str, live: bool) -> Result<Ticket> {
    let signer = identity::profile_key()?;
    issue(None, &signer, live, password, None, &[], &[])
}
fn issue(
    old: Option<&Ticket>,
    signer: &hybrid::Signer,
    live: bool,
    password: &str,
    transfer: Option<Owner>,
    ids: &[Hash],
    heads: &[Hash],
) -> Result<Ticket> {
    let author = Owner::signer(signer);
    let managed = old.and_then(Ticket::access);
    if let Some(t) = old {
        ensure!(t.direct() && t.listing().is_none() && t.live_only() == live);
    }
    let mut chain = managed.map(|a| a.invite.chain.clone()).unwrap_or_default();
    ensure!(chain.len() < MAX_CHAIN, "Dosažen limit 128 změn přístupu.");
    if let Some(last) = chain.last() {
        ensure!(
            last.change.owner == author,
            "Změnu může podepsat jen vlastník."
        );
    } else {
        ensure!(transfer.is_none(), "Nejdřív potvrď vlastníka místnosti.");
    }
    let Ticket(key, Route::Protected(envelope)) = password::wrap(password, live, true)? else {
        unreachable!()
    };
    let binding = commitment(&key);
    let change = Change {
        room: match old {
            Some(t) => archive::scope(t),
            None => origin(author, binding, live)?,
        },
        migration: chain.first().map_or(old.is_some(), |s| s.change.migration),
        live,
        number: chain.len() as u64 + 1,
        previous: chain.last().map_or(ZERO, Seal::id),
        signer: author,
        owner: transfer.unwrap_or(author),
        key: binding,
        envelope: digest(&postcard::to_allocvec(&envelope)?),
        count: ids.len() as u64,
        root: digest(ids.as_flattened()),
        heads: digest(heads.as_flattened()),
        at: archive::now(),
    };
    let signature = signer.sign(&change.bytes()?)?;
    let seal = Seal { change, signature };
    seal.check(chain.last())?;
    chain.push(seal);
    let invite = Invitation { envelope, chain };
    let slot = if old.is_none() {
        Some(invite.id())
    } else {
        managed.and_then(|a| a.slot)
    };
    Ok(Ticket(
        key,
        Route::Managed(Box::new(Access { invite, slot })),
    ))
}

use ring::aead;
const CHAIN_DOMAIN: &[u8] = b"BitWave/epoch-invitation/1\0";
#[derive(Serialize, Deserialize)]
struct Packet {
    envelope: Envelope,
    migration: Option<Hash>,
    nonce: [u8; 12],
    sealed: Vec<u8>,
}
impl Packet {
    fn aad(&self) -> Result<Vec<u8>> {
        Ok(postcard::to_allocvec(&(
            CHAIN_DOMAIN,
            &self.envelope,
            self.migration,
        ))?)
    }
    fn cipher(key: &Key) -> Result<aead::LessSafeKey> {
        let subkey = Zeroizing::new(continuity::tag(key, CHAIN_DOMAIN));
        Ok(aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_256_GCM, &*subkey)
                .map_err(|_| anyhow::anyhow!("Chyba klíče pro pozvánku."))?,
        ))
    }
}
impl Invitation {
    fn migrated_by(&self) -> Option<Hash> {
        self.chain
            .first()
            .and_then(|s| s.change.migration.then_some(s.change.signer.fp))
    }
    pub fn packet(&self, key: &Key) -> Result<Vec<u8>> {
        let mut p = Packet {
            envelope: self.envelope.clone(),
            migration: self.migrated_by(),
            nonce: rand::random(),
            sealed: postcard::to_allocvec(&self.chain)?,
        };
        Packet::cipher(key)?
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(p.nonce),
                aead::Aad::from(p.aad()?),
                &mut p.sealed,
            )
            .map_err(|_| anyhow::anyhow!("Nelze ochránit údaje místnosti."))?;
        Ok(postcard::to_allocvec(&p)?)
    }
}
fn read(code: &str) -> Result<(Packet, Vec<u8>, usize)> {
    ensure!(code.len() <= MAX_CODE);
    let raw = B64.decode(
        code.trim()
            .strip_prefix(PREFIX)
            .context("Chybí pozvánka bw2-.")?,
    )?;
    let (p, tail) = postcard::take_from_bytes::<Packet>(&raw)?;
    ensure!(tail.len() <= 256);
    let start = raw.len() - tail.len();
    ensure!(postcard::to_allocvec(&p)? == raw[..start]);
    Ok((p, raw, start))
}
// Decode the whole packet for form feedback without deriving keys or
// authenticating it. Unlock still validates the credentials and chain.
pub(super) fn invitation_mode(code: &str) -> Option<bool> {
    let (packet, _, _) = read(code).ok()?;
    (packet.sealed.len() >= 16).then_some(packet.envelope.live_only)
}
pub(super) fn preview(code: &str) -> Option<Envelope> {
    let s = code.trim().strip_prefix(PREFIX)?;
    if s.len() > MAX_CODE {
        return None;
    }
    let bytes = B64.decode(s.get(..92)?).ok()?;
    postcard::from_bytes(&bytes).ok()
}
pub fn migration(code: &str) -> Option<Hash> {
    let s = code.trim().strip_prefix(PREFIX)?;
    let bytes = B64.decode(s.get(..136)?).ok()?;
    postcard::take_from_bytes::<(Envelope, Option<Hash>)>(&bytes)
        .ok()?
        .0
        .1
}
pub(super) fn unlock(code: &str, options: RoomOptions) -> Result<(Ticket, volunteer::Catalog)> {
    let (mut p, raw, start) = read(code).context("Neplatná pozvánka bw2-.")?;
    let saved = match &options {
        RoomOptions::Remembered(local) => Some(parse_ticket(local)?),
        _ => None,
    };
    let key = if let Some(t) = &saved {
        ensure!(
            t.access().is_some() && t.envelope() == Some(&p.envelope),
            STALE
        );
        t.0
    } else if let RoomOptions::Password { password, .. } = options {
        p.envelope.decrypt(&password, true)?
    } else {
        bail!("K pozvánce je potřeba heslo.")
    };
    let decrypted = Packet::cipher(&key)?
        .open_in_place(
            aead::Nonce::assume_unique_for_key(p.nonce),
            aead::Aad::from(p.aad()?),
            &mut p.sealed,
        )
        .map_err(|_| anyhow::anyhow!("Poškozené údaje pozvánky."))?;
    let (chain, tail) = postcard::take_from_bytes::<Vec<Seal>>(decrypted)?;
    let invite = Invitation {
        envelope: p.envelope,
        chain,
    };
    ensure!(tail.is_empty() && invite.migrated_by() == p.migration);
    invite.verify(&key)?;
    let ticket = if let Some(t) = saved {
        ensure!(t.access().is_some_and(|a| a.id() == invite.id()), STALE);
        t
    } else {
        let slot = Some(invite.id());
        Ticket(key, Route::Managed(Box::new(Access { invite, slot })))
    };
    let hints = bootstrap::hints(&ticket, &raw, &raw[start..])?;
    Ok((ticket, hints))
}

// The high water mark survives forgetting an archive. Only the issuer stores
// a pending credential, atomically with the new floor, until rooms.dpapi commits.
#[derive(Serialize, Deserialize)]
struct Floor {
    number: u64,
    id: Hash,
    pending: Option<(nearby::Tag, String)>,
}
static LOCK: Mutex<()> = Mutex::new(());
fn path(room: Hash) -> Result<PathBuf> {
    Ok(identity::location()?
        .with_file_name("epochs")
        .join(format!("{}.dpapi", B64.encode(room))))
}
fn load(file: &Path) -> Result<Option<Floor>> {
    if !file.try_exists()? {
        return Ok(None);
    }
    ensure!(file.metadata()?.len() < 2_000_000);
    let bytes = Zeroizing::new(history::protect(&std::fs::read(file)?, false)?);
    let (floor, rest) = postcard::take_from_bytes(&bytes)?;
    ensure!(rest.is_empty());
    Ok(Some(floor))
}
fn save(file: &Path, floor: &Floor) -> Result<()> {
    std::fs::create_dir_all(file.parent().context("Chybí složka přístupu.")?)?;
    let plain = Zeroizing::new(postcard::to_allocvec(floor)?);
    durable::atomic(file, &history::protect(&plain, true)?)
}
fn compare(floor: &Floor, t: &Ticket) -> Result<()> {
    let a = t.access().context(STALE)?;
    ensure!(
        floor.number > 0 && floor.number <= a.invite.chain.len() as u64,
        STALE
    );
    ensure!(
        a.invite.chain[floor.number as usize - 1].id() == floor.id,
        FORK
    );
    Ok(())
}
fn advance(file: &Path, t: &Ticket, pending: Option<(nearby::Tag, String)>) -> Result<()> {
    let Some(a) = t.access() else { bail!(STALE) };
    if let Some(f) = load(file)? {
        compare(&f, t)?;
        if f.number == a.invite.chain.len() as u64 && pending.is_none() {
            return Ok(());
        }
        ensure!(
            f.pending.is_none(),
            "Dokonči předchozí změnu přístupu restartem aplikace."
        );
    }
    save(
        file,
        &Floor {
            number: a.invite.last().change.number,
            id: a.id(),
            pending,
        },
    )
}
pub(super) fn check(t: &Ticket) -> Result<()> {
    if cfg!(test) || !t.direct() || t.listing().is_some() {
        return Ok(());
    }
    if let Some(f) = load(&path(archive::scope(t))?)? {
        compare(&f, t)?;
    }
    Ok(())
}
pub fn expired(code: &str) -> bool {
    parse_ticket(code).is_ok_and(|t| check(&t).is_err())
}

// A returning participant can reuse the same local archive only when its
// authenticated event set exactly matches the owner's frozen checkpoint.
// A divergent (e.g. offline) branch stays in a separate read-only slot.
pub(super) fn resume(t: &mut Ticket) -> Result<()> {
    if cfg!(test) {
        return Ok(());
    }
    let Some(a) = t.access() else { return Ok(()) };
    let c = &a.invite.last().change;
    if c.number == 1 && !c.migration {
        return Ok(());
    }
    let mut h = history::History::load();
    ensure!(h.error.is_none(), "Nejdřív oprav seznam místností.");
    let tag = nearby::tag(t);
    if let Some(e) = h.entries.iter().find(|e| e.tag() == Some(tag)) {
        let prior = parse_ticket(&e.code)?;
        ensure!(prior.access().is_some_and(|p| p.id() == a.id()), FORK);
        *t = prior;
        return Ok(());
    }
    for e in &h.entries {
        let prior = parse_ticket(&e.code)?;
        if archive::scope(&prior) != c.room {
            continue;
        }
        if let Some(prev) = prior.access() {
            if !a.invite.chain.iter().any(|s| s.id() == prev.id()) {
                continue;
            }
        } else if !c.migration
            || !prior.direct()
            || prior.listing().is_some()
            || c.live != prior.live_only()
        {
            continue;
        }
        if !archive::matches_snapshot(&prior, c.count, c.root, c.heads)? {
            continue;
        }
        let old = nearby::tag(&prior);
        let file = path(c.room)?;
        let _guard = LOCK.lock().map_err(|_| anyhow::anyhow!(STALE))?;
        check(t)?;
        let Route::Managed(ref mut access) = t.1 else {
            unreachable!()
        };
        access.slot = prior.access().and_then(|p| p.slot);
        advance(&file, t, Some((old, t.code()?)))?;
        finish(&file, &mut h, t)?;
        return Ok(());
    }
    Ok(())
}
pub(super) fn admit(t: &Ticket, remember: bool) -> Result<()> {
    if cfg!(test) {
        return Ok(());
    }
    let _guard = LOCK.lock().map_err(|_| anyhow::anyhow!(STALE))?;
    check(t)?;
    if let Some(a) = t.access() {
        let file = path(a.scope())?;
        if remember || file.try_exists()? {
            advance(&file, t, None)?;
        }
    }
    Ok(())
}
fn finish(file: &Path, h: &mut history::History, t: &Ticket) -> Result<()> {
    let Some(mut f) = load(file)? else {
        return Ok(());
    };
    let Some((old, code)) = f.pending.take() else {
        return Ok(());
    };
    let new = parse_ticket(&code)?;
    compare(&f, &new)?;
    ensure!(
        archive::scope(&new) == archive::scope(t) && new.access().is_some_and(|a| a.id() == f.id)
    );
    if !h.entries.iter().any(|e| e.code == code) {
        let mut entries = h.entries.clone();
        let entry = entries
            .iter_mut()
            .find(|e| e.tag() == Some(old))
            .context("Chybí původní uložená místnost.")?;
        entry.code = code;
        h.reads.transition(old, nearby::tag(&new))?;
        h.replace(entries)?;
    }
    save(file, &f)
}
pub(super) fn recover(h: &mut history::History) -> Result<()> {
    if cfg!(test) {
        return Ok(());
    }
    let _guard = LOCK.lock().map_err(|_| anyhow::anyhow!(STALE))?;
    for entry in h.entries.clone() {
        let t = parse_ticket(&entry.code)?;
        if t.direct() && t.listing().is_none() {
            finish(&path(archive::scope(&t))?, h, &t)?;
        }
    }
    Ok(())
}

pub(super) fn retire(t: &Ticket, seal: &Seal) -> Result<bool> {
    let Some(old) = t.access() else {
        return Ok(false);
    };
    if seal.check(Some(old.invite.last())).is_err() {
        return Ok(false);
    }
    // Ignore unauthenticated messages, but after a valid owner signature
    // even a full disk must stop this session from sending to the old mesh.
    if !cfg!(test) {
        let _guard = LOCK.lock().map_err(|_| anyhow::anyhow!(STALE))?;
        let file = path(old.scope())?;
        check(t)?;
        ensure!(!load(&file)?.is_some_and(|f| f.pending.is_some()));
        save(
            &file,
            &Floor {
                number: seal.change.number,
                id: seal.id(),
                pending: None,
            },
        )?;
    }
    Ok(true)
}

pub(super) fn rotate(
    old: &Ticket,
    archive: &mut archive::Archive,
    request: Request,
) -> Result<(Ticket, Seal)> {
    check(old)?;
    ensure!(
        archive.scope == archive::scope(old)
            && request.expected == old.access().map_or(archive.scope, Access::id),
        STALE
    );
    if !cfg!(test) {
        let saved = history::History::load();
        ensure!(
            saved.error.is_none()
                && saved
                    .entries
                    .iter()
                    .any(|e| e.tag() == Some(nearby::tag(old))),
            "Původní přístup není uložen. Zkontroluj seznam místností."
        );
        let file = path(archive.scope)?;
        let dir = file.parent().context("Chybí složka správy přístupu.")?;
        std::fs::create_dir_all(dir)?;
        durable::require(dir, durable::MARGIN + 20 * durable::MIB)?;
    }
    let (signer, ids, heads) = archive.rotation_snapshot()?;
    let next = issue(
        Some(old),
        &signer,
        old.live_only(),
        &request.password,
        request.transfer,
        &ids,
        &heads,
    )?;
    let access = next.access().unwrap();
    let seal = access.invite.last().clone();
    if !cfg!(test) {
        let _guard = LOCK.lock().map_err(|_| anyhow::anyhow!(STALE))?;
        let file = path(archive.scope)?;
        check(old)?;
        custom::rotate(old, &next, &signer)?;
        advance(&file, &next, Some((nearby::tag(old), next.code()?)))?;
    }
    Ok((next, seal))
}

// The owner signs one commitment to the sorted set of all frozen node IDs.
// A replica missing that index requests it once, over the authenticated
// control stream. Individual historical bodies still use normal lazy paging.
#[derive(Clone)]
pub(super) struct Fence {
    pub id: Hash,
    count: usize,
    root: Hash,
    ids: Arc<OnceLock<Vec<Hash>>>,
}
impl Fence {
    pub fn from_ticket(t: &Ticket) -> Option<Self> {
        let a = t.access()?;
        let c = &a.invite.last().change;
        let f = Self {
            id: a.id(),
            count: c.count as usize,
            root: c.root,
            ids: Default::default(),
        };
        if c.count == 0 {
            let _ = f.ids.set(vec![]);
        }
        Some(f)
    }
    fn install(&self, ids: Vec<Hash>) -> Result<()> {
        ensure!(
            ids.len() == self.count
                && ids.windows(2).all(|p| p[0] < p[1])
                && digest(ids.as_flattened()) == self.root,
            "Nesouhlasí kontrolní bod historie."
        );
        let _ = self.ids.set(ids);
        Ok(())
    }
    pub fn restore(&self, ids: Vec<Hash>) -> Result<()> {
        ensure!(ids.len() <= self.count, "Neslučitelná větev historie.");
        if ids.len() == self.count {
            self.install(ids)?;
        }
        Ok(())
    }
    pub fn allows(&self, epoch: Option<Hash>, id: Hash) -> bool {
        epoch == Some(self.id)
            || self
                .ids
                .get()
                .is_some_and(|ids| ids.binary_search(&id).is_ok())
    }
    pub fn complete(&self, graph: &archive::dag::Graph) -> bool {
        self.ids
            .get()
            .is_some_and(|ids| ids.iter().all(|id| graph.known(id)))
    }
    pub async fn exchange(
        &self,
        tx: &mut content::Ordered,
        writer: &mut SendStream,
        rx: &mut content::Ordered,
        reader: &mut RecvStream,
    ) -> Result<()> {
        let local = self.ids.get();
        tx.write(writer, vec![local.is_some() as u8], 1).await?;
        let remote = rx.read(reader, 1).await?;
        match (local, remote.as_slice()) {
            (Some(_), [1]) => {}
            (Some(ids), [0]) => {
                for page in ids.chunks(1024) {
                    tx.write(writer, page.as_flattened().to_vec(), 32768)
                        .await?;
                }
            }
            (None, [1]) => {
                let mut ids = Vec::new();
                while ids.len() < self.count {
                    let n = (self.count - ids.len()).min(1024);
                    let packet = rx.read(reader, n * 32).await?;
                    ensure!(packet.len() == n * 32);
                    ids.extend_from_slice(packet.as_chunks::<32>().0);
                }
                self.install(ids)?;
            }
            _ => bail!("Chybí úplný kontrolní bod historie."),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use archive::{Archive, Origin};
    const PASS: &str = "První zkušební heslo 54";
    const NEW: &str = "Odlišné nové heslo 54";
    fn opt(p: &str) -> RoomOptions {
        RoomOptions::Password {
            capacity: Default::default(),
            password: Zeroizing::new(p.into()),
            live_only: false,
        }
    }
    fn request(t: &Ticket) -> Request {
        Request {
            password: Zeroizing::new(NEW.into()),
            transfer: None,
            expected: info(&t.code().unwrap()).unwrap().expected,
        }
    }
    fn branch(t: &Ticket, signer: &hybrid::Signer, p: &str) -> Result<Ticket> {
        issue(Some(t), signer, t.live_only(), p, None, &[], &[])
    }
    #[test]
    fn epoch_chain_owner_transfer_equivocation_and_rollback() -> Result<()> {
        let owner = hybrid::Signer::fresh();
        let other = hybrid::Signer::fresh();
        let one = issue(None, &owner, true, PASS, None, &[], &[])?;
        assert!(branch(&one, &other, NEW).is_err());
        let next = issue(
            Some(&one),
            &owner,
            true,
            NEW,
            Some(Owner::signer(&other)),
            &[],
            &[],
        )?;
        assert!(branch(&next, &owner, NEW).is_err());
        let last = branch(&next, &other, NEW)?;
        let fork = branch(&one, &owner, NEW)?;
        let code = next.share()?;
        assert_eq!(super::super::invitation_mode(&code), Some(true));
        assert!(preview(&code[..96]).is_some());
        assert_eq!(super::super::invitation_mode(&code[..96]), None);
        let (packet, mut raw, _) = read(&code)?;
        assert!(
            !raw.windows(32)
                .any(|s| s == owner.public().as_bytes() || s == owner.fingerprint())
        );
        assert!(packet.envelope.decrypt(NEW, false).is_err());
        let index = raw.len() - 1;
        raw[index] ^= 1;
        assert!(unlock(&format!("{PREFIX}{}", B64.encode(raw)), opt(NEW)).is_err());
        assert!(live_only(&code));
        assert!(unlock(&code, opt(PASS)).is_err());
        assert!(unlock(&code, RoomOptions::Remembered(one.code()?)).is_err());
        assert!(password::unlock(&one.share()?, RoomOptions::Remembered(next.code()?)).is_err());
        let (guest, _) = unlock(&code, opt(NEW))?;
        assert_eq!(guest.0, next.0);
        assert_ne!(guest.0, one.0);
        assert_ne!(guest.0, last.0);
        assert_ne!(nearby::tag(&one), nearby::tag(&guest));
        assert_eq!(archive::scope(&one), archive::scope(&last));
        assert_eq!(unlock(&guest.share()?, opt(NEW))?.0.0, guest.0);
        assert_eq!(info(&last.code()?).unwrap().log.len(), 3);
        let temp = tempfile::tempdir()?;
        let pin = temp.path().join("pin");
        advance(&pin, &one, None)?;
        advance(&pin, &next, None)?;
        assert!(advance(&pin, &fork, None).is_err());
        assert!(advance(&pin, &one, None).is_err());
        advance(&pin, &last, None)?;
        assert!(advance(&pin, &next, None).is_err());
        let mut bad = next.access().unwrap().invite.clone();
        bad.chain[0].change.owner = Owner::signer(&other);
        assert!(bad.verify(&next.0).is_err());
        let mut seal = next.access().unwrap().invite.last().clone();
        assert!(retire(&one, &seal)?);
        assert!(!retire(&next, &seal)?);
        seal.change.root[0] ^= 1;
        assert!(!retire(&one, &seal)?);
        Ok(())
    }
    #[test]
    fn epoch_pending_recovers_before_and_after_index_commit() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let pin = temp.path().join("pin");
        let index = temp.path().join("rooms.dpapi");
        let t = password::create(PASS, false)?;
        let mut h = history::History::open(index.clone());
        h.remember(t.code()?, Some("Přátelé".into()), Some("Eva"));
        let ambient = history::ambience::Choice {
            mode: history::ambience::Mode::Custom,
            track: crate::audio::Soundscape::Grove,
            volume: 17,
        };
        h.ambiences.change(archive::scope(&t), ambient);
        h.ambiences.flush();
        let mut a = Archive::new(&t);
        let (new, _) = rotate(&t, &mut a, request(&t))?;
        let code = new.code()?;
        let pending = Some((nearby::tag(&t), code.clone()));
        advance(&pin, &new, pending)?;
        let saved = std::fs::read(&pin)?;
        durable::FAIL_RENAME.set(Some("dpapi"));
        assert!(finish(&pin, &mut h, &t).is_err());
        assert_eq!(h.entries[0].code, t.code()?);
        assert!(load(&pin)?.unwrap().pending.is_some());
        assert!(!saved.windows(code.len()).any(|x| x == code.as_bytes()));
        assert!(compare(&load(&pin)?.unwrap(), &t).is_err());
        drop(h);
        let mut h = history::History::open(index.clone());
        finish(&pin, &mut h, &t)?;
        assert_eq!(h.entries[0].code, code);
        assert_eq!(h.entries[0].nickname.as_deref(), Some("Eva"));
        durable::atomic(&pin, &saved)?;
        let mut h = history::History::open(index);
        finish(&pin, &mut h, &new)?;
        assert_eq!(h.ambiences.get(archive::scope(&new)), Some(ambient));
        assert!(load(&pin)?.unwrap().pending.is_none());
        assert_eq!(h.entries.len(), 1);
        assert!(migration(&new.share()?).is_some());
        Ok(())
    }
    #[test]
    fn epoch_freeze_preserves_history_and_rejects_late_offline_branch() -> Result<()> {
        let t = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&t);
        let raw = a.create("Eva", "Před změnou", &[], None)?;
        let id = a.insert(raw.clone(), Origin::Local)?.unwrap().details.id;
        let old_nodes = a.graph.snapshot();
        let vote = a.toggle(id, "👍")?;
        a.react(&vote, a.public())?;
        let (next, _) = rotate(&t, &mut a, request(&t))?;
        let frozen = a.graph.snapshot();
        let ids = a.rotation_snapshot()?.1;
        let (guest, _) = unlock(&next.share()?, opt(NEW))?;
        let mut b = Archive::new(&guest);
        let fence = b.graph.fence.as_ref().unwrap();
        let mut corrupted = ids.clone();
        corrupted[0][0] ^= 1;
        assert!(fence.install(corrupted).is_err());
        fence.install(ids)?;
        for node in frozen {
            b.graph.receive(&b.scope, (*node).clone())?;
        }
        b.insert(raw, Origin::History)?;
        b.apply_reaction(&vote, a.public(), false)?;
        assert_eq!(a.graph.heads(), b.graph.heads());
        assert!(old_nodes.iter().all(|n| b.graph.known(&n.id())));
        let offline = a.revise(id, Some("po uzavření"))?;
        a.insert(offline.clone(), Origin::Local)?;
        assert!(
            b.graph
                .receive(
                    &b.scope,
                    (*a.graph.snapshot().last().unwrap().as_ref()).clone()
                )
                .is_err()
        );
        assert!(b.insert(offline, Origin::History).is_err());
        let fresh = b.create("Jan", "Nová epocha", &[], Some(id))?;
        b.insert(fresh, Origin::Local)?;
        let mut c = Archive::new(&guest);
        c.graph.fence = b.graph.fence.clone();
        for n in b.graph.snapshot() {
            c.graph.receive(&c.scope, (*n).clone())?;
        }
        assert_eq!(c.graph.heads(), b.graph.heads());
        assert!(rotate(&guest, &mut b, request(&guest)).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn epoch_checkpoint_pages_over_encrypted_quic() -> Result<()> {
        let bind = || {
            security::endpoint(presets::Minimal)
                .relay_mode(iroh::RelayMode::Disabled)
                .bind_addr("127.0.0.1:0")
        };
        let listener = bind()?.alpns(vec![ALPN.to_vec()]).bind().await?;
        let dialer = bind()?.bind().await?;
        let addr = EndpointAddr::new(listener.id()).with_ip_addr(
            listener
                .bound_sockets()
                .into_iter()
                .find(|s| s.is_ipv4())
                .unwrap(),
        );
        let (a, b) = tokio::join!(dialer.connect(addr, ALPN), async {
            listener.accept().await.unwrap().await
        });
        let (a, b) = (a?, b?);
        let ids: Vec<Hash> = (0..2050u64)
            .map(|i| {
                let mut h = [0; 32];
                h[24..].copy_from_slice(&i.to_be_bytes());
                h
            })
            .collect();
        let signer = hybrid::Signer::fresh();
        let old = Ticket(rand::random(), Route::Dht);
        let t = issue(Some(&old), &signer, false, NEW, None, &ids, &[])?;
        let host = Fence::from_ticket(&t).unwrap();
        let guest = Fence::from_ticket(&t).unwrap();
        host.install(ids.clone())?;
        let (source, dest) = timeout(Duration::from_secs(8), async {
            tokio::join!(
                async {
                    let (mut w, mut r) = a.open_bi().await?;
                    let (mut tx, mut rx) = content::session(&a, &t, true)?;
                    host.exchange(&mut tx.control, &mut w, &mut rx.control, &mut r)
                        .await?;
                    tx.control.write(&mut w, vec![42], 1).await?;
                    ensure!(rx.control.read(&mut r, 1).await? == [24]);
                    Ok::<_, anyhow::Error>(())
                },
                async {
                    let (mut w, mut r) = b.accept_bi().await?;
                    let (mut tx, mut rx) = content::session(&b, &t, false)?;
                    guest
                        .exchange(&mut tx.control, &mut w, &mut rx.control, &mut r)
                        .await?;
                    ensure!(rx.control.read(&mut r, 1).await? == [42]);
                    tx.control.write(&mut w, vec![24], 1).await?;
                    Ok::<_, anyhow::Error>(())
                }
            )
        })
        .await?;
        source?;
        dest?;
        assert_eq!(guest.ids.get(), Some(&ids));
        dialer.close().await;
        listener.close().await;
        Ok(())
    }
}
