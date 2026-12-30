use super::*;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
use transport::{Pool, run};
const STOP: &str = "Platnost nezávislého ověření vypršela. Přenosy byly ukončeny.";
fn power() -> u64 {
    unsafe extern "C" {
        fn wr_witness_power_generation() -> u64;
    }
    // SAFETY: reads an atomic counter in the Win32 power handler.
    unsafe { wr_witness_power_generation() }
}
#[derive(Clone, Copy)]
struct Stamp {
    start: Instant,
    utc: u64,
    power: u64,
}
impl Stamp {
    fn now() -> Self {
        Self {
            start: Instant::now(),
            utc: archive::now(),
            power: power(),
        }
    }
    fn valid(self) -> bool {
        let elapsed = self.start.elapsed();
        self.power == power()
            && elapsed < LIFE
            && archive::now()
                .checked_sub(self.utc)
                .is_some_and(|d| d < 15000 && d.abs_diff(elapsed.as_millis() as u64) < 1000)
    }
}
pub(super) async fn active(pool: &Pool, t: &Ticket, session: Hash) -> Result<(Head, u64, usize)> {
    let (h, r, _, count) = pool.status(session).await?;
    ensure!(
        h.live(t),
        "Ověřovatelé nepotvrdili aktivní generaci. Zkontroluj certifikát a dokonči případnou obnovu."
    );
    ensure!(
        t.guardians().is_some(),
        "Nejdřív proveď přechod na ochranu zákazů v2."
    );
    pool.verify_trail(t)?;
    Ok((h, r, count))
}
pub(in crate::net) fn confirm(t: &Ticket) -> Result<()> {
    let Some(g) = t.witnesses() else {
        return Ok(());
    };
    run(async {
        let pool = Pool::new(g).await?;
        if t.guardians().is_some() {
            active(&pool, t, rand::random()).await?;
        } else {
            // A migrated v1 head may be pinned as the recovery base only.
            // Sessions and normal writes still require a v2 activation.
            ensure!(pool.status(rand::random()).await?.0.live(t));
        }
        Ok(())
    })
}
pub(in crate::net) fn register_parent(
    t: &Ticket,
    previous: &membership::Grant,
    grant: &membership::Grant,
) -> Result<Hash> {
    let group = t.witnesses().context("Chybí ověřovatelé.")?;
    run(async {
        let pool = Pool::new(group.clone()).await?;
        let (head, ..) = active(&pool, t, rand::random()).await?;
        ensure!(head.grant == hash(&previous.id()), "Registr se změnil.");
        let (rules, ledger) = pool.rules(previous.id(), head).await?;
        let mut old = previous.clone();
        old.key.fill(0);
        let mut next = grant.clone();
        next.key.fill(0);
        let state = State {
            head,
            code: t.code()?,
            grant: Some(old),
            rules,
            successor: None,
            bundle: Bundle {
                ledger,
                ..Default::default()
            },
            target: None,
        };
        state
            .transition(&group, &Change::Register(next), true)
            .context("Zkontroluj aktuální členství, role a zákazy.")?;
        Ok(head.tip)
    })
}
#[cfg(test)]
pub(in crate::net) fn tip(t: &Ticket) -> Result<Hash> {
    let group = t.witnesses().context("Chybí ověřovatelé.")?;
    run(async {
        Ok(active(&Pool::new(group).await?, t, rand::random())
            .await?
            .0
            .tip)
    })
}
pub(in crate::net) fn register(
    t: &Ticket,
    grant: &membership::Grant,
    owner: Option<(SecretKey, Hash)>,
) -> Result<bool> {
    let Some(group) = t.witnesses() else {
        return Ok(true);
    };
    run(async {
        let pool = Pool::new(group).await?;
        let (h, r, _) = active(&pool, t, rand::random()).await?;
        if h.grant != hash(&grant.id()) {
            ensure!(
                owner.is_some() && h.grant == hash(&grant.state.previous),
                "Členství není potvrzené kvórem."
            );
            let (key, parent) = owner.as_ref().unwrap();
            // A concurrent decision such as a ban supersedes a staged
            // approval. Never silently re-propose it against another tip.
            if *parent != h.tip {
                return Ok(false);
            }
            let mut redacted = grant.clone();
            redacted.key.fill(0);
            pool.propose(h, r, Change::Register(redacted), key)
                .await
                .context(UNAVAILABLE)?;
        }
        Ok(true)
    })
}
pub(in crate::net) fn preflight(base: &Ticket, t: &Ticket, issuer: &SecretKey) -> Result<()> {
    let group = t.witnesses().context("Chybí ověřovatelé.")?;
    run(async {
        if base.witnesses().as_ref() != Some(&group) {
            let pool = Pool::new(group.clone()).await?;
            let (h, ..) = pool.status(rand::random()).await?;
            ensure!(
                h == Head::initial(base),
                "Uzly nevycházejí ze stejného certifikátu."
            );
            if base.witnesses().is_some() && pool.transfer(base, t, issuer).await.is_ok() {
                return Ok(());
            }
        }
        if let Some(old) = base.witnesses() {
            let different = old != group;
            let pool = Pool::new(old).await?;
            if different && pool.transfer(base, t, issuer).await.is_ok() {
                return Ok(());
            }
            let (h, r, ..) = pool.status(rand::random()).await?;
            h.check_transfer(base, t)?;
            if h.live(base) {
                pool.verify_trail(base)?;
                pool.inspect(t, issuer, h, r).await?;
            }
            ensure!(
                h.live(base)
                    || h.phase == Phase::Frozen(t.control_scope())
                    || h.phase == Phase::Sealed(t.control_scope()),
                "Probíhá jiná obnova správy."
            );
        }
        Ok(())
    })
}
pub(in crate::net) fn activate(
    base: &Ticket,
    t: &Ticket,
    ready: bool,
    bootstrap: Option<RestrictionLedger>,
) -> Result<()> {
    let group = t.witnesses().context("Chybí ověřovatelé.")?;
    let (mut grant, seed) = membership::Book::local(t)?;
    let seed = seed.context("Chybí klíč nové správy.")?;
    ensure!(*SecretKey::from_bytes(&seed).public().as_bytes() == t.ruler().unwrap().2);
    let proposer = SecretKey::from_bytes(&seed);
    grant.key.fill(0);
    let (already, transfer) = run(async {
        let pool = Pool::new(group.clone()).await?;
        let (first, ..) = pool.status(rand::random()).await?;
        if first.live(t) {
            pool.verify_trail(t)?;
            ensure!(first.grant == hash(&grant.id()));
            return Ok((true, None));
        }
        let Some(old) = base.witnesses() else {
            return Ok((false, None));
        };
        if old != group {
            ensure!(first == Head::initial(base), "Neplatná výchozí generace.");
        }
        // After a certified seal, any complete matching copy suffices. No
        // live read quorum of the retired group is required to resume.
        if let Ok(p) = pool.transfer(base, t, &proposer).await {
            if old != group {
                pool.deliver(&p).await?;
            }
            return Ok((false, Some(p)));
        }
        let current = Pool::new(old.clone()).await?;
        let package = if let Ok(p) = current.transfer(base, t, &proposer).await {
            p
        } else {
            let (mut h, r, ..) = current.status(rand::random()).await?;
            if h.live(base) {
                h.check_transfer(base, t)?;
                current.verify_trail(base)?;
                // Resuming a pending operation may happen long after preflight.
                // Recheck eligibility and use the post-expiration ballot.
                current.inspect(t, &proposer, h, r).await?;
                let (latest, round, ..) = current.status(rand::random()).await?;
                ensure!(
                    latest.live(base),
                    "Obnova již probíhá. Opakuj načtení stavu."
                );
                latest.check_transfer(base, t)?;
                current
                    .propose(latest, round, Change::Freeze(t.code()?), &proposer)
                    .await
                    .context("Zmrazení nebylo potvrzeno.")?;
                h = current.status(rand::random()).await?.0;
            }
            if h.phase == Phase::Frozen(t.control_scope()) {
                tokio::time::sleep(WAIT + Duration::from_millis(250)).await;
                let (h, r, ..) = current.status(rand::random()).await?;
                if h.phase == Phase::Frozen(t.control_scope()) {
                    let manifest = current.manifest(h).await?;
                    current
                        .propose(h, r, Change::Seal(manifest), &proposer)
                        .await
                        .context("Čekám na potvrzení úplného snímku.")?;
                }
            }
            current.transfer(base, t, &proposer).await?
        };
        if old != group {
            pool.deliver(&package).await?;
        }
        Ok((false, Some(package)))
    })?;
    if already {
        return Ok(());
    }
    let (bundle, seal) = if let Some(p) = transfer {
        if !ready {
            let signer = identity::existing_profile()?;
            let staged = membership::Book::stage(
                t,
                &signer,
                seed,
                grant.state.writer,
                None,
                false,
                base.ruler().unwrap().0,
                &BTreeSet::new(),
                Some(&p.bundle.ledger),
            )?;
            custom::stage(t, &signer, &proposer, None, false, &staged.current()?.state)?;
            grant = staged.current()?.clone();
            grant.key.fill(0);
            succession::mark_pending(base, t, true, None)?;
        }
        (p.bundle, Some(p.seal))
    } else {
        (
            Bundle {
                ledger: bootstrap.context("Chybí úvodní registr omezení.")?,
                trail: Default::default(),
            },
            None,
        )
    };
    let initial = Initial {
        bundle,
        grant,
        code: t.code()?,
        rules: custom::offline_board(t)?.council_bytes()?,
    };
    run(async {
        let pool = Pool::new(group).await?;
        let (h, r, _, _) = pool.status(rand::random()).await?;
        pool.propose(h, r, Change::Start(initial, seal), &proposer)
            .await
            .context("Čekám na potvrzení nové správy.")?;
        active(&pool, t, rand::random()).await?;
        Ok(())
    })
}

