//! Opt-in distributed administration. The room remains the unit of trust.
//! No witness ever receives a room content key, profile secret or chat log.
use super::*;
use archive::{Hash, digest};
use iroh::{EndpointId, SecretKey, Signature};
use std::{
    collections::BTreeSet,
    fs,
    net::SocketAddr,
    path::{Path, PathBuf},
    time::Instant,
};
use zeroize::Zeroizing;
pub(crate) mod approval;
pub(super) mod client;
mod consensus;
mod ledger;
mod legacy;
mod receipts;
use approval::Council;
pub(in crate::net) use ledger::RestrictionLedger;
use receipts::{Bundle, Manifest, Package, Trail};
mod service;
mod transport;
pub(super) use client::{Guard, activate, confirm};
pub(crate) use service::command;
#[cfg(test)]
mod tests;
const LEGACY: &[u8] = b"bitwave/room/witness/1";
const PROTOCOL: &[u8] = b"bitwave/room/witness/2";
const QUORUM: usize = 3;
const LIMIT: usize = 6 * 1024 * 1024;
const WAIT: Duration = Duration::from_secs(18);
const LIFE: Duration = Duration::from_secs(15);
const REFRESH: Duration = Duration::from_secs(4);
const UNAVAILABLE: &str = "Distribuovaná ochrana potřebuje tři souhlasící ověřovatele ze čtyř. Zkontroluj síť, generaci a stav obnovy.";
fn bytes<T: Serialize>(v: &T) -> Result<Vec<u8>> {
    Ok(postcard::to_allocvec(v)?)
}
fn decode<T: DeserializeOwned>(v: &[u8]) -> Result<T> {
    let (a, tail) = postcard::take_from_bytes(v)?;
    ensure!(tail.is_empty());
    Ok(a)
}
fn hash<T: Serialize>(v: &T) -> Hash {
    digest(&postcard::to_allocvec(v).expect("serializable protocol value"))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Peer {
    pub(super) key: Hash,
    addr: SocketAddr,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Group(pub [Peer; 4]);
impl Group {
    pub fn parse(lines: &str) -> Result<Self> {
        let mut v = vec![];
        for line in lines.lines().map(str::trim).filter(|s| !s.is_empty()) {
            let (pk, addr) = line
                .split_once('@')
                .context("Vlož čtyři řádky klíč@IP:port.")?;
            v.push(Peer {
                key: B64
                    .decode(pk)?
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("Chybný klíč uzlu."))?,
                addr: addr.parse()?,
            });
        }
        v.sort_by_key(|p| p.key);
        let g = Self(
            v.try_into()
                .map_err(|_| anyhow::anyhow!("Potřebuješ čtyři nezávislé ověřovatele."))?,
        );
        g.check()?;
        Ok(g)
    }
    fn check(&self) -> Result<()> {
        ensure!(
            self.0.windows(2).all(|p| p[0].key < p[1].key),
            "Duplicitní klíč ověřovatele."
        );
        let mut seen = BTreeSet::new();
        for p in &self.0 {
            EndpointId::from_bytes(&p.key)?;
            let ip = p.addr.ip();
            ensure!(
                seen.insert(p.addr)
                    && p.addr.port() != 0
                    && !ip.is_unspecified()
                    && !ip.is_multicast()
                    && (cfg!(test) || !ip.is_loopback()),
                "Neplatná nebo opakovaná adresa ověřovatele."
            );
        }
        Ok(())
    }
    pub fn contains(&self, k: &Hash) -> bool {
        self.0.iter().any(|p| p.key == *k)
    }
    pub fn description(&self) -> String {
        self.0
            .iter()
            .map(|p| format!("{}@{}", B64.encode(p.key), p.addr))
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn id(&self) -> Hash {
        hash(&(LEGACY, self)) // stable identity across protocol upgrades
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Binding {
    pub group: Group,
    pub snapshot: Option<Hash>,
    pub guardians: Option<Council>,
}
impl Binding {
    pub fn id(&self) -> Hash {
        let mut h = if self.guardians.is_some() {
            hash(&(PROTOCOL, self))
        } else {
            hash(&(LEGACY, (&self.group, self.snapshot)))
        };
        h[..8].copy_from_slice(if self.guardians.is_some() {
            b"BWQUOR02"
        } else {
            b"BWQUOR01"
        });
        h
    }
    pub fn parse(checkpoint: Option<Hash>, evidence: &[Vec<u8>]) -> Result<Option<Self>> {
        let Some(h) =
            checkpoint.filter(|v| v.starts_with(b"BWQUOR01") || v.starts_with(b"BWQUOR02"))
        else {
            return Ok(None);
        };
        ensure!(evidence.len() == 1 && evidence[0].len() < 1024);
        let b: Self = if h.starts_with(b"BWQUOR01") {
            let (group, snapshot) = decode(&evidence[0])?;
            Self {
                group,
                snapshot,
                guardians: None,
            }
        } else {
            let b: Self = decode(&evidence[0])?;
            b.guardians.context("Chybí nezávislé klíče.")?.check()?;
            b
        };
        ensure!(b.id() == h);
        b.group.check()?;
        Ok(Some(b))
    }
}
pub fn group(code: &str) -> Option<String> {
    parse_ticket(code)
        .ok()?
        .witnesses()
        .map(|g| g.description())
}
#[derive(Clone, Serialize, Deserialize)]
struct Initial {
    bundle: Bundle,
    code: String,
    grant: membership::Grant,
    rules: Vec<u8>,
}
#[derive(Clone, Serialize, Deserialize)]
enum Change {
    Start(Initial, Option<consensus::Seal>),
    Freeze(String),
    Seal(Manifest),
    Adjust(approval::Decision),
    Expire(Vec<Hash>, Hash),
    ConfirmTime(String, u64),
    Register(membership::Grant),
    Rules(Vec<u8>, Hash, Vec<u8>),
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
enum Phase {
    Empty,
    Active,
    Frozen(Hash),
    Sealed(Hash),
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
struct Head {
    room: Hash,
    era: Hash,
    group: Hash,
    height: u64,
    tip: Hash,
    phase: Phase,
    grant: Hash,
    rules: Hash,
    transfer_full: bool,
    expired_through: u64,
    ledger: Hash,
    trail: Hash,
    recent: [(u8, Hash); 4],
}
fn rule_message(h: Head, data: &[u8]) -> Hash {
    hash(&(PROTOCOL, b"device-role", h, digest(data)))
}
impl Head {
    fn initial(base: &Ticket) -> Self {
        let room = archive::scope(base);
        let era = base.control_scope();
        Self {
            room,
            era,
            group: [0; 32],
            height: 0,
            tip: hash(&(PROTOCOL, room, era)),
            phase: Phase::Empty,
            grant: [0; 32],
            rules: [0; 32],
            transfer_full: false,
            expired_through: 0,
            ledger: [0; 32],
            trail: Trail::default().id(),
            recent: [(0, [0; 32]); 4],
        }
    }
    fn check_transfer(&self, base: &Ticket, t: &Ticket) -> Result<()> {
        ensure!(
            !self.transfer_full || base.ruler().unwrap().0 == t.ruler().unwrap().0,
            "Před předáním vlastnictví uvolni místo v registru zrušených členství."
        );
        Ok(())
    }
    fn live(&self, t: &Ticket) -> bool {
        self.room == archive::scope(t)
            && self.era == t.control_scope()
            && self.phase == Phase::Active
            && t.witnesses().is_some_and(|g| g.id() == self.group)
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct State {
    head: Head,
    bundle: Bundle,
    target: Option<String>,
    successor: Option<Hash>,
    code: String,
    grant: Option<membership::Grant>,
    rules: Vec<u8>,
}
impl State {
    fn new(t: &Ticket) -> Result<Self> {
        Ok(Self {
            head: Head::initial(t),
            bundle: Default::default(),
            target: None,
            successor: None,
            code: t.code()?,
            grant: None,
            rules: vec![],
        })
    }

    // A separately committed deadline allows recovery even if the previous
    // owner is offline and the candidate's last local ban has expired.
    fn expire_before_transfer(&mut self, board: &custom::Board, cutoff: u64) -> bool {
        if cutoff <= self.head.expired_through {
            return false;
        }
        let local = board
            .active(self.head.expired_through)
            .any(|o| !o.action.once() && !o.live(cutoff));
        let inherited = &mut self.bundle.ledger.orders;
        let n = inherited.len();
        inherited.retain(|_, (_, o)| o.live(cutoff));
        if !local && n == inherited.len() {
            return false;
        }
        self.head.expired_through = cutoff;
        true
    }
    fn transition(&self, g: &Group, op: &Change, fresh: bool) -> Result<Self> {
        let mut next = self.clone();
        let base = parse_ticket(&self.code)?;
        let h = self.head;
        ensure!(h.group == g.id() || h.phase == Phase::Empty);
        match op {
            Change::Start(initial, seal) => {
                let t = parse_ticket(&initial.code)?;
                ensure!(t.witnesses().as_ref() == Some(g) && t.successor_of(&base));
                match base.witnesses() {
                    None => ensure!(h.phase == Phase::Empty && seal.is_none()),
                    Some(old) => {
                        let seal = seal
                            .as_ref()
                            .context("Chybí závazné ukončení staré generace.")?;
                        seal.check(&old, &base, &t)?;
                        if &old == g {
                            ensure!(
                                h.phase == Phase::Sealed(t.control_scope()) && h.tip == seal.tip
                            );
                        } else {
                            ensure!(
                                h.phase == Phase::Empty
                                    && old.0.iter().all(|p| !g.contains(&p.key))
                            );
                        }
                    }
                }
                ensure!(t.guardians().is_some(), "Požadován protokol v2.");
                initial.bundle.check(&base, &t, seal.as_ref())?;
                initial
                    .bundle
                    .ledger
                    .validate_register(&initial.grant.state, true)?;
                next.bundle = initial.bundle.clone();
                next.target = None;
                let grant = &initial.grant;
                ensure!(
                    grant.key == [0; 24]
                        && grant.state.revision == 1
                        && grant
                            .state
                            .entries
                            .iter()
                            .all(|(k, m)| m.revoked || *k == t.ruler().unwrap().0)
                );
                grant.verify_register(&t)?;
                let b = custom::validate(&t, &initial.rules)?;
                ensure!(b.owner() == t.ruler().map(|r| r.0) && b.council_bytes()? == initial.rules);
                ensure!(
                    b.policy().is_some_and(|p| p.members.is_empty())
                        && b.active(0).next().is_none()
                        && b.signed_orders().next().is_none(),
                    "Správa začíná s uzavřeným vstupem a odděleným registrem omezení."
                );
                if fresh {
                    ensure!(
                        b.active(archive::now())
                            .filter(|o| !o.action.once())
                            .count()
                            <= custom::moderation::MAX
                    );
                }
                next.code = initial.code.clone();
                next.grant = Some(grant.clone());
                next.rules = initial.rules.clone();
                next.successor = None;
                next.head.phase = Phase::Active;
                next.head.era = t.control_scope();
                next.head.expired_through = 0;
            }
            Change::ConfirmTime(code, cutoff) => {
                let t = parse_ticket(code)?;
                ensure!(
                    h.live(&base)
                        && t.successor_of(&base)
                        && t.guardians().is_some()
                        && *cutoff > h.expired_through
                );
                if fresh {
                    ensure!(
                        *cutoff <= archive::now().saturating_sub(30_000),
                        "Čas pro vypršení nelze potvrdit."
                    );
                }
                let board = custom::validate(&base, &self.rules)?;
                let changed = next.expire_before_transfer(&board, *cutoff);
                ensure!(changed);
            }
            Change::Freeze(code) => {
                let t = parse_ticket(code)?;
                ensure!(h.live(&base) && t.successor_of(&base) && t.witnesses().is_some());
                h.check_transfer(&base, &t)?;
                ensure!(t.guardians().is_some());
                let board = custom::validate(&base, &self.rules)?;
                let r = &self.grant.as_ref().context("Chybí registr.")?.state;
                next.bundle
                    .ledger
                    .collect(&base, &t, r, &board, h.expired_through)?;
                ensure!(bytes(&next.bundle)?.len() <= 512 * 1024);
                next.target = Some(code.clone());
                if fresh {
                    let prior = custom::validate(&base, &self.rules)?;
                    ensure!(
                        prior
                            .active(archive::now())
                            .filter(|o| !o.action.once())
                            .count()
                            <= custom::moderation::MAX
                    );
                }
                next.successor = Some(t.ruler().unwrap().2);
                next.head.phase = Phase::Frozen(t.control_scope());
            }
            Change::Seal(m) => {
                ensure!(*m == self.manifest()?);
                next.head.phase = Phase::Sealed(m.target);
            }
            Change::Adjust(d) => {
                ensure!(h.live(&base) && base.guardians().is_some());
                d.apply(&base, h, &mut next.bundle.ledger)?;
            }
            Change::Expire(ids, device) => {
                ensure!(self.grant.as_ref().is_some_and(|g| {
                    g.state
                        .entries
                        .values()
                        .any(|m| !m.revoked && m.devices.contains(device))
                }));
                ensure!(h.live(&base) && base.guardians().is_some());
                next.bundle.ledger.expire(ids, fresh)?;
            }
            Change::Register(grant) => {
                ensure!(base.guardians().is_some());
                self.bundle.ledger.validate_register(&grant.state, false)?;
                ensure!(h.live(&base) && grant.key == [0; 24]);
                grant.verify_register(&base)?;
                let old = self.grant.as_ref().context("Chybí registr.")?;
                let r = &grant.state;
                ensure!(
                    r.previous == old.id()
                        && old.state.revision.checked_add(1) == Some(r.revision)
                        && r.generation >= old.state.generation
                        && (r.generation == old.state.generation)
                            == (r.key_hash == old.state.key_hash)
                        && (r.writer == old.state.writer || r.generation > old.state.generation)
                );
                let b = custom::validate(&base, &self.rules)?;
                for (id, member) in &old.state.entries {
                    if member.revoked {
                        ensure!(
                            r.entries.get(id).is_none_or(|m| m.revoked),
                            "Nejdřív povol novou žádost."
                        );
                    } else {
                        ensure!(r.entries.contains_key(id));
                        if member.devices.iter().any(|d| !r.allows(*id, *d)) || r.revoked(*id) {
                            ensure!(
                                r.generation > old.state.generation,
                                "Odebrání vyžaduje rotaci klíče."
                            );
                        }
                    }
                    if r.revoked(*id) || !r.entries.contains_key(id) {
                        ensure!(
                            b.policy().is_none_or(|p| !p.members.contains_key(id)),
                            "Odeber původní roli."
                        );
                    }
                }
                for (id, m) in &r.entries {
                    if fresh && !m.revoked && m.devices.iter().any(|d| !old.state.allows(*id, *d)) {
                        ensure!(
                            !b.blocked(*id, custom::moderation::BAN | custom::moderation::KICK)
                        );
                    }
                }
                next.grant = Some(grant.clone());
            }
            Change::Rules(data, device, sig) => {
                EndpointId::from_bytes(device)?.verify(
                    &rule_message(h, data),
                    &Signature::from_bytes(sig.as_slice().try_into()?),
                )?;
                ensure!(h.live(&base));
                let b = custom::validate(&base, &self.rules)?;
                let target = custom::validate(&base, data)?;
                ensure!(base.guardians().is_some());
                let protected = &self.bundle.ledger;
                ensure!(
                    self.grant.as_ref().is_some_and(|g| g
                        .state
                        .entries
                        .iter()
                        .any(|(id, m)| !m.revoked
                            && !protected.denies(*id)
                            && m.devices.contains(device)))
                );
                ensure!(
                    target
                        .active(0)
                        .all(|o| !protected.orders.contains_key(&o.id))
                );
                ensure!(target.signed_orders().all(|s| !matches!(s.order.action,custom::moderation::Action::Lift(id) if protected.orders.contains_key(&id))));
                if b.id(custom::Slot::Policy) != target.id(custom::Slot::Policy) {
                    // A checkpoint can omit expired local orders, never a live order.
                    for o in b.active(0).filter(|o| !o.action.once()) {
                        if !target.active(0).any(|p| p == o) {
                            ensure!(
                                o.until != 0 && (!fresh || o.until <= archive::now()),
                                "Změna rolí odstraňuje platné omezení."
                            );
                        }
                    }
                    ensure!(target.active(0).all(|o| b.active(0).any(|p| p == o)));
                }
                ensure!(target.council_bytes()? == *data);
                if fresh {
                    ensure!(
                        target
                            .active(archive::now())
                            .filter(|o| !o.action.once())
                            .count()
                            <= custom::moderation::MAX
                    );
                }
                let members = &self.grant.as_ref().context("Chybí registr.")?.state;
                ensure!(
                    target.policy().is_some_and(|p| p
                        .members
                        .keys()
                        .all(|id| members.entries.get(id).is_some_and(|m| !m.revoked))),
                    "Role vyžadují aktuální členství."
                );
                b.authorize_change(
                    &target,
                    &self.grant.as_ref().context("Chybí členství.")?.state,
                    *device,
                    fresh,
                )?;
                next.rules = data.clone();
            }
        }
        next.head.group = g.id();
        let register = next.grant.as_ref().unwrap();
        next.head.transfer_full = register
            .state
            .entries
            .values()
            .filter(|m| m.revoked)
            .count()
            + 2
            > membership::MAX_PROFILES;
        next.head.grant = hash(&register.id());
        next.head.rules = digest(&next.rules);
        next.head.height = h.height.checked_add(1).context("Limit rozhodnutí")?;
        next.head.ledger = next.bundle.ledger.id();
        next.head.tip = receipts::tip(h.tip, g.id(), op)?;
        next.head.recent.rotate_right(1);
        let kind = match op {
            Change::Start(..) => 1,
            Change::Freeze(_) => 2,
            Change::Seal(_) => 3,
            Change::Register(_) => 4,
            Change::Rules(..) => 5,
            Change::Adjust(..) => 6,
            Change::Expire(..) | Change::ConfirmTime(..) => 7,
        };
        next.head.recent[0] = (kind, next.head.tip);
        Ok(next)
    }
}
