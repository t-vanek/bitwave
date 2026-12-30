use super::*;

use super::{consensus::*, service::Server, transport::Pool};
use std::sync::Mutex;
use succession::tests::{distributed, setup};

struct Cluster {
    group: Group,
    nodes: Vec<Arc<Mutex<Server>>>,
    rt: tokio::runtime::Runtime,
}
impl Cluster {
    fn new(base: &Ticket) -> Result<Self> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let (group, nodes) = rt.block_on(async {
            let mut endpoints = vec![];
            let mut peers = vec![];
            for _ in 0..4 {
                let key = SecretKey::from_bytes(&rand::random());
                let ep = security::endpoint(presets::Minimal)
                    .secret_key(key.clone())
                    .bind_addr("127.0.0.1:0")?
                    .alpns(vec![PROTOCOL.to_vec()])
                    .bind()
                    .await?;
                let addr = ep
                    .bound_sockets()
                    .into_iter()
                    .find(|a| a.is_ipv4())
                    .unwrap();
                peers.push(Peer {
                    addr,
                    key: *key.public().as_bytes(),
                });
                endpoints.push((ep, key));
            }
            peers.sort_by_key(|p| p.key);
            let group = Group(peers.try_into().unwrap());
            let mut nodes = vec![];
            for (ep, key) in endpoints {
                let node = Arc::new(Mutex::new(Server::test(
                    key,
                    group.clone(),
                    Replica::new(base)?,
                )));
                tokio::spawn(service::serve(ep, node.clone()));
                nodes.push(node);
            }
            Ok::<_, anyhow::Error>((group, nodes))
        })?;
        Ok(Self { group, nodes, rt })
    }
    fn offline(&self, n: usize) {
        for (i, node) in self.nodes.iter().enumerate() {
            node.lock().unwrap().failed = i < n;
        }
    }
    fn propose(&self, op: Change, key: &SecretKey) -> Result<()> {
        self.rt.block_on(async {
            let pool = Pool::new(self.group.clone()).await?;
            let (h, r, ..) = pool.status(rand::random()).await?;
            pool.propose(h, r, op, key).await?;
            Ok(())
        })
    }
}
#[test]
fn witnesses_quorum_partition_pending_restart_rules_and_recovery() -> Result<()> {
    let (_fixture, _, base, keys) = setup(3)?;
    let c = Cluster::new(&base)?;
    let (plan, next, replacements) = distributed(&base, c.group.description(), &keys)?;
    succession::verify(&next)?;
    c.offline(2);
    assert!(plan.finish().is_err());
    assert!(!succession::pending(&base.code()?));
    assert!(confirm(&next).is_err());
    c.offline(1);
    let code = plan.finish()?;
    // Repeat the last step after a crash between Start and pin cleanup.
    succession::stage_pending(&base, &next)?;
    let mut stale = parse_ticket(&base.code()?)?;
    assert!(succession::resume(&mut stale).is_err());
    assert_eq!(succession::complete_pending(&base.code()?)?, code);
    assert_eq!(parse_ticket(&code)?.era(), next.era());
    assert!(!succession::pending(&code));
    confirm(&next)?;
    c.offline(0);
    let mut archive = archive::Archive::new(&next);
    archive.use_profile()?;
    let mut book = membership::Book::open(&next, &archive, None, true)?.unwrap();
    let mut board = custom::Store::open(&next, None, archive.custom_signer(), true)?;
    board.issuer = book.signing_device();
    let ep =
        c.rt.block_on(async { security::endpoint(presets::Minimal).bind().await })?;
    let guard = {
        let _entered = c.rt.enter();
        Guard::start(
            Arc::new(parse_ticket(&code)?),
            &ep,
            archive.public(),
            archive.administrative_device(),
        )?
        .unwrap()
    };
    board.council = Some(guard.clone());
    board.reconcile(&next, book.current()?)?;
    let target = *SecretKey::from_bytes(&rand::random()).public().as_bytes();
    let old = book.current()?.clone();
    let cmd = membership::Command {
        scope: next.control_scope(),
        base: old.id(),
        profile: target,
        action: membership::Action::Approve {
            request: rand::random(),
            device: rand::random(),
        },
    };
    let path = membership::location(&next)?;
    let old_disk = fs::read(&path)?;
    let previous = client::tip(&next)?;
    book.edit(&next, &archive, &cmd)?;
    let approved = book.current()?.id();
    fs::write(&path, old_disk)?;
    fs::write(
        path.with_extension("register-pending"),
        history::protect(&bytes(&(previous, book.current()?))?, true)?,
    )?;
    book = membership::Book::open(&next, &archive, None, true)?.unwrap();
    assert_eq!(approved, book.current()?.id());
    assert!(!path.with_extension("register-pending").exists());
    assert!(client::register(&next, &old, None).is_err());
    board.reconcile(&next, book.current()?)?;
    let mut delayed = custom::Store::open(&next, None, archive.custom_signer(), true)?;
    delayed.council = Some(guard.clone());
    delayed.reconcile(&next, book.current()?)?;
    let edit = board.view.edit(
        archive.public(),
        custom::Value::Policy(custom::Policy::default()),
    );
    board.edit(&next, archive.custom_signer(), edit)?;
    let ban = custom::moderation::Command {
        scope: board.view.scope,
        policy: board.view.id(custom::Slot::Policy),
        target,
        action: custom::moderation::Action::Ban,
        duration: 60000,
        reason: "test".into(),
        note: "soukromá".into(),
    };
    board.issue_order(archive.custom_signer(), &ban)?;
    assert!(board.view.blocked(target, custom::moderation::BAN));
    assert!(delayed.reconcile(&next, book.current()?)?);
    assert!(delayed.view.blocked(target, custom::moderation::BAN));
    let rejected_after_expiry = content::pending_records(&guard)?;
    let others = Cluster::new(&next)?;
    // Recovery must pick up the committed ban even when local policy was lost.
    custom::forget(&next)?;
    let (recovery, future, later_keys) =
        distributed(&next, others.group.description(), &replacements)?;
    let (_, loser, _) = distributed(&next, c.group.description(), &replacements[..2])?;
    succession::verify(&loser)?;
    assert!(
        others
            .propose(
                Change::Start(
                    Initial {
                        bundle: Default::default(),
                        code: future.code()?,
                        grant: book.current()?.clone(),
                        rules: vec![]
                    },
                    None
                ),
                &recovery.test_issuer()
            )
            .is_err()
    );
    succession::verify(&future)?;
    others.offline(2);
    assert!(recovery.finish().is_err());
    assert!(!succession::pending(&next.code()?));
    confirm(&next)?;
    others.offline(0);
    c.propose(Change::Freeze(future.code()?), &recovery.test_issuer())?;
    assert!(confirm(&next).is_err());
    assert!(
        c.propose(
            Change::Seal(
                c.nodes
                    .iter()
                    .find_map(|n| n.lock().unwrap().replica.state.manifest().ok())
                    .unwrap()
            ),
            &recovery.test_issuer()
        )
        .is_err()
    );
    assert!(client::register(&next, book.current()?, None).is_err());
    assert!(board.issue_order(archive.custom_signer(), &ban).is_err());
    let recovered = recovery.finish()?;
    // Reconstruct arbitrary Start requests directly, bypassing the wizard.
    let start = others
        .nodes
        .iter()
        .find_map(|n| {
            n.lock()
                .unwrap()
                .replica
                .chain
                .first()
                .map(|(_, d)| d.value.clone())
        })
        .unwrap();
    let Change::Start(initial, seal) = start else {
        unreachable!()
    };
    let raw = State::new(&next)?;
    let check =
        |i: Initial, s: Option<Seal>| raw.transition(&others.group, &Change::Start(i, s), false);
    check(initial.clone(), seal.clone())?;
    for mode in 0..6 {
        let mut i = initial.clone();
        let mut s = seal.clone();
        let ledger = &mut i.bundle.ledger;
        match mode {
            0 => ledger.orders.clear(),
            1 => ledger.orders.values_mut().next().unwrap().1.until -= 1,
            2 => ledger.orders.values_mut().next().unwrap().1.target = rand::random(),
            3 => {
                ledger.orders.values_mut().next().unwrap().1.action =
                    custom::moderation::Action::Chat
            }
            4 => i.bundle.trail = Trail::default(),
            _ => s.as_mut().unwrap().manifest.target = rand::random(),
        }
        assert!(check(i, s).is_err());
    }
    let old = c
        .nodes
        .iter()
        .find_map(|n| {
            let s = n.lock().unwrap();
            s.replica.seal.as_ref().map(|_| s.replica.state.clone())
        })
        .unwrap();
    assert!(old.bundle.ledger.denies(target));
    let mut bad = old.bundle.ledger.clone();
    bad.orders.values_mut().next().unwrap().1.target = future.ruler().unwrap().0;
    assert!(bad.check(&future).is_err());
    let mut invalid = old.bundle.ledger.clone();
    let ids = invalid.orders.keys().copied().collect::<Vec<_>>();
    assert!(invalid.expire(&ids, true).is_err());
    assert_eq!(parse_ticket(&recovered)?.era(), future.era());
    assert!(guard.check().is_err());
    rejected_after_expiry();
    assert!(confirm(&next).is_err());
    confirm(&future)?;
    // Simulate the other device after a competing recovery won. It cannot
    // abandon its pending journal on a stale or unconfirmed certificate.
    succession::stage_pending(&next, &loser)?;
    assert!(succession::accept(&loser.code()?).is_err());
    assert!(succession::accept(&next.code()?).is_err());
    others.offline(2);
    assert!(succession::accept(&recovered).is_err());
    assert!(succession::pending(&recovered));
    others.offline(0);
    assert_eq!(succession::accept(&recovered)?, recovered);
    assert!(!succession::pending(&recovered));
    // A lost Start acknowledgement can also be followed by a newer
    // successful recovery descending from the staged authority itself.
    succession::stage_pending(&base, &next)?;
    assert_eq!(succession::accept(&recovered)?, recovered);
    assert!(!succession::pending(&recovered));
    assert!(
        approval::List::load(&recovered)?
            .rows()
            .iter()
            .any(|r| r.contains(&identity::fingerprint(&target)))
    );
    assert_eq!(
        membership::Book::local(&future)?
            .0
            .state
            .entries
            .values()
            .filter(|m| !m.revoked)
            .count(),
        1
    );
    let (again, after, _) = distributed(&future, others.group.description(), &later_keys[..2])?;
    // Move only the test witnesses' wait origin back, keeping live clocks intact.
    others.propose(Change::Freeze(after.code()?), &again.test_issuer())?;
    for n in &others.nodes {
        n.lock().unwrap().since = Instant::now() - WAIT;
    }
    let m = others
        .nodes
        .iter()
        .find_map(|n| n.lock().unwrap().replica.state.manifest().ok())
        .unwrap();
    others.propose(Change::Seal(m), &again.test_issuer())?;
    let new_code = again.finish()?;
    confirm(&after)?;
    assert_eq!(approval::List::load(&new_code)?.rows().len(), 1);
    Ok(())
}
#[test]
fn witnesses_distinct_votes_challenge_and_old_protocol() -> Result<()> {
    let (_fixture, _, base, keys) = setup(3)?;
    let c = Cluster::new(&base)?;
    let (bad, t, _) = distributed(&base, c.group.description(), &keys[..2])?;
    assert!(succession::verify(&t).is_err() && bad.finish().is_err());
    let (plan, t, _) = distributed(&base, c.group.description(), &keys)?;
    plan.finish()?;
    assert!(Group::parse(&c.group.description().lines().next().unwrap().repeat(4)).is_err());
    let s = c.nodes[0].lock().unwrap();
    let nonce = rand::random();
    let reply = s.replica.status(&s.key, nonce, c.group.id())?;
    let k = *s.key.public().as_bytes();
    assert!(status(&c.group, &k, nonce, &reply).is_some());
    assert!(status(&c.group, &k, rand::random(), &reply).is_none());
    let d = &s.replica.chain[0].1;
    let (k, v) = d.proof.votes.first_key_value().unwrap();
    let repeated = (0..4).map(|_| (*k, Reply::Vote(v.clone()))).collect();
    assert!(votes(&c.group, d.proof.ballot, true, repeated).is_err());
    let mut old = parse_ticket(&base.code()?)?;
    succession::resume(&mut old)?;
    assert_eq!(old.era(), t.era());
    Ok(())
}

