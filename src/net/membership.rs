//! A request ticket is public. It pins the issuer but contains no member
//! credentials. A single owner device signs successive membership snapshots.
use super::*;
#[cfg(test)]
mod tests;
use archive::{Hash, digest};
use std::collections::BTreeSet;
use std::path::PathBuf;
use zeroize::Zeroizing;
const DOMAIN: &[u8] = b"BitWave/membership/1";
const MAX_DEVICES: usize = 256;
pub(super) const MAX_PROFILES: usize = 256;
#[derive(Serialize, Deserialize)]
pub(super) struct Anchor {
    pub owner: Hash,
    pub fp: Hash,
    pub live: bool,
    pub maximum: bool,
    pub issuer: Hash,
    #[serde(skip)]
    seed: Option<Zeroizing<Hash>>,
}
impl Anchor {
    pub(super) fn key(&self) -> Result<Key> {
        Ok(digest(&postcard::to_allocvec(&(DOMAIN, self))?)[..24].try_into()?)
    }
}
impl Ticket {
    pub(super) fn anchor(&self) -> Option<&Anchor> {
        match &self.1 {
            Route::Members(a) => Some(a),
            Route::Certified(c) => Some(&c.origin),
            _ => None,
        }
    }
}
pub fn required(code: &str) -> bool {
    parse_ticket(code).is_ok_and(|t| t.anchor().is_some())
}
pub(super) fn create(live: bool, maximum: bool) -> Result<Ticket> {
    let s = identity::profile_key()?;
    let seed = Zeroizing::new(rand::random());
    let a = Anchor {
        owner: *s.public().as_bytes(),
        fp: s.fingerprint(),
        live,
        maximum,
        issuer: *iroh::SecretKey::from_bytes(&seed).public().as_bytes(),
        seed: Some(seed),
    };
    Ok(Ticket(a.key()?, Route::Members(Box::new(a))))
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Member {
    pub id: Hash,
    pub devices: BTreeSet<Hash>,
    pub revoked: bool,
    pub since: u64,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Register {
    pub scope: Hash,
    pub writer: Hash,
    pub revision: u64,
    pub previous: Hash,
    pub generation: u64,
    pub(super) key_hash: Hash,
    pub entries: BTreeMap<Hash, Member>,
}
impl Register {
    pub fn allows(&self, profile: Hash, device: Hash) -> bool {
        self.entries
            .get(&profile)
            .is_some_and(|m| !m.revoked && m.devices.contains(&device))
    }
    pub fn revoked(&self, key: Hash) -> bool {
        self.entries.get(&key).is_some_and(|m| m.revoked)
    }
    fn bytes(&self) -> Result<Vec<u8>> {
        Ok(postcard::to_allocvec(&(DOMAIN, self))?)
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Grant {
    pub state: Register,
    pub key: Key,
    signature: Vec<u8>,
    endorsement: Vec<u8>,
}
impl Drop for Grant {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.key.zeroize();
    }
}
impl Grant {
    pub fn id(&self) -> Hash {
        digest(&self.signature)
    }
    pub(super) fn verify(&self, t: &Ticket) -> Result<()> {
        ensure!(self.key != t.0 && self.state.key_hash == digest(&self.key));
        self.verify_register(t)
    }
    pub(super) fn verify_register(&self, t: &Ticket) -> Result<()> {
        let (owner, fp, issuer_key) = t.ruler().context("Chybí zakladatel.")?;
        let r = &self.state;
        ensure!(
            r.scope == t.control_scope()
                && r.revision > 0
                && r.generation > 0
                && r.generation <= r.revision
                && (r.revision == 1) == (r.previous == [0; 32])
        );
        ensure!(r.allows(owner, r.writer) && r.entries[&owner].devices.len() == 1);
        ensure!(
            r.entries.len() <= MAX_PROFILES
                && r.entries.values().map(|m| m.devices.len()).sum::<usize>() <= MAX_DEVICES
                && r.entries
                    .values()
                    .all(|m| !m.revoked || m.devices.is_empty())
        );
        let bytes = r.bytes()?;
        let id = iroh::EndpointId::from_bytes(&owner)?;
        iroh::EndpointId::from_bytes(&issuer_key)?.verify(
            &bytes,
            &iroh::Signature::from_bytes(self.endorsement.as_slice().try_into()?),
        )?;
        hybrid::verify_binding(id, &bytes, &self.signature, fp)?;
        hybrid::verify(id, &bytes, &self.signature)?;
        ensure!(
            postcard::to_allocvec(self)?.len() < CONTROL_MAX - 8192,
            "Registr členství je plný."
        );
        Ok(())
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Approve { request: Hash, device: Hash },
    Deny(Hash),
    Recommend(Hash),
    RemoveDevice(Hash),
    Revoke,
    Reopen,
}
pub struct Command {
    pub scope: Hash,
    pub base: Hash,
    pub profile: Hash,
    pub action: Action,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Request {
    pub id: Hash,
    pub profile: Hash,
    pub device: Hash,
    pub name: String,
    pub recommendation: Option<Hash>,
}
#[derive(Clone)]
pub struct View {
    pub council: Option<(usize, u64, u64)>,
    pub decisions: Vec<String>,
    pub scope: Hash,
    pub base: Hash,
    pub owner: Hash,
    pub revision: u64,
    pub generation: u64,
    pub maximum: bool,
    pub members: BTreeMap<Hash, Member>,
    pub requests: Vec<Request>,
}

pub(super) fn take_seed(t: &mut Ticket) -> Option<Zeroizing<Hash>> {
    if let Route::Members(a) = &mut t.1 {
        a.seed.take()
    } else {
        None
    }
}
pub(super) fn location(t: &Ticket) -> Result<PathBuf> {
    Ok(succession::root()?
        .join("membership")
        .join(format!("{}.members", B64.encode(t.control_scope()))))
}
pub(super) fn forget(t: &Ticket) -> std::io::Result<()> {
    if t.anchor().is_some() {
        let p = location(t).map_err(std::io::Error::other)?;
        for path in [p.with_extension("register-pending"), p] {
            if path.try_exists()? {
                std::fs::remove_file(path)?;
            }
        }
    }
    Ok(())
}
#[derive(Debug)]
pub(super) struct StopAccess;
impl std::error::Error for StopAccess {}
impl std::fmt::Display for StopAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Členství nelze bezpečně obnovit. Přenosy byly ukončeny.")
    }
}
pub(super) struct Book {
    issuer: Option<Zeroizing<Hash>>,
    pub grant: Option<Grant>,
    pub owner: Hash,
    pub maximum: bool,
    path: Option<PathBuf>,
}
impl Book {
    pub fn open(
        t: &Ticket,
        archive: &archive::Archive,
        seed: Option<Zeroizing<Hash>>,
        remember: bool,
    ) -> Result<Option<Self>> {
        let Some(a) = t.anchor() else { return Ok(None) };
        let (owner, _, issuer_key) = t.ruler().unwrap();
        let me = archive.public();
        let writer = archive.device();
        let scope = t.control_scope();
        ensure!(a.key()? == t.0);
        let creating = seed.is_some();
        ensure!(
            remember || me != owner || cfg!(test),
            "Vlastník nemůže spravovat členství při dočasné návštěvě. Zapni „Zapamatovat místnost na tomto zařízení“ a otevři uloženou místnost znovu."
        );
        let path = if remember && succession::storage() {
            Some(location(t)?)
        } else {
            None
        };
        let mut book = Self {
            issuer: seed,
            grant: None,
            owner,
            maximum: a.maximum || t.witnesses().is_some(),
            path,
        };
        if let Some(path) = &book.path
            && path.try_exists()?
        {
            ensure!(!creating && path.metadata()?.len() < CONTROL_MAX as u64 + 8192);
            let bytes = Zeroizing::new(history::protect(&std::fs::read(path)?, false)?);
            let (grant, seed): (Grant, Option<Hash>) = postcard::from_bytes(&bytes)?;
            book.issuer = seed.map(Zeroizing::new);
            grant.verify(t)?;
            book.grant = Some(grant);
        }
        if creating {
            ensure!(
                owner == me && (remember || cfg!(test)),
                "Místnost se schvalováním musí vlastník uložit."
            );
            let state = Register {
                scope,
                writer,
                revision: 1,
                previous: [0; 32],
                generation: 1,
                key_hash: [0; 32],
                entries: BTreeMap::from([(
                    me,
                    Member {
                        id: rand::random(),
                        devices: BTreeSet::from([writer]),
                        revoked: false,
                        since: archive::now(),
                    },
                )]),
            };
            book.sign(t, archive.custom_signer(), state, rand::random())?;
        }
        if owner == me {
            let issuer = book.signing_device().context(
                "Chybí původní zařízení vlastníka. Máš-li obnovovací sadu, otevři Nastavení → Identita → Obnova správy.",
            )?;
            ensure!(
                *issuer.public().as_bytes() == issuer_key,
                "Chybí platný klíč vlastníka."
            );
            if t.witnesses().is_some() {
                book.recover_pending(t)?;
            }
            book.refresh_writer(t, archive)?;
        } else {
            ensure!(book.issuer.is_none());
        }
        Ok(Some(book))
    }
    pub fn signing_device(&self) -> Option<iroh::SecretKey> {
        self.issuer
            .as_ref()
            .map(|seed| iroh::SecretKey::from_bytes(seed))
    }
    // A crash rotates the archive counter key. Only the original local issuer
    // and the owner's profile together can endorse its replacement.
    fn refresh_writer(&mut self, t: &Ticket, a: &archive::Archive) -> Result<()> {
        let g = self.current()?;
        if g.state.writer == a.device() {
            return Ok(());
        }
        let mut state = g.state.clone();
        state.writer = a.device();
        state
            .entries
            .get_mut(&self.owner)
            .context("Chybí vlastník.")?
            .devices = BTreeSet::from([state.writer]);
        state.previous = g.id();
        state.revision = state.revision.checked_add(1).context("Limit revizí")?;
        state.generation = state.generation.checked_add(1).context("Limit generací")?;
        self.sign(t, a.custom_signer(), state, rand::random())
    }
    pub fn current(&self) -> Result<&Grant> {
        self.grant.as_ref().context("Chybí schválené členství.")
    }
    fn recover_pending(&mut self, t: &Ticket) -> Result<()> {
        let path = location(t)?.with_extension("register-pending");
        if !path.try_exists()? {
            return Ok(());
        }
        ensure!(path.metadata()?.len() < CONTROL_MAX as u64 + 8192);
        let data = Zeroizing::new(history::protect(&std::fs::read(&path)?, false)?);
        let (parent, g): (Hash, Grant) = postcard::from_bytes(&data)?;
        g.verify(t)?;
        let current = self.current()?.id();
        if g.id() != current {
            ensure!(
                g.state.previous == current,
                "Nesouhlasí připravený registr."
            );
            if witnesses::client::register(t, &g, self.signing_device().map(|k| (k, parent)))? {
                self.save(g)?;
            }
        }
        std::fs::remove_file(path)?;
        Ok(())
    }
    fn save(&mut self, g: Grant) -> Result<()> {
        if let Some(path) = &self.path {
            std::fs::create_dir_all(path.parent().unwrap())?;
            let bytes = Zeroizing::new(postcard::to_allocvec(&(&g, self.issuer.as_deref()))?);
            durable::atomic(path, &history::protect(&bytes, true)?)?;
        }
        self.grant = Some(g);
        Ok(())
    }
    pub(super) fn local(t: &Ticket) -> Result<(Grant, Option<Zeroizing<Hash>>)> {
        let p = location(t)?;
        ensure!(p.metadata()?.len() < CONTROL_MAX as u64 + 8192);
        let bytes = Zeroizing::new(history::protect(&std::fs::read(p)?, false)?);
        let (g, seed): (Grant, Option<Hash>) = postcard::from_bytes(&bytes)?;
        g.verify(t)?;
        Ok((g, seed.map(Zeroizing::new)))
    }
    pub(super) fn stage(
        t: &Ticket,
        s: &hybrid::Signer,
        seed: Zeroizing<Hash>,
        writer: Hash,
        old: Option<&Grant>,
        retain: bool,
        former: Hash,
        denied: &BTreeSet<Hash>,
        transfer: Option<&witnesses::RestrictionLedger>,
    ) -> Result<Self> {
        let (owner, fp, issuer) = t.ruler().context("Chybí správce.")?;
        ensure!(
            t.era().is_some()
                && owner == *s.public().as_bytes()
                && fp == s.fingerprint()
                && issuer == *iroh::SecretKey::from_bytes(&seed).public().as_bytes()
        );
        let mut entries = old.map(|g| g.state.entries.clone()).unwrap_or_default();
        let id = entries.get(&owner).map_or_else(rand::random, |m| m.id);
        let since = entries.get(&owner).map_or_else(archive::now, |m| m.since);
        if !retain {
            entries.retain(|_, m| m.revoked);
        }
        for &p in denied {
            if p != owner {
                entries.insert(
                    p,
                    Member {
                        id: rand::random(),
                        devices: Default::default(),
                        revoked: true,
                        since: archive::now(),
                    },
                );
            }
        }
        if former != owner {
            entries.insert(
                former,
                Member {
                    id: rand::random(),
                    devices: Default::default(),
                    revoked: true,
                    since: archive::now(),
                },
            );
        }
        if let Some(ledger) = transfer {
            entries = ledger
                .revoked
                .iter()
                .map(|(key, (_, id, since))| {
                    (
                        *key,
                        Member {
                            id: *id,
                            since: *since,
                            revoked: true,
                            devices: Default::default(),
                        },
                    )
                })
                .collect();
        }
        entries.insert(
            owner,
            Member {
                id,
                devices: BTreeSet::from([writer]),
                revoked: false,
                since,
            },
        );
        let mut b = Book {
            issuer: Some(seed),
            owner,
            maximum: t.anchor().unwrap().maximum,
            grant: None,
            path: if !succession::storage() {
                None
            } else {
                Some(location(t)?)
            },
        };
        let reg = Register {
            scope: t.control_scope(),
            writer,
            revision: 1,
            previous: [0; 32],
            generation: 1,
            key_hash: [0; 32],
            entries,
        };
        b.sign(t, s, reg, rand::random())?;
        Ok(b)
    }
    fn sign(
        &mut self,
        t: &Ticket,
        s: &hybrid::Signer,
        mut state: Register,
        key: Key,
    ) -> Result<()> {
        state.key_hash = digest(&key);
        let signature = s.sign(&state.bytes()?)?;
        let endorsement = self
            .signing_device()
            .context("Chybí klíč zařízení vlastníka.")?
            .sign(&state.bytes()?)
            .to_bytes()
            .to_vec();
        let g = Grant {
            state,
            key,
            signature,
            endorsement,
        };
        g.verify(t)?;
        if self.grant.is_some() && t.witnesses().is_some() {
            let path = location(t)?.with_extension("register-pending");
            ensure!(
                !path.try_exists()?,
                "Nejdřív znovu otevři místnost pro dokončení změny členství."
            );
            let parent = witnesses::client::register_parent(t, self.current()?, &g)?;
            let data = Zeroizing::new(postcard::to_allocvec(&(parent, &g))?);
            durable::atomic(&path, &history::protect(&data, true)?)?;
            if !witnesses::client::register(t, &g, self.signing_device().map(|k| (k, parent)))
                .context(StopAccess)?
            {
                std::fs::remove_file(path)?;
                bail!("Stav se změnil. Zkontroluj žádost znovu.")
            }
            self.save(g).context(StopAccess)?;
            // Cleanup can be retried on restart. Never interrupt a committed revocation.
            let _ = std::fs::remove_file(path);
            return Ok(());
        }
        self.save(g)
    }
    pub fn install(&mut self, t: &Ticket, g: Grant, me: Hash, device: Hash) -> Result<bool> {
        if let Some(old) = &self.grant {
            if old.id() == g.id() {
                ensure!(old.state.allows(me, device) && old.key == g.key);
                return Ok(false);
            }
            ensure!(
                me != self.owner
                    && g.state.revision > old.state.revision
                    && (g.state.writer == old.state.writer
                        || g.state.generation > old.state.generation)
                    && g.state.generation >= old.state.generation
                    && (g.state.generation == old.state.generation) == (g.key == old.key)
                    && (g.state.revision != old.state.revision + 1 || g.state.previous == old.id()),
                "Starší či rozporná revize členství."
            );
        }
        g.verify(t)?;
        if t.witnesses().is_some() {
            witnesses::client::register(t, &g, None)?;
        }
        // A verified update is authoritative even when durable storage fails.
        if !g.state.allows(me, device) {
            return Err(anyhow::Error::new(StopAccess));
        }
        self.save(g).context(StopAccess)?;
        Ok(true)
    }
    pub fn edit(&mut self, t: &Ticket, a: &archive::Archive, cmd: &Command) -> Result<()> {
        let old = self.current()?;
        ensure!(
            a.public() == self.owner
                && old.state.writer == a.device()
                && cmd.profile != self.owner
                && cmd.scope == old.state.scope
                && cmd.base == old.id(),
            "Členství nebo oprávnění se změnilo."
        );
        let mut state = old.state.clone();
        let mut key = old.key;
        let target = cmd.profile;
        match cmd.action {
            Action::Approve { device, .. } => {
                let m = state.entries.entry(target).or_insert_with(|| Member {
                    id: rand::random(),
                    devices: Default::default(),
                    revoked: false,
                    since: archive::now(),
                });
                ensure!(
                    !m.revoked && m.devices.insert(device),
                    "Členství je odvoláno nebo zařízení už bylo schváleno."
                );
            }
            Action::Revoke | Action::RemoveDevice(_) => {
                let m = state
                    .entries
                    .get_mut(&target)
                    .context("Neznámé členství.")?;
                ensure!(!m.revoked);
                if let Action::RemoveDevice(d) = cmd.action {
                    ensure!(m.devices.remove(&d));
                } else {
                    m.devices.clear();
                    m.revoked = true;
                }
                state.generation = state.generation.checked_add(1).context("Limit generací")?;
                key = rand::random();
            }
            Action::Reopen => {
                ensure!(state.revoked(target));
                state.entries.remove(&target);
            }
            _ => bail!("Neplatná změna členství."),
        }
        state.revision = state.revision.checked_add(1).context("Limit revizí")?;
        state.previous = old.id();
        self.sign(t, a.custom_signer(), state, key)
    }
}
