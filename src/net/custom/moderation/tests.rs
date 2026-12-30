use super::*;
fn cmd(b: &Board, target: Hash, action: Action) -> Command {
    Command {
        scope: b.scope,
        policy: b.id(Slot::Policy),
        target,
        action,
        duration: if action.timed() { 60_000 } else { 0 },
        reason: "rušení".into(),
        note: "neveřejná poznámka".into(),
    }
}
fn room() -> Result<(Ticket, hybrid::Signer, Store)> {
    let mut t = RoomOptions::from(false).ticket()?;
    let nonce = create(&mut t)?;
    let owner = identity::profile_key()?;
    let store = Store::open(&t, nonce, &owner, false)?;
    Ok((t, owner, store))
}
fn publish(t: &Ticket, store: &mut Store, s: &hybrid::Signer, p: Policy) -> Result<Arc<Record>> {
    let edit = store.view.edit(*s.public().as_bytes(), Value::Policy(p));
    store.edit(t, s, edit)?;
    Ok(store.view.rows[&Slot::Policy].clone())
}
#[test]
fn explicit_roles_hierarchy_and_time_limits() -> Result<()> {
    let (t, s, mut store) = room()?;
    let owner = store.view.owner().unwrap();
    let m = hybrid::Signer::fresh();
    let moderator = *m.public().as_bytes();
    let admin = [2; 32];
    let other = [3; 32];
    let member = [4; 32];
    let mut p = Policy::default();
    p.members.extend([(moderator, 1), (admin, 0), (other, 1)]);
    publish(&t, &mut store, &s, p.clone())?;
    let b = &store.view;
    assert!(!b.allows_action(member, [5; 32], Action::Chat));
    for target in [owner, moderator, other, admin] {
        assert!(!b.allows_action(moderator, target, Action::Ban));
    }
    assert!(b.allows_action(admin, moderator, Action::Kick));
    assert!(!b.allows(moderator, Slot::Policy) && !b.allows(admin, Slot::Capacity));
    assert!(!b.permanent(admin, Action::Ban) && b.permanent(owner, Action::Ban));
    assert_eq!(b.max_duration(admin), 30 * DAY);
    let mut c = cmd(b, member, Action::Ban);
    for duration in [0, 1, DAY + 1, u64::MAX] {
        c.duration = duration;
        assert!(store.issue_order(&m, &c).is_err());
    }
    c.duration = DAY;
    let order = store.issue_order(&m, &c)?;
    assert!(!order.order.live(order.order.until));
    p.default = 1;
    assert!(!Value::Policy(p).valid());
    Ok(())
}
#[test]
fn concurrent_lifts_replay_stale_policy_and_private_audit() -> Result<()> {
    let (t, owner, mut a) = room()?;
    let m = hybrid::Signer::fresh();
    let target = [7; 32];
    let key = *m.public().as_bytes();
    let mut p = Policy::default();
    p.members.insert(key, 1);
    let grant = publish(&t, &mut a, &owner, p.clone())?;
    let mut b = Store::open(&t, None, &m, false)?;
    b.receive(&t, grant.clone())?;
    let mut c = Store::open(&t, None, &hybrid::Signer::fresh(), false)?;
    c.receive(&t, grant)?;
    let ban = a.issue_order(&owner, &cmd(&a.view, target, Action::Ban))?;
    let second = b.issue_order(&m, &cmd(&b.view, target, Action::Ban))?;
    let late = b.issue_order(&m, &cmd(&b.view, target, Action::Mute))?;
    let mut forged = (*second).clone();
    forged.signature[0] ^= 1;
    assert!(c.receive_orders(vec![forged]).is_err());
    c.receive_orders(vec![(*second).clone(), (*ban).clone()])?;
    a.receive_orders(vec![(*second).clone()])?;
    b.receive_orders(vec![(*ban).clone()])?;
    assert!(c.view.audit.is_empty());
    assert_eq!(b.view.audit.len(), 2);
    assert!(b.view.audit.iter().all(|x| x.order.actor == key));
    assert!(
        a.view
            .audit
            .iter()
            .find(|x| x.order.actor == key)
            .unwrap()
            .note
            .is_empty()
    );
    assert!(
        !b.view
            .allows_action(key, target, Action::Lift(ban.order.id))
    );
    let lift = b.issue_order(&m, &cmd(&b.view, target, Action::Lift(second.order.id)))?;
    for replica in [&mut a, &mut c] {
        replica.receive_orders(vec![(*lift).clone()])?;
        assert!(replica.receive_orders(vec![(*second).clone()])?.is_empty());
        assert_eq!(replica.view.active(archive::now()).count(), 1);
        assert!(replica.view.blocked(target, BAN));
    }
    assert_eq!(a.view.moderation_version(), c.view.moderation_version());
    p.members.clear();
    let revoke = publish(&t, &mut a, &owner, p)?;
    c.receive(&t, revoke)?;
    assert!(c.receive_orders(vec![(*late).clone()]).is_err());
    assert!(c.view.blocked(target, BAN));
    let unban = a.issue_order(&owner, &cmd(&a.view, target, Action::Lift(ban.order.id)))?;
    c.receive_orders(vec![(*unban).clone()])?;
    assert!(!c.view.blocked(target, BAN));
    Ok(())
}
#[test]
fn restore_older_snapshot_respects_local_journal_ban_and_lift() -> Result<()> {
    let (t, s, mut a) = room()?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("room.custom");
    a.file = Some(path.clone());
    a.commit(a.view.clone())?;
    let before = snapshot(&t, &path)?;
    let target = [22; 32];
    let mut command = cmd(&a.view, target, Action::Ban);
    command.duration = 0;
    let ban = a.issue_order(&s, &command)?;
    let after = snapshot(&t, &path)?;
    assert!(
        !after
            .windows(command.note.len())
            .any(|x| x == command.note.as_bytes())
    );
    let mut restored = validate(&t, &before)?;
    restored.merge_journal(&t, &path)?;
    assert!(restored.blocked(target, BAN));
    a.issue_order(&s, &cmd(&a.view, target, Action::Lift(ban.order.id)))?;
    restored = validate(&t, &after)?;
    restored.merge_journal(&t, &path)?;
    assert!(!restored.blocked(target, BAN));
    Ok(())
}
#[test]
fn merge_at_local_capacity_and_rejoin_after_lift() -> Result<()> {
    let (t, s, mut a) = room()?;
    let target = [31; 32];
    for _ in 1..LOCAL_LIMIT {
        a.issue_order(&s, &cmd(&a.view, target, Action::Chat))?;
    }
    let mut b = Store::open(&t, None, &s, false)?;
    b.view = a.view.clone();
    let left = a.issue_order(&s, &cmd(&a.view, target, Action::Files))?;
    let right = b.issue_order(&s, &cmd(&b.view, target, Action::Mute))?;
    a.receive_orders(vec![(*right).clone()])?;
    b.receive_orders(vec![(*left).clone()])?;
    assert_eq!(a.view.moderation_version(), b.view.moderation_version());
    let policy = publish(&t, &mut a, &s, Policy::default())?;
    for id in [left.order.id, right.order.id] {
        a.issue_order(&s, &cmd(&a.view, target, Action::Lift(id)))?;
    }
    a.issue_order(&s, &cmd(&a.view, target, Action::Ban))?;
    let mut joining = Store::open(&t, None, &hybrid::Signer::fresh(), false)?;
    joining.receive(&t, policy)?;
    joining.receive_orders(a.view.signed_orders().map(|x| (**x).clone()).collect())?;
    assert_eq!(
        a.view.moderation_version(),
        joining.view.moderation_version()
    );
    assert_eq!(joining.view.active(archive::now()).count(), LOCAL_LIMIT);
    Ok(())
}
#[test]
fn signed_history_uses_original_author() -> Result<()> {
    let (t, s, mut a) = room()?;
    let mut sender = archive::Archive::new(&t);
    let mut receiver = archive::Archive::new(&t);
    let raw = sender.create("Eva", "Ahoj", &[], None)?;
    let target = sender.public();
    let post = sender.insert(raw.clone(), archive::Origin::Local)?.unwrap();
    a.issue_order(&s, &cmd(&a.view, target, Action::Chat))?;
    assert!(
        receiver
            .insert_checked(raw.clone(), archive::Origin::History, Some(&a.view))?
            .is_none()
    );
    assert!(
        receiver
            .insert_checked(
                raw.clone(),
                archive::Origin::Direct(target, "Eva", false),
                Some(&a.view)
            )?
            .is_none()
    );
    assert!(
        receiver
            .insert_checked(raw.clone(), archive::Origin::Page, Some(&a.view))?
            .is_none()
    );
    let id = post.details.id;
    a.issue_order(&s, &cmd(&a.view, target, Action::Hide(id)))?;
    assert!(a.view.hidden(target, id));
    assert!(!a.view.hidden([12; 32], id));
    assert!(receiver.insert(raw, archive::Origin::History)?.is_some());
    Ok(())
}