#[test]
fn witnesses_split_commit_view_change_and_catchup() -> Result<()> {
    let (_f, _, base, keys) = setup(3)?;
    let c = Cluster::new(&base)?;
    let (plan, next, _) = distributed(&base, c.group.description(), &keys)?;
    plan.finish()?;
    let mut rs = (0..4)
        .map(|_| Replica::new(&base))
        .collect::<Result<Vec<_>>>()?;
    let voters = c
        .nodes
        .iter()
        .map(|n| n.lock().unwrap().key.clone())
        .collect::<Vec<_>>();
    let g = c.group.clone();
    let op = c.nodes[0].lock().unwrap().replica.chain[0].1.value.clone();
    let h = rs[0].state.head;
    let proposer = plan.test_issuer();
    let mut b = Ballot {
        parent: h.tip,
        tip: receipts::tip(h.tip, g.id(), &op)?,
        group: g.id(),
        round: 1,
    };
    let request = |v: Ballot, val: Change| {
        Request::Promise(
            g.clone(),
            v,
            val,
            proposer
                .sign(&hash(&(PROTOCOL, b"proposal", v)))
                .to_bytes()
                .to_vec(),
            vec![],
        )
    };
    let ask = |rs: &mut [Replica], indices: &[usize], req: Request| -> Result<Vec<(Hash, Reply)>> {
        let mut out = vec![];
        for &i in indices {
            let s = &voters[i];
            let reply = rs[i].handle(s, req.clone(), true, |_| Ok(()))?;
            out.push((*s.public().as_bytes(), reply));
        }
        Ok(out)
    };
    let replies = ask(&mut rs, &[0, 1, 2], request(b, op.clone()))?;
    let reports = choose(&g, &mut b, &mut op.clone(), replies)?;
    let prep = Request::Prepare(g.clone(), b, op.clone(), reports);
    let replies = ask(&mut rs, &[0, 1, 2], prep)?;
    let proof = votes(&g, b, false, replies)?;
    let commit = Request::Commit(
        g.clone(),
        Prepared {
            proof,
            value: op.clone(),
        },
    );
    let replies = ask(&mut rs, &[0, 1, 2], commit)?;
    let proof = votes(&g, b, true, replies)?;
    let published = Request::Publish(
        g.clone(),
        Decision {
            proof,
            value: op.clone(),
        },
    );
    // Only one node learns the final decision before partition.
    ask(&mut rs, &[0], published.clone())?;
    rs[1] = service::restart(&rs[1])?;
    let mut alternate = op.clone();
    if let Change::Start(initial, _) = &mut alternate {
        // A separate valid proof for the same transition would have a
        // different tip. An invalid replacement must fail even earlier.
        initial.grant.state.revision = 2;
    }
    b.round = 2;
    let invalid = Ballot {
        tip: receipts::tip(h.tip, g.id(), &alternate)?,
        ..b
    };
    assert!(ask(&mut rs, &[1], request(invalid, alternate.clone())).is_err());
    let replies = ask(&mut rs, &[1, 2, 3], request(b, op.clone()))?;
    let reports = choose(&g, &mut b, &mut alternate, replies)?;
    assert_eq!(hash(&op), hash(&alternate));
    assert!(
        ask(
            &mut rs,
            &[1],
            Request::Prepare(g.clone(), invalid, op.clone(), reports)
        )
        .is_err()
    );
    for r in &mut rs[1..] {
        r.handle(&voters[1], published.clone(), true, |_| Ok(()))?;
        assert!(r.state.head.live(&next));
    }
    // A compacted log needs two agreeing authenticated peers.
    let mut lagging = Server::test(voters[3].clone(), g, Replica::new(&base)?);
    let k = *voters[0].public().as_bytes();
    assert!(lagging.catch_up(k, k, rs[0].state.clone(), None).is_err());
    lagging.catch_up(k, *voters[1].public().as_bytes(), rs[0].state.clone(), None)?;
    assert!(lagging.replica.state.head.live(&next));
    Ok(())
}

