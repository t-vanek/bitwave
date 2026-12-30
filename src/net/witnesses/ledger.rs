//! This state is never writable through room policy or the membership register.
use super::*;
use custom::moderation::{self as md, Action, Order};

#[derive(Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(in crate::net) struct RestrictionLedger {
    pub(in crate::net) orders: BTreeMap<Hash, (u64, Order)>,
    // profile -> original epoch, membership id and date
    pub(in crate::net) revoked: BTreeMap<Hash, (u64, Hash, u64)>,
    pub(super) council: Option<Council>,
}

impl RestrictionLedger {
    pub(in crate::net) fn id(&self) -> Hash {
        hash(&(PROTOCOL, b"restrictions", self))
    }
    pub(super) fn count(&self) -> u32 {
        (self.orders.len() + self.revoked.len()) as u32
    }
    pub(super) fn denies(&self, key: Hash) -> bool {
        self.revoked.contains_key(&key)
            || self
                .orders
                .values()
                .any(|(_, o)| o.target == key && o.action == Action::Ban)
    }
    pub(in crate::net) fn check(&self, t: &Ticket) -> Result<()> {
        let c = self.council.context("Chybí schvalovatelé.")?;
        c.verify(t)?;
        let owner = t.ruler().context("Chybí vlastník.")?.0;
        ensure!(
            !self.denies(owner),
            "Nový vlastník má zákaz vstupu nebo zrušené členství."
        );
        ensure!(
            self.revoked.len() < membership::MAX_PROFILES && self.orders.len() <= 1024,
            "Přenos překračuje kapacitu registru omezení."
        );
        ensure!(self.orders.iter().all(|(id, (_, o))| *id == o.id
            && !o.action.once()
            && !matches!(o.action, Action::Lift(_))
            && (o.until == 0 || o.at < o.until)));
        Ok(())
    }
    pub(in crate::net) fn validate_register(
        &self,
        r: &membership::Register,
        initial: bool,
    ) -> Result<()> {
        for (profile, (_, id, since)) in &self.revoked {
            ensure!(
                r.entries
                    .get(profile)
                    .is_some_and(|m| m.revoked && m.id == *id && m.since == *since),
                "Chybí chráněné zrušené členství."
            );
        }
        if initial {
            ensure!(r.entries.len() == self.revoked.len() + 1);
        }
        ensure!(
            r.entries.iter().all(|(p, m)| m.revoked || !self.denies(*p)),
            "Zákaz vstupu stále platí."
        );
        Ok(())
    }
    pub(in crate::net) fn collect(
        &mut self,
        base: &Ticket,
        t: &Ticket,
        r: &membership::Register,
        b: &custom::Board,
        cutoff: u64,
    ) -> Result<()> {
        let source = base.control_scope();
        let epoch = base.number();
        let former = base.ruler().context("Chybí vlastník.")?.0;
        if self.council.is_none() {
            self.council = t.guardians();
        }
        // Never consult a clock when constructing the signed transfer.
        for o in b.active(cutoff).filter(|o| !o.action.once()) {
            ensure!(
                self.orders.insert(o.id, (epoch, o.clone())).is_none(),
                "Duplicitní omezení."
            );
        }
        for (&key, m) in &r.entries {
            if m.revoked || (key == former && key != t.ruler().unwrap().0) {
                self.revoked.entry(key).or_insert((epoch, m.id, m.since));
            }
            if !m.revoked && key != former {
                for (flag, action) in [(md::NO_CHAT, Action::Chat), (md::NO_MIC, Action::Mute)] {
                    if b.rights(&key) & flag != 0 {
                        let id = hash(&(
                            PROTOCOL,
                            b"role-limit",
                            source,
                            key,
                            flag,
                            b.id(custom::Slot::Policy),
                        ));
                        let order = Order {
                            id,
                            actor: former,
                            target: key,
                            action,
                            at: m.since,
                            until: 0,
                            rank: 0,
                        };
                        ensure!(self.orders.insert(id, (epoch, order)).is_none());
                    }
                }
            }
        }
        self.check(t)
    }
    pub(super) fn due(&self, now: u64) -> Vec<Hash> {
        self.orders
            .iter()
            .filter(|(_, (_, o))| o.until != 0 && o.until <= now.saturating_sub(30_000))
            .map(|(k, _)| *k)
            .collect()
    }
    pub(super) fn expire(&mut self, ids: &[Hash], fresh: bool) -> Result<()> {
        ensure!(!ids.is_empty() && ids.len() <= 1024 && ids.windows(2).all(|p| p[0] < p[1]));
        let safe = archive::now().saturating_sub(30_000);
        for id in ids {
            let (_, o) = self.orders.remove(id).context("Neznámé omezení.")?;
            ensure!(
                o.until != 0 && (!fresh || o.until <= safe),
                "Vypršení není potvrzené."
            );
        }
        Ok(())
    }
}
