use super::*;

const PASS: &str = "heslo pro izolovaný test";
pub(in crate::net) struct Fixture(tempfile::TempDir);
impl Drop for Fixture {
    fn drop(&mut self) {
        TEST_ROOT.with_borrow_mut(|r| *r = None);
    }
}
fn start() -> Result<(Fixture, Ticket)> {
    let f = Fixture(tempfile::tempdir()?);
    TEST_ROOT.with_borrow_mut(|r| *r = Some(f.0.path().into()));
    let mut t = membership::create(false, true)?;
    let mut a = archive::Archive::new(&t);
    a.use_profile()?;
    let seed = membership::take_seed(&mut t);
    Book::open(&t, &a, seed, true)?;
    custom::Store::open(&t, None, a.custom_signer(), true)?;
    Ok((f, t))
}
fn prepare(t: &Ticket, n: usize, retain: bool) -> Result<Plan> {
    let mut p = Plan::begin(&t.code()?)?;
    p.keys = (0..n).map(|_| Zeroizing::new(rand::random())).collect();
    p.prepare(retain)?;
    Ok(p)
}
pub(in crate::net) fn setup(n: usize) -> Result<(Fixture, Ticket, Ticket, Vec<Hash>)> {
    let (f, old) = start()?;
    let mut p = Plan::begin(&old.code()?)?;
    let keys = (0..n).map(|_| rand::random()).collect::<Vec<Hash>>();
    p.keys = keys.iter().copied().map(Zeroizing::new).collect();
    p.prepare(true)?;
    let next = parse_ticket(&p.finish()?)?;
    Ok((f, old, next, keys))
}
fn signed(p: &mut Plan, seeds: &[Hash]) -> Result<Ticket> {
    let step = &mut p.request.as_mut().unwrap().step;
    for seed in seeds {
        let k = SecretKey::from_bytes(seed);
        step.votes.insert(
            *k.public().as_bytes(),
            k.sign(&step.change.bytes()).to_bytes().to_vec(),
        );
    }
    p.base.next(step.clone())
}
#[test]
fn succession_migration_recovery_stale_invitation_and_replayed_policy() -> Result<()> {
    let (_f, old, first, keys) = setup(3)?;
    assert_eq!(archive::scope(&old), archive::scope(&first));
    assert_eq!(nearby::tag(&old), nearby::tag(&first));
    assert!(Book::local(&old).is_err());
    let original = custom::offline_board(&first)?;
    let mut p = prepare(&first, 3, true)?;
    let one = signed(&mut p, &[keys[0], keys[0]])?;
    assert!(verify(&one).is_err());
    let next = signed(&mut p, &keys[1..2])?;
    verify(&next)?;
    let second = parse_ticket(&p.finish()?)?;
    assert_eq!(second.era(), next.era());
    let (g, _) = Book::local(&second)?;
    assert!(g.verify(&first).is_err());
    let copy = custom::portable(&original)?;
    assert!(custom::validate(&second, &copy).is_err());
    let mut stale = old;
    resume(&mut stale)?;
    assert_eq!(stale.era(), second.era());
    let mut bad = second;
    if let Route::Certified(c) = &mut bad.1 {
        c.steps.remove(0);
    }
    assert!(parse_ticket(&bad.code()?).is_err());
    Ok(())
}
#[test]
fn succession_conflicting_recoveries_freeze_then_require_common_authority() -> Result<()> {
    let (_f, old, t, keys) = setup(3)?;
    let mut a = prepare(&t, 3, false)?;
    let mut b = prepare(&t, 3, false)?;
    let first = signed(&mut a, &keys[..2])?;
    let other = signed(&mut b, &keys[1..])?;
    verify(&first)?;
    verify(&other)?;
    assert!(!covers(&first, &other) && !covers(&other, &first));
    save_pins(&t, &[&first])?;
    assert!(observe(&first, &other).is_err());
    let mut stale = parse_ticket(&t.code()?)?;
    assert!(resume(&mut stale).is_err());
    let sidecars = [&first, &other]
        .into_iter()
        .flat_map(|branch| {
            let custom = custom::location(branch).unwrap();
            [
                membership::location(branch).unwrap(),
                custom.with_extension("moderation"),
                custom,
            ]
        })
        .collect::<Vec<_>>();
    for file in &sidecars {
        fs::write(file, b"retired")?;
    }
    let mut resolution = prepare(&first, 3, false)?;
    assert!(resolution.conflicting());
    let next = signed(&mut resolution, &keys)?;
    assert!(covers(&next, &first) && covers(&next, &other));
    assert!(verify(&next).is_ok());
    let mut bogus = prefix(&next, 1)?;
    if let Route::Certified(x) = &mut bogus.1 {
        x.steps[0].change.resolves = vec![first.steps()[0].change.id(), other.era().unwrap()];
    }
    assert!(verify(&bogus).is_err());
    assert!(!covers(&bogus, &first));
    assert!(covers(&first, &old));
    let recovered = parse_ticket(&resolution.finish()?)?;
    assert!(sidecars.iter().all(|p| !p.exists()));
    save_pins(&t, &[&first, &other])?;
    for file in &sidecars {
        fs::write(file, b"retired")?;
    }
    use std::os::windows::fs::OpenOptionsExt;
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&sidecars[0])?;
    accept(&recovered.code()?)?;
    assert!(sidecars[0].exists());
    drop(locked);
    resume(&mut stale)?;
    assert!(sidecars.iter().all(|p| !p.exists()));
    assert_eq!(stale.era(), recovered.era());
    Ok(())
}
#[test]
fn succession_personal_files_offline_snapshot_and_wrong_password() -> Result<()> {
    let (f, old) = start()?;
    let mut plan = Plan::begin(&old.code()?)?;
    let key = f.0.path().join("key");
    plan.add_key(&key, PASS)?;
    plan.prepare(true)?;
    let code = plan.finish()?;
    let t = parse_ticket(&code)?;
    assert!(inspect_key(&code, &key, "jiné dlouhé heslo").is_err());
    assert!(inspect_key(&code, &key, PASS).is_ok());
    let snapshot = f.0.path().join("state");
    export_state(&code, &snapshot, PASS)?;
    let data = files::read_state(&snapshot, PASS)?;
    assert_eq!(data.grant.key, [0; 24]);
    let other = tempfile::tempdir()?;
    TEST_ROOT.with_borrow_mut(|r| *r = Some(other.path().into()));
    let mut p = Plan::begin(&code)?;
    assert!(!p.has_state());
    p.import_state(&snapshot, PASS)?;
    p.keys.push(Zeroizing::new(rand::random()));
    p.prepare(true)?;
    let path = f.0.path().join("request");
    p.request.as_ref().unwrap().write(&path)?;
    let mut response = Request::read(&path)?;
    response.approve(&key, PASS)?;
    assert!(response.approve(&key, PASS).is_err());
    let out = f.0.path().join("response");
    response.write(&out)?;
    p.request.as_mut().unwrap().merge(&out)?;
    let recovered = parse_ticket(&p.finish()?)?;
    assert!(covers(&recovered, &t));
    assert!(inspect_key(&recovered.code()?, &key, PASS).is_err());
    assert!(inspect_key(&code, &key, PASS).is_err());
    Ok(())
}
#[test]
fn succession_failed_transition_keeps_previous_issuer() -> Result<()> {
    let (_f, _, t, k) = setup(1)?;
    let mut p = prepare(&t, 1, false)?;
    let next = signed(&mut p, &k)?;
    fs::create_dir_all(membership::location(&next)?)?;
    assert!(p.finish().is_err());
    assert!(Book::local(&t)?.1.is_some());
    assert_eq!(pins(&t)?[0].era(), t.era());
    Ok(())
}