#[test]
fn witnesses_mesh_admission_chat_and_partition_expiry() -> Result<()> {
    use succession::tests::{admit_and_chat, wait};
    let (_fixture, _, base, keys) = setup(3)?;
    let c = Cluster::new(&base)?;
    let (plan, _, _) = distributed(&base, c.group.description(), &keys)?;
    let code = plan.finish()?;
    let owner = Session::configured(
        "Vlastník".into(),
        Some(code.clone()),
        None,
        false,
        true,
        RoomOptions::Saved,
    );
    let Output::Invite(actual) = wait(&owner, |o| matches!(o, Output::Invite(_)))? else {
        unreachable!()
    };
    assert_eq!(actual, code);
    let _guest = admit_and_chat(&owner, code)?;
    let start = Instant::now();
    c.offline(2);
    wait(&owner, |o| matches!(o, Output::Failed(_)))?;
    assert!(start.elapsed() < LIFE + Duration::from_secs(3));
    Ok(())
}

#[test]
fn witnesses_competing_recoveries_share_one_freeze() -> Result<()> {
    let (_fixture, _, base, keys) = setup(3)?;
    let c = Cluster::new(&base)?;
    let (plan, t, roots) = distributed(&base, c.group.description(), &keys)?;
    plan.finish()?;
    let (first, a, _) = distributed(&t, c.group.description(), &roots[..2])?;
    let (second, b, _) = distributed(&t, c.group.description(), &roots[1..])?;
    succession::verify(&a)?;
    succession::verify(&b)?;
    let ak = first.test_issuer();
    let bk = second.test_issuer();
    let x = Change::Freeze(a.code()?);
    let y = Change::Freeze(b.code()?);
    c.rt.block_on(async {
        let pool = Pool::new(c.group.clone()).await?;
        let (head, round, ..) = pool.status(rand::random()).await?;
        let (u, v) = tokio::join!(
            pool.propose(head, round, x.clone(), &ak),
            pool.propose(head, round, y.clone(), &bk)
        );
        assert!(!(u.is_ok() && v.is_ok()));
        // The two proposers can split the first round. Retry with a fresh view.
        let (mut h, r, ..) = pool.status(rand::random()).await?;
        if h.live(&t) {
            let _ = pool.propose(h, r, x.clone(), &ak).await;
            h = pool.status(rand::random()).await?.0;
        }
        if h.phase == Phase::Frozen(a.control_scope()) {
            assert!(pool.propose(h, 0, y, &bk).await.is_err());
        } else {
            assert!(h.phase == Phase::Frozen(b.control_scope()));
            assert!(pool.propose(h, 0, x, &ak).await.is_err());
        }
        Ok(())
    })
}

