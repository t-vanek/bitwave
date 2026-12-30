//! Client-relayed authenticated PBFT rounds, one sequence number at a time.
//! Persist promise, prepare choice and prepared certificate BEFORE replying.
//! A higher view requires three signed reports and must preserve the highest
//! prepared value. A commit needs three second-phase votes, never just a poll.
use super::*;
type Votes = BTreeMap<Hash, Vec<u8>>;
const PREPARE: u8 = 1;
const COMMIT: u8 = 2;
fn sign<T: Serialize>(s: &SecretKey, v: &T) -> Result<Vec<u8>> {
    Ok(s.sign(&bytes(&(PROTOCOL, v))?).to_bytes().to_vec())
}
fn check<T: Serialize>(g: &Group, key: &Hash, v: &T, sig: &[u8]) -> Result<()> {
    ensure!(g.contains(key));
    EndpointId::from_bytes(key)?.verify(
        &bytes(&(PROTOCOL, v))?,
        &Signature::from_bytes(sig.try_into()?),
    )?;
    Ok(())
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Ballot {
    pub group: Hash,
    pub parent: Hash,
    pub round: u64,
    pub tip: Hash,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Proof {
    pub ballot: Ballot,
    pub votes: Votes,
}
impl Proof {
    fn check(&self, g: &Group, kind: u8) -> Result<()> {
        ensure!(
            self.ballot.group == g.id()
                && self.ballot.round > 0
                && (QUORUM..=4).contains(&self.votes.len())
        );
        for (k, v) in &self.votes {
            check(g, k, &(kind, self.ballot), v)?;
        }
        Ok(())
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Seal {
    pub manifest: Manifest,
    pub tip: Hash,
    proof: Proof,
}
impl Proof {
    pub(super) fn committed(&self, g: &Group) -> Result<()> {
        self.check(g, COMMIT)
    }
}
impl Seal {
    pub fn verify(&self, g: &Group) -> Result<()> {
        self.proof.committed(g)?;
        let m = self.manifest;
        ensure!(
            m.old == g.id()
                && self.proof.ballot.tip == self.tip
                && self.proof.ballot.parent == m.freeze
                && self.tip == receipts::tip(m.freeze, g.id(), &Change::Seal(m))?
        );
        Ok(())
    }
    pub fn certified(&self, g: &Group, h: Head) -> bool {
        let m = self.manifest;
        h.phase == Phase::Sealed(m.target)
            && self.tip == h.tip
            && m.room == h.room
            && m.source == h.era
            && m.ledger == h.ledger
            && m.trail == h.trail
            && m.register == h.grant
            && m.rules == h.rules
            && self.verify(g).is_ok()
    }
    pub fn check(&self, old: &Group, base: &Ticket, t: &Ticket) -> Result<()> {
        self.verify(old)?;
        let m = self.manifest;
        ensure!(
            m.room == archive::scope(t)
                && m.source == base.control_scope()
                && m.target == t.control_scope()
                && t.successor_of(base)
                && t.witnesses().is_some_and(|g| m.new == g.id())
        );
        Ok(())
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Prepared {
    pub proof: Proof,
    pub value: Change,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Report {
    pub key: Hash,
    pub lock: Option<Proof>,
    pub signature: Vec<u8>,
}
impl Report {
    fn data(b: Ballot, lock: &Option<Proof>) -> (u8, Hash, Hash, u64, Hash) {
        (3, b.group, b.parent, b.round, hash(lock))
    }
}
fn highest(g: &Group, b: Ballot, reports: &[Report]) -> Result<Option<Ballot>> {
    let mut keys = BTreeSet::new();
    ensure!((QUORUM..=4).contains(&reports.len()));
    let mut winner = None;
    for r in reports {
        ensure!(keys.insert(r.key));
        check(g, &r.key, &Report::data(b, &r.lock), &r.signature)?;
        if let Some(lock) = &r.lock {
            lock.check(g, PREPARE)?;
            let prior = lock.ballot;
            ensure!(prior.parent == b.parent && prior.round < b.round);
            if winner.is_none_or(|v: Ballot| v.round < prior.round) {
                winner = Some(prior);
            }
        }
    }
    Ok(winner)
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Decision {
    pub proof: Proof,
    pub value: Change,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Progress {
    pub key: Hash,
    pub nonce: Hash,
    pub head: Head,
    pub round: u64,
    pub signature: Vec<u8>,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) enum Request {
    Read(Hash),
    Rules(Hash),
    Promise(Group, Ballot, Change, Vec<u8>, Vec<Progress>),
    Prepare(Group, Ballot, Change, Vec<Report>),
    Commit(Group, Prepared),
    Publish(Group, Decision),
    Fetch(Hash, u64),
    Transfer(Hash, Vec<u8>),
    Deliver(Package),
    Inspect(String, u64, Vec<u8>),
    Manifest,
}
#[derive(Serialize, Deserialize)]
pub(super) enum Reply {
    Status(Head, u64, Option<Seal>, Vec<u8>, Trail),
    Rules(Vec<u8>, RestrictionLedger),
    Transfer(Package),
    Manifest(Manifest),
    Inspected(Hash, bool),
    Report(Report, Option<Change>),
    Vote(Vec<u8>),
    Done(Hash),
    History(Group, Decision),
    Snapshot(State, Option<Seal>),
}
#[derive(Clone, Serialize, Deserialize, Default)]
struct Round {
    promised: u64,
    choice: Option<Hash>,
    lock: Option<Prepared>,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Replica {
    pub state: State,
    view: Round,
    pub seal: Option<Seal>,
    pub chain: Vec<(Group, Decision)>,
    pub inbox: Option<Package>,
}
impl Replica {
    pub fn new(base: &Ticket) -> Result<Self> {
        Ok(Self {
            state: State::new(base)?,
            view: Round::default(),
            seal: None,
            chain: vec![],
            inbox: None,
        })
    }
    pub fn status(&self, s: &SecretKey, nonce: Hash, group: Hash) -> Result<Reply> {
        let h = self.state.head;
        let r = self.view.promised;
        Ok(Reply::Status(
            h,
            r,
            self.seal.clone(),
            sign(s, &(4u8, group, nonce, h, r))?,
            self.state.bundle.trail.clone(),
        ))
    }
    fn valid(&self, g: &Group, b: Ballot, op: &Change, ready: bool) -> Result<State> {
        ensure!(b.group == g.id() && b.parent == self.state.head.tip && b.round != 0);
        if matches!(op, Change::Seal(_)) {
            ensure!(ready, "Probíhá bezpečnostní prodleva.");
        }
        let next = self.state.transition(g, op, false)?;
        ensure!(b.tip == next.head.tip);
        Ok(next)
    }
    pub fn handle(
        &mut self,
        s: &SecretKey,
        req: Request,
        ready: bool,
        mut persist: impl FnMut(&Self) -> Result<()>,
    ) -> Result<Reply> {
        let key = *s.public().as_bytes();
        match req {
            Request::Manifest => Ok(Reply::Manifest(self.state.manifest()?)),
            Request::Inspect(..) | Request::Deliver(..) | Request::Transfer(..) => {
                bail!("Chybí ověření protistrany.")
            }
            Request::Read(_) => bail!("Přímé potvrzení vyžaduje připnutou konfiguraci."),
            Request::Rules(id) => {
                ensure!(
                    self.state.head.phase == Phase::Active && self.state.head.grant == hash(&id)
                );
                Ok(Reply::Rules(
                    self.state.rules.clone(),
                    self.state.bundle.ledger.clone(),
                ))
            }
            Request::Fetch(parent, height) => {
                if height < self.state.head.height
                    && !self
                        .chain
                        .iter()
                        .any(|(_, d)| d.proof.ballot.parent == parent)
                {
                    return Ok(Reply::Snapshot(self.state.clone(), self.seal.clone()));
                }
                let (g, d) = self
                    .chain
                    .iter()
                    .find(|(_, d)| d.proof.ballot.parent == parent)
                    .context("Chybí krok.")?;
                Ok(Reply::History(g.clone(), d.clone()))
            }
            Request::Promise(g, b, op, signature, progress) => {
                let proposer = match &op {
                    Change::Start(initial, _) => {
                        parse_ticket(&initial.code)?
                            .ruler()
                            .context("Chybí autorita")?
                            .2
                    }
                    Change::Freeze(code) | Change::ConfirmTime(code, _) => {
                        parse_ticket(code)?.ruler().context("Chybí autorita")?.2
                    }
                    Change::Seal(_) => self.state.successor.context("Chybí nová správa")?,
                    Change::Adjust(_) | Change::Register(_) => {
                        parse_ticket(&self.state.code)?
                            .ruler()
                            .context("Chybí autorita")?
                            .2
                    }
                    Change::Rules(_, device, _) | Change::Expire(_, device) => *device,
                };
                EndpointId::from_bytes(&proposer)?.verify(
                    &hash(&(PROTOCOL, b"proposal", b)),
                    &Signature::from_bytes(signature.as_slice().try_into()?),
                )?;
                ensure!(
                    g.contains(&key)
                        && b.round > self.view.promised
                        && (b.round <= self.view.promised.saturating_add(1024)
                            || progress
                                .iter()
                                .filter(|p| p.head == self.state.head
                                    && p.round >= b.round - 1
                                    && check(
                                        &g,
                                        &p.key,
                                        &(4u8, g.id(), p.nonce, p.head, p.round),
                                        &p.signature
                                    )
                                    .is_ok())
                                .map(|p| p.key)
                                .collect::<BTreeSet<_>>()
                                .len()
                                >= 2)
                );
                self.valid(&g, b, &op, ready)?;
                self.view.promised = b.round;
                self.view.choice = None;
                persist(self)?;
                let lock = self.view.lock.as_ref().map(|p| p.proof.clone());
                let signature = sign(s, &Report::data(b, &lock))?;
                Ok(Reply::Report(
                    Report {
                        key,
                        lock,
                        signature,
                    },
                    self.view.lock.as_ref().map(|p| p.value.clone()),
                ))
            }
            Request::Prepare(g, b, op, reports) => {
                ensure!(
                    g.contains(&key)
                        && b.round >= self.view.promised
                        && (b.round > self.view.promised
                            || self.view.choice.is_none_or(|v| v == b.tip))
                );
                ensure!(highest(&g, b, &reports)?.is_none_or(|p| p.tip == b.tip));
                self.valid(&g, b, &op, ready)?;
                // Validate time-dependent admission only before the first
                // prepare quorum. A certified replay is deterministic.
                if reports.iter().all(|r| r.lock.is_none()) {
                    self.state.transition(&g, &op, true)?;
                }
                self.view.promised = b.round;
                self.view.choice = Some(b.tip);
                persist(self)?;
                Ok(Reply::Vote(sign(s, &(PREPARE, b))?))
            }
            Request::Commit(g, p) => {
                let b = p.proof.ballot;
                ensure!(
                    g.contains(&key)
                        && b.round >= self.view.promised
                        && (b.round > self.view.promised
                            || self.view.choice.is_none_or(|v| v == b.tip))
                );
                p.proof.check(&g, PREPARE)?;
                self.valid(&g, b, &p.value, ready)?;
                self.view = Round {
                    promised: b.round,
                    choice: Some(b.tip),
                    lock: Some(p),
                };
                persist(self)?;
                Ok(Reply::Vote(sign(s, &(COMMIT, b))?))
            }
            Request::Publish(g, d) => {
                let b = d.proof.ballot;
                ensure!(g.contains(&key));
                d.proof.check(&g, COMMIT)?;
                if self.state.head.tip != b.tip {
                    // A certified decision can also catch up a lagging replica.
                    self.state = self.valid(&g, b, &d.value, true)?;
                    self.view = Round::default();
                    self.seal = if let Change::Seal(m) = &d.value {
                        Some(Seal {
                            tip: b.tip,
                            manifest: *m,
                            proof: d.proof.clone(),
                        })
                    } else {
                        None
                    };
                    if let Change::Start(i, s) = &d.value {
                        self.state.bundle.trail.push(i, s, &d.proof)?;
                        self.state.head.trail = self.state.bundle.trail.id();
                        self.inbox = None;
                    }
                    if self.chain.len() >= 4 {
                        self.chain.remove(0);
                    }
                    self.chain.push((g, d));
                    persist(self)?;
                }
                Ok(Reply::Done(b.tip))
            }
        }
    }
}
pub(super) fn status(g: &Group, k: &Hash, n: Hash, r: &Reply) -> Option<(Head, u64, Option<Seal>)> {
    if let Reply::Status(h, v, s, sig, trail) = r
        && h.trail == trail.id()
        && check(g, k, &(4u8, g.id(), n, h, v), sig).is_ok()
    {
        return Some((*h, *v, s.clone()));
    }
    None
}
pub(super) fn choose(
    g: &Group,
    b: &mut Ballot,
    value: &mut Change,
    answers: Vec<(Hash, Reply)>,
) -> Result<Vec<Report>> {
    let mut reports = vec![];
    let mut values = BTreeMap::new();
    for (key, r) in answers {
        if let Reply::Report(report, prior) = r
            && key == report.key
            && check(g, &key, &Report::data(*b, &report.lock), &report.signature).is_ok()
        {
            if let Some(lock) = &report.lock {
                let Some(v) = prior else { continue };
                if lock.check(g, PREPARE).is_err()
                    || lock.ballot.parent != b.parent
                    || lock.ballot.round >= b.round
                    || receipts::tip(b.parent, g.id(), &v).ok() != Some(lock.ballot.tip)
                {
                    continue;
                }
                values.insert(lock.ballot.tip, v);
            }
            reports.push(report);
        }
    }
    if let Some(prior) = highest(g, *b, &reports)? {
        b.tip = prior.tip;
        *value = values
            .remove(&prior.tip)
            .context("Chybí připravené rozhodnutí.")?;
    }
    Ok(reports)
}
pub(super) fn votes(
    g: &Group,
    b: Ballot,
    commit: bool,
    replies: Vec<(Hash, Reply)>,
) -> Result<Proof> {
    let kind = if commit { COMMIT } else { PREPARE };
    let mut votes = BTreeMap::new();
    for (k, r) in replies {
        if let Reply::Vote(sig) = r
            && check(g, &k, &(kind, b), &sig).is_ok()
        {
            votes.insert(k, sig);
        }
    }
    let p = Proof { ballot: b, votes };
    p.check(g, kind)?;
    Ok(p)
}

// Do not wait for a fourth route after this phase has enough valid answers.
// The full verification is repeated before advancing the state machine.
pub(super) fn sufficient(g: &Group, req: &Request, replies: &[(Hash, Reply)]) -> bool {
    if replies.len() < QUORUM {
        return false;
    }
    match req {
        Request::Read(nonce) => {
            let valid = replies
                .iter()
                .filter_map(|(k, r)| status(g, k, *nonce, r))
                .collect::<Vec<_>>();
            valid.iter().any(|(h, ..)| {
                valid.iter().filter(|(other, ..)| h == other).count() >= QUORUM
                    && (!matches!(h.phase, Phase::Sealed(_))
                        || valid
                            .iter()
                            .any(|(_, _, s)| s.as_ref().is_some_and(|s| s.certified(g, *h))))
            })
        }
        Request::Rules(_) => false,
        Request::Promise(_, b, ..) => {
            replies
                .iter()
                .filter(|(key, r)| {
                    let Reply::Report(report, prior) = r else {
                        return false;
                    };
                    *key == report.key
                        && check(g, key, &Report::data(*b, &report.lock), &report.signature).is_ok()
                        && report.lock.as_ref().is_none_or(|lock| {
                            lock.check(g, PREPARE).is_ok()
                                && lock.ballot.parent == b.parent
                                && lock.ballot.round < b.round
                                && prior.as_ref().is_some_and(|v| {
                                    receipts::tip(b.parent, g.id(), v).ok() == Some(lock.ballot.tip)
                                })
                        })
                })
                .count()
                >= QUORUM
        }
        Request::Prepare(_, b, ..) => enough_votes(g, replies, PREPARE, *b),
        Request::Commit(_, p) => enough_votes(g, replies, COMMIT, p.proof.ballot),
        Request::Publish(_, d) => {
            replies
                .iter()
                .filter(|(_, r)| matches!(r,Reply::Done(t) if *t==d.proof.ballot.tip))
                .count()
                >= QUORUM
        }
        Request::Fetch(..)
        | Request::Transfer(..)
        | Request::Deliver(..)
        | Request::Inspect(..)
        | Request::Manifest => false,
    }
}
fn enough_votes(g: &Group, replies: &[(Hash, Reply)], phase: u8, b: Ballot) -> bool {
    replies
        .iter()
        .filter(|(key, r)| matches!(r,Reply::Vote(s) if check(g,key,&(phase,b),s).is_ok()))
        .count()
        >= QUORUM
}
