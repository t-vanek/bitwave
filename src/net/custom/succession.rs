use super::*;
pub(super) fn authority(t: &Ticket) -> Option<(Hash, Hash)> {
    t.era()?;
    t.ruler().map(|(owner, _, issuer)| (owner, issuer))
}
impl Board {
    pub(in crate::net) fn includes_policy(&self, older: &Self) -> bool {
        let (Some(a), Some(b)) = (self.rows.get(&Slot::Policy), older.rows.get(&Slot::Policy))
        else {
            return false;
        };
        a.id() == b.id() || (a.body.revision == b.body.revision + 1 && a.body.previous == b.id())
    }
    // The device countersigns every owner's control record. The control
    // scope in the signed bytes commits to the complete authority transition.
    pub(super) fn sign_control(
        &self,
        s: &hybrid::Signer,
        bytes: &[u8],
        issuer: Option<&iroh::SecretKey>,
    ) -> Result<Vec<u8>> {
        let mut sig = s.sign(bytes)?;
        if let Some((owner, key)) = self.authority
            && owner == *s.public().as_bytes()
        {
            let issuer = issuer.context("Chybí klíč správy.")?;
            ensure!(*issuer.public().as_bytes() == key);
            sig.extend(issuer.sign(bytes).to_bytes());
        }
        Ok(sig)
    }
    pub(super) fn verify_control(
        &self,
        id: EndpointId,
        bytes: &[u8],
        sig: &[u8],
        fp: Hash,
    ) -> Result<()> {
        let sig = if let Some((owner, key)) = self.authority
            && owner == *id.as_bytes()
        {
            ensure!(sig.len() == hybrid::LEN + 64);
            EndpointId::from_bytes(&key)?.verify(
                bytes,
                &iroh::Signature::from_bytes(sig[hybrid::LEN..].try_into()?),
            )?;
            &sig[..hybrid::LEN]
        } else {
            sig
        };
        hybrid::verify_binding(id, bytes, sig, fp)?;
        hybrid::verify(id, bytes, sig)
    }
}
// No private moderation notes, credentials, or personal records.
pub(in crate::net) fn portable(b: &Board) -> Result<Vec<u8>> {
    let rows = b
        .rows
        .values()
        .filter(|r| r.personal().is_none())
        .map(Arc::as_ref)
        .collect::<Vec<_>>();
    let mut bytes = postcard::to_allocvec(&rows)?;
    b.append_orders(&mut bytes)?;
    Ok(bytes)
}
pub(in crate::net) fn stage(
    t: &Ticket,
    s: &hybrid::Signer,
    issuer: &iroh::SecretKey,
    old: Option<&Board>,
    retain: bool,
    members: &membership::Register,
) -> Result<Board> {
    let mut board = validate(t, &[])?;
    let mut policy = old.and_then(Board::policy).cloned().unwrap_or_default();
    if !retain {
        policy = Policy::default();
        policy.roles[0].rights |= moderation::RECOMMEND;
    }
    policy.members.retain(|p, _| {
        members
            .entries
            .get(p)
            .is_some_and(|m| !m.revoked && !m.devices.is_empty())
    });
    let value = if let Some(b) = old {
        b.checkpoint(policy, None)?
    } else {
        Value::Policy(policy)
    };
    board.issue_with(t, s, value, ZERO, Some(issuer))?;
    if retain && let Some(b) = old {
        for (k, r) in &b.rows {
            if !matches!(k, Slot::Policy | Slot::Profile(_)) {
                board.issue_with(t, s, r.body.value.clone(), ZERO, Some(issuer))?;
            }
        }
    }
    if succession::storage() {
        let path = location(t)?;
        let mut store = Store {
            view: Default::default(),
            file: Some(path),
            dirty: false,
            retry: None,
            private_profiles: None,
            issuer: None,
            council: None,
        };
        store.commit(board.clone())?;
        ensure!(!store.view.journal_failed, "Nepodařilo se uložit pravidla.");
    }
    Ok(board)
}

// Only administrative records cross the witness boundary.
impl Board {
    pub(in crate::net) fn council_bytes(&self) -> Result<Vec<u8>> {
        let rows = self
            .rows
            .iter()
            .filter(|(k, _)| matches!(k, Slot::Policy | Slot::Capacity))
            .map(|(_, r)| r.as_ref())
            .collect::<Vec<_>>();
        let mut bytes = postcard::to_allocvec(&rows)?;
        self.append_orders(&mut bytes)?;
        Ok(bytes)
    }
    pub(in crate::net) fn authorize_change(
        &self,
        to: &Self,
        r: &membership::Register,
        device: Hash,
        fresh: bool,
    ) -> Result<()> {
        ensure!(self.owner().is_some() && self.owner() == to.owner() && self.scope == to.scope);
        let mut changed = 0;
        for k in [Slot::Policy, Slot::Capacity] {
            if self.id(k) != to.id(k) {
                let row = &to.rows.get(&k).context("Chybí změna.")?.body;
                ensure!(
                    row.previous == self.id(k)
                        && row.revision == self.rows.get(&k).map_or(1, |v| v.body.revision + 1)
                );
                ensure!(r.allows(row.author, device));
                changed += 1;
            }
        }
        let policy = self.id(Slot::Policy) != to.id(Slot::Policy);
        if !policy {
            ensure!(self.signed_orders().all(|s| to.order(s.order.id).is_some()));
        }
        for item in to.signed_orders() {
            let o = &item.order;
            if self.order(o.id).is_some() {
                continue;
            }
            ensure!(!policy && r.allows(o.actor, device));
            if fresh {
                let now = archive::now();
                ensure!(
                    o.at.abs_diff(now) <= 30_000 && o.at <= now + 2000,
                    "Neplatný čas příkazu."
                );
                ensure!(
                    !self.blocked(o.actor, moderation::BAN | moderation::KICK),
                    "Zablokovaný moderátor."
                );
            }
            ensure!(self.allows_action(o.actor, o.target, o.action));
            if let moderation::Action::Lift(prior) = o.action {
                ensure!(self.order(prior).is_some());
            }
            changed += 1;
        }
        ensure!(changed == 1, "Očekávána jediná změna správy.");
        Ok(())
    }
}
impl Store {
    pub(in crate::net) fn reconcile(&mut self, t: &Ticket, g: &membership::Grant) -> Result<bool> {
        let Some(guard) = &self.council else {
            return Ok(false);
        };
        let current = digest(&self.view.council_bytes()?);
        let Some((bytes, ledger)) = guard.rules(g, current, self.view.inherited.id())? else {
            return Ok(false);
        };
        let mut b = validate(t, &bytes)?;
        ensure!(b.owner() == t.ruler().map(|x| x.0) && b.council_bytes()? == bytes);
        b.inherited = ledger;
        b.local_key = self.view.local_key;
        b.audit = self.view.audit.clone();
        for (k, v) in &self.view.rows {
            if !matches!(k, Slot::Policy | Slot::Capacity) {
                let _ = b.take(t, v.clone());
            }
        }
        self.commit(b)?;
        Ok(true)
    }
    pub(super) fn ratify(&self, next: &Board) -> Result<()> {
        if let Some(q) = &self.council {
            let before = self.view.council_bytes()?;
            let after = next.council_bytes()?;
            if before != after {
                q.publish_rules(digest(&before), after)?;
            }
        }
        Ok(())
    }
}