#[test]
fn witnesses_guardian_files_registry_rules_rotation_and_replay() -> Result<()> {
    use custom::moderation::{Action, BAN, Command};
    use membership::Action as Member;
    let (_f, _, base, roots) = setup(3)?;
    let dir = tempfile::tempdir()?;
    let pass = "dlouhé testovací heslo";
    let paths = [0, 1, 2].map(|i| dir.path().join(i.to_string()));
    let mut contacts = Vec::new();
    for p in &paths {
        contacts.push(approval::create(&base.code()?, p, pass)?);
    }
    let mut archive = archive::Archive::new(&base);
    archive.use_profile()?;
    let signer = archive.custom_signer();
    let mut book = membership::Book::open(&base, &archive, None, true)?.unwrap();
    let target = *SecretKey::from_bytes(&rand::random()).public().as_bytes();
    let revoked = *SecretKey::from_bytes(&rand::random()).public().as_bytes();
    for action in [
        Member::Approve {
            request: rand::random(),
            device: rand::random(),
        },
        Member::Revoke,
    ] {
        let cmd = membership::Command {
            scope: base.control_scope(),
            base: book.current()?.id(),
            profile: revoked,
            action,
        };
        book.edit(&base, &archive, &cmd)?;
    }
    let mut board = custom::Store::open(&base, None, signer, true)?;
    board.issuer = book.signing_device();
    let cmd = Command {
        scope: board.view.scope,
        policy: board.view.id(custom::Slot::Policy),
        target,
        action: Action::Ban,
        duration: 600_000,
        reason: "test".into(),
        note: "soukromá".into(),
    };
    board.issue_order(signer, &cmd)?;
    let c = Cluster::new(&base)?;
    let (plan, t, _) = succession::tests::with_guardians(
        &base,
        c.group.description(),
        &roots,
        contacts.join("\n"),
    )?;
    let code = plan.finish()?;
    let mut archive = archive::Archive::new(&t);
    archive.use_profile()?;
    let mut book = membership::Book::open(&t, &archive, None, true)?.unwrap();
    let issuer = book.signing_device().unwrap();
    let mut board = custom::Store::open(&t, None, archive.custom_signer(), true)?;
    board.issuer = Some(issuer.clone());
    let ep =
        c.rt.block_on(async { security::endpoint(presets::Minimal).bind().await })?;
    let guard = {
        let _rt = c.rt.enter();
        Guard::start(
            Arc::new(parse_ticket(&code)?),
            &ep,
            archive.public(),
            archive.administrative_device(),
        )?
        .unwrap()
    };
    board.council = Some(guard.clone());
    board.reconcile(&t, book.current()?)?;
    assert!(board.view.blocked(target, BAN));
    let order = board
        .view
        .active(0)
        .find(|o| o.target == target)
        .unwrap()
        .clone();
    assert!(
        !board
            .view
            .allows_action(archive.public(), target, Action::Lift(order.id))
    );
    let cmd = membership::Command {
        scope: t.control_scope(),
        base: book.current()?.id(),
        profile: revoked,
        action: Member::Reopen,
    };
    assert!(book.edit(&t, &archive, &cmd).is_err());
    assert!(
        !membership::location(&t)?
            .with_extension("register-pending")
            .exists()
    );
    let denied = membership::Command {
        scope: t.control_scope(),
        base: book.current()?.id(),
        profile: target,
        action: Member::Approve {
            request: rand::random(),
            device: rand::random(),
        },
    };
    assert!(book.edit(&t, &archive, &denied).is_err());
    // Changing the whole role policy cannot erase an independent hold.
    let edit = board.view.edit(
        archive.public(),
        custom::Value::Policy(custom::Policy::default()),
    );
    board.edit(&t, archive.custom_signer(), edit)?;
    assert!(board.view.blocked(target, BAN));
    let list = approval::List::load(&code)?;
    assert_eq!(list.rows().len(), 2);
    let mut request = list.request(&code, Some(0), "")?;
    let mut second = request.clone();
    assert!(c.propose(Change::Adjust(request.clone()), &issuer).is_err());
    request.approve(&paths[0], pass)?;
    assert!(request.approve(&paths[0], pass).is_err());
    assert!(c.propose(Change::Adjust(request.clone()), &issuer).is_err());
    second.approve(&paths[1], pass)?;
    let file = dir.path().join("consent");
    second.save(&file)?;
    request.merge(&code, &file)?;
    request.submit(&code)?;
    assert!(c.propose(Change::Adjust(request.clone()), &issuer).is_err());
    let list = approval::List::load(&code)?;
    assert_eq!(list.rows().len(), 1);
    let replacement = [0, 1, 2].map(|_| SecretKey::from_bytes(&rand::random()));
    let lines = replacement
        .iter()
        .map(|k| approval::contact(k, archive::scope(&t)))
        .collect::<Vec<_>>()
        .join("\n");
    let mut rotate = list.request(&code, None, &lines)?;
    assert!(c.propose(Change::Adjust(rotate.clone()), &issuer).is_err());
    rotate.approve(&paths[0], pass)?;
    rotate.approve(&paths[2], pass)?;
    rotate.submit(&code)?;
    let list = approval::List::load(&code)?;
    let mut restore = list.request(&code, Some(0), "")?;
    assert!(restore.approve(&paths[1], pass).is_err());
    restore.vote(&replacement[0])?;
    restore.vote(&replacement[1])?;
    restore.submit(&code)?;
    assert!(approval::List::load(&code)?.rows().is_empty());
    assert!(book.current()?.state.revoked(revoked));
    book.edit(&t, &archive, &cmd)?;
    assert!(!book.current()?.state.revoked(revoked));
    Ok(())
}