#[test]
fn succession_fork_seen_during_wizard_stays_frozen_after_cancel() -> Result<()> {
    let (_f, _, t, k) = setup(3)?;
    let a = signed(&mut prepare(&t, 3, false)?, &k[..2])?;
    let b = signed(&mut prepare(&t, 3, false)?, &k[1..])?;
    save_pins(&t, &[&a])?;
    drop(Plan::begin(&b.code()?)?);
    let mut stale = parse_ticket(&a.code()?)?;
    assert!(resume(&mut stale).is_err());
    let mut fix = signed(&mut prepare(&b, 3, false)?, &k)?;
    if let Route::Certified(c) = &mut fix.1 {
        c.steps.last_mut().unwrap().evidence.clear();
    }
    assert!(verify(&fix).is_err());
    Ok(())
}
#[test]
fn succession_unreadable_register_allows_only_closed_recovery() -> Result<()> {
    let (_f, _, t, k) = setup(1)?;
    fs::File::create(membership::location(&t)?)?.set_len(6 * 1024 * 1024)?;
    let mut p = Plan::begin(&t.code()?)?;
    assert!(p.damaged());
    p.keys.push(Zeroizing::new(rand::random()));
    assert!(p.prepare(true).is_err());
    p.prepare(false)?;
    signed(&mut p, &k)?;
    let next = parse_ticket(&p.finish()?)?;
    assert_eq!(Book::local(&next)?.0.state.entries.len(), 1);
    Ok(())
}
#[test]
fn succession_reopened_owner_admits_over_loopback_and_rejects_stale_invite() -> Result<()> {
    let (_f, old, t, k) = setup(3)?;
    let mut p = prepare(&t, 3, false)?;
    signed(&mut p, &k[..2])?;
    let code = p.finish()?;
    // A lookup that started before the owner came back must retry.
    let stale = Session::start("Starý".into(), Some(t.code()?));
    std::thread::sleep(Duration::from_millis(1700));
    let owner = Session::configured(
        "Vlastník".into(),
        Some(old.code()?),
        None,
        false,
        true,
        RoomOptions::Saved,
    );
    let Output::Invite(actual) = wait(&owner, |o| matches!(o, Output::Invite(_)))? else {
        unreachable!()
    };
    assert_eq!(actual, code);
    wait(
        &stale,
        |o| matches!(o,Output::Failed(s) if s.contains("správa")),
    )?;
    let _guest = admit_and_chat(&owner, code)?;
    Ok(())
}
pub(in crate::net) fn wait(s: &Session, pred: fn(&Output) -> bool) -> Result<Output> {
    let end = std::time::Instant::now() + Duration::from_secs(22);
    loop {
        let item =
            s.rx.recv_timeout(end.saturating_duration_since(std::time::Instant::now()))?;
        if pred(&item) {
            return Ok(item);
        }
        if let Output::Failed(s) = item {
            bail!("{s}")
        }
    }
}
pub(in crate::net) fn admit_and_chat(owner: &Session, code: String) -> Result<Session> {
    let guest = Session::start("Host".into(), Some(code));
    let Output::Membership(v) = wait(
        owner,
        |o| matches!(o,Output::Membership(v) if !v.requests.is_empty()),
    )?
    else {
        unreachable!()
    };
    let q = &v.requests[0];
    assert_eq!(q.name, "Host");
    owner
        .tx
        .try_send(Input::Membership(Box::new(membership::Command {
            scope: v.scope,
            base: v.base,
            profile: q.profile,
            action: membership::Action::Approve {
                request: q.id,
                device: q.device,
            },
        })))
        .unwrap();
    wait(&guest, |o| matches!(o, Output::Report(Event::Welcome(_))))?;
    owner
        .tx
        .try_send(Input::Do(Action::Chat("Po obnově".into())))
        .unwrap();
    wait(
        &guest,
        |o| matches!(o,Output::Post(p) if p.body=="Po obnově"),
    )?;
    Ok(guest)
}

