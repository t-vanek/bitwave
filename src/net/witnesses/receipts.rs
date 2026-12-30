//! A receipt discloses commitments only. A complete snapshot is sent only to
//! the successor and its pinned witnesses. The initiator is an untrusted relay.
use super::*;
use consensus::{Proof, Seal};

#[derive(Clone, Serialize, Deserialize, Default)]
pub(super) struct Bundle {
    pub ledger: RestrictionLedger,
    pub trail: Trail,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Manifest {
    pub room: Hash,
    pub source: Hash,
    pub target: Hash,
    pub old: Hash,
    pub new: Hash,
    pub register: Hash,
    pub rules: Hash,
    pub freeze: Hash,
    pub ledger: Hash,
    pub count: u32,
    pub trail: Hash,
}
impl State {
    pub(super) fn manifest(&self) -> Result<Manifest> {
        let target = parse_ticket(self.target.as_deref().context("Chybí zmrazení.")?)?;
        let h = self.head;
        ensure!(h.phase == Phase::Frozen(target.control_scope()));
        Ok(Manifest {
            room: h.room,
            source: h.era,
            target: target.control_scope(),
            old: h.group,
            new: target.witnesses().context("Chybí cílová sestava.")?.id(),
            register: h.grant,
            rules: h.rules,
            freeze: h.tip,
            ledger: self.bundle.ledger.id(),
            count: self.bundle.ledger.count(),
            trail: self.bundle.trail.id(),
        })
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Package {
    pub code: String,
    pub seal: Seal,
    pub bundle: Bundle,
}
impl Package {
    pub fn check(&self, base: &Ticket, t: &Ticket) -> Result<()> {
        ensure!(self.code == t.code()?);
        self.seal
            .check(&base.witnesses().context("Chybí sestava.")?, base, t)?;
        self.bundle.check(base, t, Some(&self.seal))
    }
}
impl Bundle {
    pub fn check(&self, base: &Ticket, t: &Ticket, seal: Option<&Seal>) -> Result<()> {
        self.ledger.check(t)?;
        self.trail.verify(base)?;
        if let Some(s) = seal {
            let m = s.manifest;
            ensure!(
                m.ledger == self.ledger.id()
                    && m.count == self.ledger.count()
                    && m.trail == self.trail.id(),
                "Neúplný přenos omezení."
            );
        } else {
            ensure!(base.witnesses().is_none() && self.ledger.council == t.guardians());
        }
        ensure!(bytes(self)?.len() <= 512 * 1024, "Snímek je příliš velký.");
        Ok(())
    }
}
// Keep the full payload commitment in the ballot even when a member sees
// only its public projections. Never recompute generation IDs from receipts.
#[derive(Clone, Serialize, Deserialize)]
struct Start {
    payload: Hash,
    room: Hash,
    era: Hash,
    transfer: Option<Hash>,
    ledger: Hash,
    count: u32,
    trail: Hash,
}
impl Start {
    fn new(i: &Initial, s: &Option<Seal>) -> Result<Self> {
        let t = parse_ticket(&i.code)?;
        Ok(Self {
            payload: hash(&(i, s)),
            room: archive::scope(&t),
            era: t.control_scope(),
            transfer: s.as_ref().map(|p| p.tip),
            ledger: i.bundle.ledger.id(),
            count: i.bundle.ledger.count(),
            trail: i.bundle.trail.id(),
        })
    }
    fn tip(&self, parent: Hash, g: Hash) -> Hash {
        hash(&(PROTOCOL, b"activation", parent, g, self))
    }
}
pub(super) fn tip(parent: Hash, g: Hash, op: &Change) -> Result<Hash> {
    if let Change::Start(i, s) = op {
        return Ok(Start::new(i, s)?.tip(parent, g));
    }
    Ok(hash(&(PROTOCOL, parent, g, op)))
}
#[derive(Clone, Serialize, Deserialize)]
struct Receipt {
    seal: Option<Seal>,
    start: Start,
    proof: Proof,
}
#[derive(Clone, Serialize, Deserialize, Default)]
pub(super) struct Trail(Vec<Receipt>);
impl Trail {
    pub fn id(&self) -> Hash {
        // Several valid vote subsets may certify the very same decision.
        hash(&(
            PROTOCOL,
            b"trail",
            self.0
                .iter()
                .map(|r| r.proof.ballot.tip)
                .collect::<Vec<_>>(),
        ))
    }
    pub fn push(&mut self, i: &Initial, s: &Option<Seal>, proof: &Proof) -> Result<()> {
        self.0.push(Receipt {
            seal: s.clone(),
            start: Start::new(i, s)?,
            proof: proof.clone(),
        });
        Ok(())
    }
    pub fn verify(&self, t: &Ticket) -> Result<()> {
        let steps = t.witness_steps()?;
        ensure!(self.0.len() == steps.len(), "Neúplná historie převzetí.");
        let mut prior = Self::default();
        for (r, (source, target, old, g)) in self.0.iter().zip(steps) {
            let h = &r.start;
            let b = r.proof.ballot;
            r.proof.committed(&g)?;
            ensure!(
                h.era == target
                    && h.room == archive::scope(t)
                    && h.trail == prior.id()
                    && b.tip == h.tip(b.parent, g.id())
                    && h.transfer == r.seal.as_ref().map(|s| s.tip)
            );
            if let Some(old) = old {
                let s = r.seal.as_ref().context("Chybí ukončení.")?;
                let m = s.manifest;
                s.verify(&old)?;
                ensure!(
                    m.room == h.room
                        && m.source == source
                        && m.target == target
                        && m.new == g.id()
                        && m.ledger == h.ledger
                        && m.count == h.count
                        && m.trail == h.trail
                        && (old != g || s.tip == b.parent)
                );
            } else {
                ensure!(r.seal.is_none());
            }
            prior.0.push(r.clone());
        }
        Ok(())
    }
}