#[test]
fn witnesses_role_limits_owner_exception_expiry_and_capacity() -> Result<()> {
    use custom::moderation::{self as md, Action, Command, Order};
    let (_f, _, base, roots) = setup(3)?;
    let c = Cluster::new(&base)?;
    let (_, t, _) = distributed(&base, c.group.description(), &roots)?;
    let signer = identity::existing_profile()?;
    let (grant, seed) = membership::Book::local(&base)?;
    let mut store = custom::Store::open(&base, None, &signer, true)?;
    store.issuer = Some(SecretKey::from_bytes(&*seed.unwrap()));
    let mut policy = custom::Policy::default();
    policy.roles[policy.default as usize].rights |= md::NO_MIC | md::NO_CHAT;
    let owner = base.ruler().unwrap().0;
    let edit = store.view.edit(owner, custom::Value::Policy(policy));
    store.edit(&base, &signer, edit)?;
    let mut r = grant.state.clone();
    for x in 1..=48 {
        r.entries.insert(
            [x; 32],
            membership::Member {
                id: rand::random(),
                devices: BTreeSet::from([rand::random()]),
                revoked: false,
                since: 42,
            },
        );
    }
    let mut l = RestrictionLedger::default();
    l.collect(&base, &t, &r, &store.view, 0)?;
    assert_eq!(l.count(), 96);
    store.view.inherited = l;
    assert!(store.view.blocked([1; 32], md::MUTE | md::CHAT));
    let now = archive::now();
    let id = rand::random();
    let order = Order {
        id,
        actor: [13; 32],
        target: owner,
        action: Action::Mute,
        at: now - 120000,
        until: now - 31000,
        rank: 0,
    };
    store.view.inherited.orders.insert(id, (1, order));
    assert!(store.view.blocked(owner, md::MUTE));
    assert!(store.view.inherited.due(now - 2000).is_empty());
    assert_eq!(store.view.inherited.due(now), vec![id]);
    store.view.inherited.expire(&[id], true)?;
    assert!(!store.view.blocked(owner, md::MUTE));
    store.issue_order(
        &signer,
        &Command {
            scope: store.view.scope,
            policy: store.view.id(custom::Slot::Policy),
            target: [77; 32],
            action: Action::Ban,
            duration: 60000,
            reason: String::new(),
            note: String::new(),
        },
    )?;
    Ok(())
}