#[test]
fn succession_missing_register_preserves_bans_and_rejects_stale_policy() -> Result<()> {
    use custom::moderation::{Action, Command};
    let (f, _, t, keys) = setup(1)?;
    let snapshot = f.0.path().join("old-snapshot");
    export_state(&t.code()?, &snapshot, PASS)?;
    let owner = identity::existing_profile()?;
    let mut store = custom::Store::open(&t, None, &owner, true)?;
    store.issuer = Some(SecretKey::from_bytes(&*Book::local(&t)?.1.unwrap()));
    let mut policy = store.view.policy().unwrap().clone();
    policy.roles[0].name = "Nová role".into();
    let edit = store
        .view
        .edit(*owner.public().as_bytes(), custom::Value::Policy(policy));
    store.edit(&t, &owner, edit)?;
    let mut p = Plan::begin(&t.code()?)?;
    assert!(p.import_state(&snapshot, PASS).is_err());
    for (target, action) in [([17; 32], Action::Ban), ([18; 32], Action::Kick)] {
        let cmd = Command {
            scope: store.view.scope,
            policy: store.view.id(custom::Slot::Policy),
            target,
            action,
            duration: if action.timed() { 60_000 } else { 0 },
            reason: "test".into(),
            note: String::new(),
        };
        store.issue_order(&owner, &cmd)?;
    }
    let file = custom::location(&t)?;
    for path in [&file, &file.with_extension("moderation")] {
        let data = fs::read(path)?;
        fs::write(path, b"damaged")?;
        let mut denied = BTreeSet::new();
        collect_denials(&t, &mut denied);
        assert!(denied.contains(&[17; 32]));
        fs::write(path, data)?;
    }
    membership::forget(&t)?;
    let mut plan = Plan::begin(&t.code()?)?;
    assert!(plan.damaged());
    plan.import_state(&snapshot, PASS)?;
    plan.keys.push(Zeroizing::new(rand::random()));
    assert!(plan.prepare(true).is_err());
    plan.prepare(false)?;
    signed(&mut plan, &keys)?;
    let next = parse_ticket(&plan.finish()?)?;
    let r = &Book::local(&next)?.0.state;
    assert!(r.revoked([17; 32]));
    assert!(!r.revoked([18; 32]));
    Ok(())
}
#[test]
fn succession_forget_from_old_invite_keeps_only_public_floor() -> Result<()> {
    let (_f, old, current, _) = setup(1)?;
    forget(&old)?;
    assert!(!custom::location(&current)?.exists());
    assert!(!membership::location(&current)?.exists());
    let mut saved = old;
    resume(&mut saved)?;
    assert_eq!(current.era(), saved.era());
    Ok(())
}