struct Inner {
    ticket: Arc<Ticket>,
    group: Group,
    session: Hash,
    device: SecretKey,
    lease: Mutex<(Stamp, Head, usize)>,
    stopped: AtomicBool,
    installed: Mutex<Option<Hash>>,
    expiry: Mutex<Option<(Hash, RestrictionLedger)>>,
}
#[derive(Clone)]
pub(in crate::net) struct Guard(Arc<Inner>);
impl Guard {
    pub fn start(
        t: Arc<Ticket>,
        ep: &Endpoint,
        profile: Hash,
        device: SecretKey,
    ) -> Result<Option<Self>> {
        let Some(group) = t.witnesses() else {
            return Ok(None);
        };
        let session = hash(&(
            PROTOCOL,
            archive::scope(&t),
            t.control_scope(),
            group.id(),
            profile,
            device.public(),
            ep.id(),
            rand::random::<Hash>(),
        ));
        let start = Stamp::now();
        let (h, _, n) = run(async { active(&Pool::new(group.clone()).await?, &t, session).await })?;
        ensure!(start.valid(), STOP);
        let inner = Arc::new(Inner {
            ticket: t,
            group,
            session,
            device,
            lease: Mutex::new((start, h, n)),
            stopped: AtomicBool::new(false),
            installed: Mutex::new(None),
            expiry: Mutex::new(None),
        });
        let weak = Arc::downgrade(&inner);
        let endpoint = ep.clone();
        let reactor = tokio::runtime::Handle::current();
        std::thread::Builder::new()
            .name("witness expiry".into())
            .spawn(move || {
                while let Some(q) = weak.upgrade() {
                    if q.stopped.load(Ordering::Acquire) || !q.lease.lock().unwrap().0.valid() {
                        q.stopped.store(true, Ordering::Release);
                        reactor.spawn(async move {
                            endpoint.close().await;
                        });
                        break;
                    }
                    drop(q);
                    std::thread::sleep(Duration::from_millis(80));
                }
            })?;
        let weak = Arc::downgrade(&inner);
        std::thread::Builder::new()
            .name("witness renewal".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(REFRESH);
                    let Some(q) = weak.upgrade() else { break };
                    if q.stopped.load(Ordering::Acquire) {
                        break;
                    }
                    let sent = Stamp::now();
                    let Ok((head, _, _, count)) = run(async {
                        let pool = Pool::new(q.group.clone()).await?;
                        let status = pool.status(q.session).await?;
                        let (head, r, ..) = status;
                        let due = q
                            .expiry
                            .lock()
                            .unwrap()
                            .as_ref()
                            .filter(|(id, _)| *id == head.ledger)
                            .map(|(_, l)| l.due(archive::now()))
                            .unwrap_or_default();
                        if !due.is_empty()
                            && head.live(&q.ticket)
                            && sent.valid()
                            && !q.stopped.load(Ordering::Acquire)
                        {
                            // A late or malicious clock can only request a vote. The
                            // witnesses independently enforce the original deadline.
                            let op = Change::Expire(due, *q.device.public().as_bytes());
                            if pool.propose(head, r, op, &q.device).await.is_ok() {
                                return pool.status(q.session).await;
                            }
                        }
                        Ok(status)
                    }) else {
                        continue;
                    };
                    if head.trail != q.lease.lock().unwrap().1.trail {
                        q.stopped.store(true, Ordering::Release);
                        break;
                    }
                    let mut lease = q.lease.lock().unwrap();
                    if !head.live(&q.ticket) || !lease.0.valid() || !sent.valid() {
                        q.stopped.store(true, Ordering::Release);
                        break;
                    }
                    if head.height < lease.1.height {
                        continue;
                    }
                    if q.installed
                        .lock()
                        .unwrap()
                        .is_some_and(|id| hash(&id) != head.grant)
                    {
                        continue;
                    }
                    *lease = (sent, head, count);
                }
            })?;
        Ok(Some(Self(inner)))
    }
    pub fn stop(&self) {
        self.0.stopped.store(true, Ordering::Release);
    }
    pub fn check(&self) -> Result<Instant> {
        let l = self.0.lease.lock().unwrap();
        ensure!(!self.0.stopped.load(Ordering::Acquire) && l.0.valid(), STOP);
        Ok(l.0.start + LIFE)
    }
    pub fn recent(&self) -> Vec<String> {
        let h = self.0.lease.lock().unwrap().1;
        h.recent
            .iter()
            .enumerate()
            .filter_map(|(i, (kind, id))| {
                let label = match kind {
                    1 => "Aktivace",
                    2 => "Zmrazení",
                    3 => "Ukončení generace",
                    4 => "Členství",
                    5 => "Pravidla nebo moderování",
                    6 => "Souhlas se změnou ochrany",
                    7 => "Potvrzené vypršení omezení",
                    _ => return None,
                };
                Some(format!(
                    "{} · {} · {}",
                    h.height.saturating_sub(i as u64),
                    label,
                    identity::short(id)
                ))
            })
            .collect()
    }
    pub fn info(&self) -> (usize, u64, u64) {
        let l = self.0.lease.lock().unwrap();
        (
            l.2,
            l.1.height,
            LIFE.saturating_sub(l.0.start.elapsed()).as_secs(),
        )
    }
    fn refresh(&self) -> Result<Head> {
        self.check()?;
        let sent = Stamp::now();
        let (h, _, n) = run(async {
            active(
                &Pool::new(self.0.group.clone()).await?,
                &self.0.ticket,
                self.0.session,
            )
            .await
        })?;
        let mut lease = self.0.lease.lock().unwrap();
        ensure!(
            lease.0.valid()
                && sent.valid()
                && h.height >= lease.1.height
                && !self.0.stopped.load(Ordering::Acquire),
            STOP
        );
        *lease = (sent, h, n);
        Ok(h)
    }
    pub fn rules(
        &self,
        grant: &membership::Grant,
        local: Hash,
        protected: Hash,
    ) -> Result<Option<(Vec<u8>, RestrictionLedger)>> {
        self.check()?;
        let mut h = self.0.lease.lock().unwrap().1;
        if h.grant != hash(&grant.id()) {
            h = self.refresh()?;
        }
        ensure!(
            h.grant == hash(&grant.id()),
            "Členství bylo odvoláno nebo změněno."
        );
        *self.0.installed.lock().unwrap() = Some(grant.id());
        if local == h.rules && protected == h.ledger {
            return Ok(None);
        }
        let bytes = run(async {
            Pool::new(self.0.group.clone())
                .await?
                .rules(grant.id(), h)
                .await
        })?;
        self.check()?;
        bytes.1.check(&self.0.ticket)?;
        bytes.1.validate_register(&grant.state, false)?;
        *self.0.expiry.lock().unwrap() = Some((h.ledger, bytes.1.clone()));
        Ok(Some(bytes))
    }
    pub fn publish_rules(&self, prev: Hash, bytes: Vec<u8>) -> Result<()> {
        self.check()?;
        run(async {
            let pool = Pool::new(self.0.group.clone()).await?;
            let (h, r, _) = active(&pool, &self.0.ticket, self.0.session).await?;
            ensure!(
                h.rules == prev
                    && self
                        .0
                        .installed
                        .lock()
                        .unwrap()
                        .is_some_and(|id| hash(&id) == h.grant),
                "Pravidla nebo členství se změnily."
            );
            let sig = self
                .0
                .device
                .sign(&rule_message(h, &bytes))
                .to_bytes()
                .to_vec();
            pool.propose(
                h,
                r,
                Change::Rules(bytes, *self.0.device.public().as_bytes(), sig),
                &self.0.device,
            )
            .await
            .context(UNAVAILABLE)?;
            Ok(())
        })?;
        self.refresh()?;
        Ok(())
    }
}

#[test]
fn witnesses_delayed_response_does_not_restart_expiry() {
    let sent = Stamp::now();
    assert!(sent.valid());
    assert!(
        !Stamp {
            start: sent.start - LIFE,
            ..sent
        }
        .valid()
    );
    assert!(
        !Stamp {
            power: sent.power + 1,
            ..sent
        }
        .valid()
    );
    assert!(
        !Stamp {
            utc: sent.utc - 3000,
            ..sent
        }
        .valid()
    );
}