#[test]
fn witnesses_delivered_package_survives_source_loss_and_receiver_restart() -> Result<()> {
    let (_f, _, base, roots) = setup(3)?;
    let c = Cluster::new(&base)?;
    let (a, t, keys) = distributed(&base, c.group.description(), &roots)?;
    a.finish()?;
    let target = Cluster::new(&t)?;
    let (plan, next, _) = distributed(&t, target.group.description(), &keys)?;
    let key = plan.test_issuer();
    c.propose(Change::Freeze(next.code()?), &key)?;
    for n in &c.nodes {
        n.lock().unwrap().since = Instant::now() - WAIT;
    }
    let m = c
        .nodes
        .iter()
        .find_map(|n| n.lock().unwrap().replica.state.manifest().ok())
        .unwrap();
    c.propose(Change::Seal(m), &key)?;
    let package = c.rt.block_on(async {
        Pool::new(c.group.clone())
            .await?
            .transfer(&t, &next, &key)
            .await
    })?;
    c.offline(4);
    // Keep a single durable copy on a new witness.
    for (i, node) in target.nodes.iter().enumerate() {
        let mut s = node.lock().unwrap();
        s.replica.inbox = None;
        if i == 0 {
            let reply = s.process(Request::Deliver(package.clone()), *key.public().as_bytes())?;
            assert!(matches!(reply, Reply::Done(_)));
            s.replica = service::restart(&s.replica)?;
        }
    }
    target.offline(1);
    assert!(plan.finish().is_err());
    assert!(!succession::pending(&t.code()?));
    target.offline(0);
    plan.finish()?;
    confirm(&next)?;
    Ok(())
}