pub(in crate::net) fn distributed(
    t: &Ticket,
    nodes: String,
    old: &[Hash],
) -> Result<(Plan, Ticket, Vec<Hash>)> {
    let keys = (0..3)
        .map(|_| {
            witnesses::approval::contact(&SecretKey::from_bytes(&rand::random()), archive::scope(t))
        })
        .collect::<Vec<_>>()
        .join("\n");
    with_guardians(t, nodes, old, keys)
}
pub(in crate::net) fn with_guardians(
    t: &Ticket,
    nodes: String,
    old: &[Hash],
    contacts: String,
) -> Result<(Plan, Ticket, Vec<Hash>)> {
    let mut p = Plan::begin(&t.code()?)?;
    p.validators = nodes;
    p.guardians = contacts;
    let fresh: Vec<Hash> = (0..3).map(|_| rand::random()).collect();
    p.keys = fresh.iter().copied().map(Zeroizing::new).collect();
    assert!(p.prepare(true).is_err());
    p.prepare(false)?;
    let ticket = signed(&mut p, old)?;
    Ok((p, ticket, fresh))
}

#[cfg(test)]
pub(in crate::net) fn previous_protocol(
    t: &Ticket,
    nodes: String,
    old: &[Hash],
) -> Result<(Ticket, Vec<Hash>)> {
    let (mut plan, _, fresh) = distributed(t, nodes, old)?;
    let issuer = plan.test_issuer();
    let step = &mut plan.request.as_mut().unwrap().step;
    let mut binding = witnesses::Binding::parse(step.change.checkpoint, &step.evidence)?.unwrap();
    binding.guardians = None;
    step.change.checkpoint = Some(binding.id());
    step.evidence = vec![postcard::to_allocvec(&(binding.group, binding.snapshot))?];
    step.votes.clear();
    let signer = identity::existing_profile()?;
    step.owner_proof = signer.sign(&step.change.bytes())?;
    step.issuer_proof = issuer.sign(&step.change.bytes()).to_bytes().to_vec();
    let next = signed(&mut plan, &[old, fresh.as_slice()].concat())?;
    verify(&next)?;
    let book = Book::stage(
        &next,
        &signer,
        plan.seed.clone(),
        rand::random(),
        None,
        false,
        t.ruler().unwrap().0,
        &BTreeSet::new(),
        None,
    )?;
    custom::stage(&next, &signer, &issuer, None, false, &book.current()?.state)?;
    Ok((next, fresh))
}
