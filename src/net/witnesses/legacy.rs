//! In-place upgrade of a quiescent v1 replica.

// Decode the previous disk format only after checking the independent DPAPI
// watermark. Never process v1 network messages or discard an unfinished round.
use super::*;
use consensus::{Proof, Replica};
pub(super) const MAGIC: &[u8] = b"BW-DISK-02\0";
#[derive(Serialize, Deserialize)]
struct OldHead {
    room: Hash,
    era: Hash,
    group: Hash,
    height: u64,
    tip: Hash,
    phase: Phase,
    grant: Hash,
    rules: Hash,
    transfer_full: bool,
    recent: [(u8, Hash); 4],
}
#[derive(Serialize, Deserialize)]
struct OldState {
    head: OldHead,
    successor: Option<Hash>,
    code: String,
    grant: Option<membership::Grant>,
    rules: Vec<u8>,
}
#[derive(Serialize, Deserialize)]
struct OldSeal {
    parent: Hash,
    tip: Hash,
    proof: Proof,
}
#[derive(Serialize, Deserialize)]
enum OldChange {
    Start((String, membership::Grant, Vec<u8>), Option<OldSeal>),
    Freeze(String),
    Seal(Hash),
    Register(membership::Grant),
    Rules(Vec<u8>, Hash, Vec<u8>),
}
#[derive(Serialize, Deserialize)]
struct OldRound {
    promised: u64,
    choice: Option<Hash>,
    lock: Option<(Proof, OldChange)>,
}
#[derive(Serialize, Deserialize)]
struct OldReplica {
    state: OldState,
    view: OldRound,
    seal: Option<OldSeal>,
    chain: Vec<(Group, (Proof, OldChange))>,
}
pub(super) fn migrate(raw: &[u8], group: &Group) -> Result<Replica> {
    let old: OldReplica = decode(raw)?;
    let st = old.state;
    let h = st.head;
    let base = parse_ticket(&st.code)?;
    ensure!(
        base.guardians().is_none()
            && h.era == base.control_scope()
            && h.room == archive::scope(&base)
    );
    ensure!(
        old.view.promised == 0
            && old.view.choice.is_none()
            && old.view.lock.is_none()
            && old.seal.is_none()
            && st.successor.is_none(),
        "Před aktualizací dokonči původní hlasování."
    );
    let mut r = Replica::new(&base)?;
    if h.phase == Phase::Empty {
        ensure!(h.height == 0 && old.chain.is_empty() && st.grant.is_none() && st.rules.is_empty());
        return Ok(r);
    }
    ensure!(
        h.phase == Phase::Active
            && base.witnesses().as_ref() == Some(group)
            && h.group == group.id()
    );
    let (g, (proof, op)) = old.chain.last().context("Chybí původní rozhodnutí.")?;
    let b = proof.ballot;
    ensure!(
        g == group
            && b.group == g.id()
            && b.tip == h.tip
            && h.tip == hash(&(LEGACY, b.parent, g.id(), op))
            && (QUORUM..=4).contains(&proof.votes.len())
    );
    for (pk, sig) in &proof.votes {
        ensure!(group.contains(pk));
        EndpointId::from_bytes(pk)?.verify(
            &bytes(&(LEGACY, (2u8, b)))?,
            &Signature::from_bytes(sig.as_slice().try_into()?),
        )?;
    }
    let grant = st.grant.context("Chybí původní registr.")?;
    grant.verify_register(&base)?;
    ensure!(grant.key == [0; 24] && hash(&grant.id()) == h.grant && digest(&st.rules) == h.rules);
    ensure!(custom::validate(&base, &st.rules)?.council_bytes()? == st.rules);
    r.state.head = Head {
        room: h.room,
        era: h.era,
        group: h.group,
        height: h.height,
        tip: h.tip,
        phase: h.phase,
        grant: h.grant,
        rules: h.rules,
        transfer_full: h.transfer_full,
        expired_through: 0,
        recent: h.recent,
        ledger: r.state.bundle.ledger.id(),
        trail: Trail::default().id(),
    };
    r.state.rules = st.rules;
    r.state.grant = Some(grant);
    Ok(r)
}

#[cfg(test)]
pub(super) fn fixture(
    base: &Ticket,
    t: &Ticket,
    group: &Group,
    keys: &[SecretKey],
) -> Result<Replica> {
    let (mut grant, _) = membership::Book::local(t)?;
    grant.key.fill(0);
    let rules = custom::offline_board(t)?.council_bytes()?;
    let op = OldChange::Start((t.code()?, grant.clone(), rules.clone()), None);
    let parent = hash(&(LEGACY, archive::scope(base), base.control_scope()));
    let tip = hash(&(LEGACY, parent, group.id(), &op));
    let ballot = consensus::Ballot {
        group: group.id(),
        parent,
        round: 1,
        tip,
    };
    let msg = bytes(&(LEGACY, (2u8, ballot)))?;
    let proof = Proof {
        ballot,
        votes: keys
            .iter()
            .map(|k| (*k.public().as_bytes(), k.sign(&msg).to_bytes().to_vec()))
            .collect(),
    };
    let head = OldHead {
        room: archive::scope(t),
        era: t.control_scope(),
        group: group.id(),
        height: 1,
        tip,
        phase: Phase::Active,
        grant: hash(&grant.id()),
        rules: digest(&rules),
        transfer_full: false,
        recent: [(1, tip); 4],
    };
    let mut old = OldReplica {
        state: OldState {
            head,
            successor: None,
            code: t.code()?,
            grant: Some(grant),
            rules,
        },
        view: OldRound {
            promised: 1,
            choice: None,
            lock: None,
        },
        seal: None,
        chain: vec![(group.clone(), (proof, op))],
    };
    assert!(migrate(&bytes(&old)?, group).is_err());
    old.view.promised = 0;
    migrate(&bytes(&old)?, group)
}