#[test]
fn witnesses_explicit_upgrade_requires_previous_authority_and_refuses_downgrade() -> Result<()> {
    let (_f, _, base, roots) = setup(3)?;
    let c = Cluster::new(&base)?;
    let (v1, keys) = succession::tests::previous_protocol(&base, c.group.description(), &roots)?;
    let signers = c
        .nodes
        .iter()
        .map(|s| s.lock().unwrap().key.clone())
        .collect::<Vec<_>>();
    let migrated = legacy::fixture(&base, &v1, &c.group, &signers)?;
    for s in &c.nodes {
        s.lock().unwrap().replica = migrated.clone();
    }
    let (bad, _, _) = distributed(&v1, c.group.description(), &keys[..2])?;
    assert!(bad.finish().is_err());
    let (plan, next, _) = distributed(&v1, c.group.description(), &keys)?;
    let issuer = plan.test_issuer();
    c.propose(Change::Freeze(next.code()?), &issuer)?;
    for s in &c.nodes {
        s.lock().unwrap().since = Instant::now() - WAIT;
    }
    let m = c
        .nodes
        .iter()
        .find_map(|s| s.lock().unwrap().replica.state.manifest().ok())
        .unwrap();
    c.propose(Change::Seal(m), &issuer)?;
    let code = plan.finish()?;
    assert_eq!(parse_ticket(&code)?.control_scope(), next.control_scope());
    confirm(&next)?;
    assert!(confirm(&v1).is_err());
    assert!(succession::tests::previous_protocol(&next, c.group.description(), &keys).is_err());
    Ok(())
}

