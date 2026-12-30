use super::*;
use crate::net::membership::{Action as Change, Command, Request, View};

fn protected(maximum: bool) -> (Session, String) {
    let s = Session::configured(
        "Vlastník".into(),
        None,
        None,
        false,
        false,
        RoomOptions::Members {
            live: false,
            maximum,
            capacity: Default::default(),
        },
    );
    let (a, _, invite) = opened(s, None);
    (a, invite)
}
fn request(owner: &Session, applicant: &Session) -> (Arc<View>, Request) {
    let Output::Membership(view) = wait(
        owner,
        "waiting room",
        |o| matches!(o,Output::Membership(v) if !v.requests.is_empty()),
    ) else {
        unreachable!()
    };
    for output in applicant.rx.try_iter() {
        assert!(!matches!(
            output,
            Output::Report(Event::Welcome(_) | Event::State(_))
                | Output::Invite(_)
                | Output::Membership(_)
                | Output::Settings(_)
                | Output::Post(_)
                | Output::Names(_)
                | Output::Failed(_)
        ));
    }
    let req = view.requests[0].clone();
    (view, req)
}
fn change(owner: &Session, v: &View, r: &Request, action: Change) {
    owner
        .tx
        .try_send(Input::Membership(Box::new(Command {
            scope: v.scope,
            base: v.base,
            profile: r.profile,
            action,
        })))
        .unwrap();
}
fn approve(owner: &Session, invite: &str, name: &str) -> (Session, Request) {
    let s = Session::start(name.into(), Some(invite.into()));
    let (v, r) = request(owner, &s);
    assert_eq!(r.name, name);
    change(
        owner,
        &v,
        &r,
        Change::Approve {
            request: r.id,
            device: r.device,
        },
    );
    let (s, _, _) = opened(s, Some(invite));
    (s, r)
}
#[test]
fn membership_waiting_room_rejects_before_history() {
    let (a, invite) = protected(false);
    action(&a, Action::Chat("Pouze pro členy".into()));
    let b = Session::start("Jan".into(), Some(invite.clone()));
    let (v, r) = request(&a, &b);
    change(&a, &v, &r, Change::Deny(r.id));
    loop {
        match b.rx.recv_timeout(Duration::from_secs(8)).unwrap() {
            Output::Failed(_) => break,
            Output::Post(_)
            | Output::Invite(_)
            | Output::Settings(_)
            | Output::Membership(_)
            | Output::Report(Event::Welcome(_)) => panic!("content before approval"),
            _ => {}
        }
    }
    let (c, _) = approve(&a, &invite, "Nový profil");
    wait(
        &c,
        "authorized history",
        |o| matches!(o,Output::Post(p) if p.body=="Pouze pro členy"),
    );
}
#[test]
fn membership_three_devices_rotation_excludes_removed_member() {
    let (a, invite) = protected(false);
    let (b, r) = approve(&a, &invite, "Petr");
    let (c, _) = approve(&a, &invite, "Eva");
    let Output::Membership(v) = wait(
        &a,
        "three signed members",
        |o| matches!(o,Output::Membership(v) if v.members.len()==3),
    ) else {
        unreachable!()
    };
    for s in [&a, &b, &c] {
        full(s, 3);
    }
    change(&a, &v, &r, Change::Revoke);
    for s in [&a, &c] {
        wait(
            s,
            "new key",
            |o| matches!(o,Output::Membership(v) if v.generation==2 && v.members[&r.profile].revoked),
        );
    }
    until("fresh pair", || stats(&a).0 == 1 && stats(&c).0 == 1);
    action(&a, Action::Chat("Po odebrání".into()));
    wait(
        &c,
        "remaining member",
        |o| matches!(o,Output::Post(p) if p.body=="Po odebrání"),
    );
    assert!(
        !b.rx
            .try_iter()
            .any(|o| matches!(o,Output::Post(p) if p.body=="Po odebrání"))
    );
    let d = Session::start("Petr".into(), Some(invite));
    let (_, fresh) = request(&a, &d);
    assert_ne!(fresh.profile, r.profile);
}
#[test]
fn membership_maximum_stops_when_issuer_disappears() {
    let (owner, invite) = protected(true);
    let (member, _) = approve(&owner, &invite, "Eva");
    full(&member, 2);
    drop(owner);
    let deadline = Instant::now() + Duration::from_secs(24);
    loop {
        if let Output::Failed(msg) = member
            .rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap()
        {
            assert!(msg.contains("potvrzení vlastníka"), "{msg}");
            break;
        }
    }
}

#[test]
fn membership_role_changes_recheck_pending_recommendations() {
    use crate::net::custom::{Value, moderation::RECOMMEND};
    let (a, invite) = protected(false);
    let Output::Settings(initial) = wait(
        &a,
        "owner policy",
        |o| matches!(o,Output::Settings(b) if b.owner().is_some()),
    ) else {
        unreachable!()
    };
    let (admin, person) = approve(&a, &invite, "Správce");
    full(&admin, 2);
    let waiting = Session::start("Host".into(), Some(invite));
    let (_, req) = request(&a, &waiting);
    let mut policy = initial.policy().unwrap().clone();
    assert_ne!(policy.roles[0].rights & RECOMMEND, 0);
    policy.members.insert(person.profile, 0);
    let owner = initial.owner().unwrap();
    a.tx.try_send(Input::Settings(Box::new(
        initial.edit(owner, Value::Policy(policy.clone())),
    )))
    .unwrap();
    let Output::Settings(promoted) = wait(
        &a,
        "promoted",
        |o| matches!(o,Output::Settings(b) if b.privileges(person.profile)&RECOMMEND!=0),
    ) else {
        unreachable!()
    };
    let Output::Membership(queue) = wait(
        &admin,
        "waiting after promotion",
        |o| matches!(o,Output::Membership(v) if v.requests.iter().any(|q|q.id==req.id)),
    ) else {
        unreachable!()
    };
    change(&admin, &queue, &req, Change::Recommend(req.id));
    wait(
        &a,
        "recommendation",
        |o| matches!(o,Output::Membership(v) if v.requests.iter().any(|q|q.id==req.id && q.recommendation==Some(person.profile))),
    );
    policy.members.remove(&person.profile);
    a.tx.try_send(Input::Settings(Box::new(
        promoted.edit(owner, Value::Policy(policy)),
    )))
    .unwrap();
    wait(
        &a,
        "withdraw recommendation",
        |o| matches!(o,Output::Membership(v) if v.requests.iter().any(|q|q.id==req.id && q.recommendation.is_none())),
    );
    wait(
        &admin,
        "queue cleared",
        |o| matches!(o,Output::Membership(v) if v.requests.is_empty()),
    );
    change(
        &admin,
        &queue,
        &req,
        Change::Approve {
            request: req.id,
            device: req.device,
        },
    );
    wait(&admin, "cannot approve", |o| {
        matches!(o, Output::ChatError(_))
    });
    change(&a, &queue, &req, Change::Deny(req.id));
    assert!(
        !waiting
            .rx
            .try_iter()
            .any(|o| matches!(o, Output::Invite(_) | Output::Report(Event::Welcome(_))))
    );
}