#[test]
fn witnesses_quorum_confirms_old_local_expiration_before_transfer() -> Result<()> {
    use custom::moderation::{Action, Command};
    let (_f, _, base, roots) = setup(3)?;
    let c = Cluster::new(&base)?;
    let (a, t, keys) = distributed(&base, c.group.description(), &roots)?;
    a.finish()?;
    let signer = identity::existing_profile()?;
    let mut store = custom::Store::open(&t, None, &signer, true)?;
    store.issuer = Some(a.test_issuer());
    let make = |target| Command {
        scope: t.control_scope(),
        policy: store.view.id(custom::Slot::Policy),
        target,
        action: Action::Ban,
        duration: 60000,
        reason: "test".into(),
        note: String::new(),
    };
    let expired = make([42; 32]);
    let valid = make([43; 32]);
    let now = archive::now();
    store.issue_order_at(&signer, &expired, now - 180000)?;
    store.issue_order(&signer, &valid)?;
    let data = store.view.council_bytes()?;
    for n in &c.nodes {
        let mut s = n.lock().unwrap();
        s.replica.state.rules = data.clone();
        s.replica.state.head.rules = digest(&data);
    }
    let (plan, next, _) = distributed(&t, c.group.description(), &keys)?;
    let code = next.code()?;
    let issuer = plan.test_issuer();
    assert!(
        c.propose(Change::ConfirmTime(code.clone(), now + 900000), &issuer)
            .is_err()
    );
    // The local journal was written before Freeze. Exercise recovery without
    // running Plan::finish's first preflight and replay the persisted decisions.
    let before = c.nodes[0].lock().unwrap().replica.state.clone();
    membership::Book::stage(
        &next,
        &signer,
        Zeroizing::new(issuer.to_bytes()),
        rand::random(),
        None,
        false,
        t.ruler().unwrap().0,
        &BTreeSet::new(),
        None,
    )?;
    succession::stage_pending(&t, &next)?;
    assert_eq!(succession::complete_pending(&t.code()?)?, code);
    let persisted = c
        .nodes
        .iter()
        .find_map(|s| {
            let s = s.lock().unwrap();
            s.replica.state.head.live(&next).then(|| s.replica.clone())
        })
        .unwrap();
    let restarted = service::restart(&persisted)?;
    let mut replay = before;
    for (group, d) in &restarted.chain {
        if matches!(d.value, Change::ConfirmTime(..) | Change::Freeze(..)) {
            replay = replay.transition(group, &d.value, false)?;
        }
    }
    assert!(replay.head.expired_through > 0);
    assert_eq!(
        replay.bundle.ledger.id(),
        restarted.state.bundle.ledger.id()
    );
    assert!(!replay.bundle.ledger.denies(expired.target));
    assert!(replay.bundle.ledger.denies(valid.target));
    Ok(())
}
