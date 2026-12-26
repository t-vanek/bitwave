use super::*;
use crate::net::identity::test_profile;

const ALICE: Profile = [1; 32];
const BOB: Profile = [2; 32];
const CAROL: Profile = [3; 32];
const TOKEN: [u8; 24] = [7; 24];
const OTHER: [u8; 24] = [8; 24];

fn room(me: Peer) -> BitWave {
    let mut app = BitWave {
        me: Some(me),
        ..Default::default()
    };
    for (id, name, key) in [(1, "Alice", ALICE), (2, "Bob", BOB), (3, "Carol", CAROL)] {
        app.room.join(id, name.into()).unwrap();
        app.room.members.get_mut(&id).unwrap().profile = Some(key);
    }
    app.refresh_contacts();
    app
}

fn add(app: &mut BitWave, key: Profile, secret: [u8; 24], relation: Relation) {
    assert!(app.social.store(|book| {
        book.people.insert(
            key,
            Contact {
                name: "Kontakt".into(),
                secret,
                relation,
            },
        );
    }));
}

#[test]
fn room_requires_a_verified_member_and_the_current_book_owner() {
    let mut app = room(1);
    app.room.members.get_mut(&2).unwrap().profile = None;
    for key in [ALICE, BOB, [99; 32]] {
        app.room_signal(key, Signal::Offer(TOKEN));
        app.room_signal(key, Signal::Typing(true));
    }
    app.room_signal(CAROL, Signal::Offer([0; 24]));
    assert!(app.typing.remote.is_empty());
    assert!(app.social.book.people.is_empty());

    app.social.book.owner = Some(BOB);
    app.room_signal(CAROL, Signal::Offer(TOKEN));
    app.social.book.owner = Some(ALICE);
    app.social.failed = true;
    app.room_signal(CAROL, Signal::Offer(TOKEN));
    assert!(app.social.book.people.is_empty());
}

#[test]
fn replies_require_the_recipient_and_the_current_outgoing_token_even_after_rename() {
    let mut app = room(1);
    add(&mut app, BOB, TOKEN, Relation::Sent);
    app.room.members.get_mut(&2).unwrap().name = "Robert".into();
    app.room.members.get_mut(&3).unwrap().name = "Bob".into();
    for (key, secret) in [(CAROL, TOKEN), (BOB, OTHER)] {
        app.room_signal(key, Signal::Accept(secret));
        app.room_signal(key, Signal::Decline(secret));
        assert!(app.social.book.people[&BOB].relation == Relation::Sent);
    }
    app.room_signal(BOB, Signal::Accept(TOKEN));
    app.room_signal(BOB, Signal::Decline(TOKEN));
    assert!(app.social.book.people[&BOB].relation == Relation::Friend);
    assert_eq!(app.social.book.people.len(), 1);
    add(&mut app, CAROL, OTHER, Relation::Sent);
    app.room_signal(CAROL, Signal::Decline(OTHER));
    assert!(!app.social.book.people.contains_key(&CAROL));
}

#[test]
fn sender_cannot_approve_or_replace_its_own_incoming_request() {
    let mut app = room(1);
    app.room_signal(BOB, Signal::Offer(TOKEN));
    app.room_signal(BOB, Signal::Offer(OTHER));
    app.room_signal(BOB, Signal::Accept(TOKEN));
    app.room_signal(BOB, Signal::Decline(TOKEN));
    let request = &app.social.book.people[&BOB];
    assert!(request.relation == Relation::Incoming);
    assert_eq!(request.name, "Bob");
    assert_eq!(request.secret, TOKEN);
    assert_eq!(app.social.count(), 1);
}

#[test]
fn pending_request_limit_still_allows_existing_friends_to_respond() {
    let mut app = room(1);
    add(&mut app, BOB, TOKEN, Relation::Sent);
    for n in 10..74 {
        add(&mut app, [n; 32], OTHER, Relation::Incoming);
    }
    app.room_signal(CAROL, Signal::Offer(OTHER));
    assert!(!app.social.book.people.contains_key(&CAROL));
    app.room_signal(BOB, Signal::Accept(TOKEN));
    assert!(app.social.book.people[&BOB].relation == Relation::Friend);
    assert_eq!(app.social.count(), 64);
}

#[test]
fn crossed_requests_agree_on_the_lower_profiles_token() {
    let mut alice = room(1);
    let mut bob = room(2);
    add(&mut alice, BOB, TOKEN, Relation::Sent);
    add(&mut bob, ALICE, OTHER, Relation::Sent);
    alice.room_signal(BOB, Signal::Offer(OTHER));
    assert!(alice.social.book.people[&BOB].relation == Relation::Sent);
    bob.room_signal(ALICE, Signal::Offer(TOKEN));
    alice.room_signal(BOB, Signal::Accept(TOKEN));
    for (app, peer) in [(&alice, BOB), (&bob, ALICE)] {
        let contact = &app.social.book.people[&peer];
        assert!(contact.relation == Relation::Friend);
        assert_eq!(contact.secret, TOKEN);
    }
}

#[test]
fn typing_is_ephemeral_and_follows_identity_until_leave() {
    let mut app = room(1);
    app.room_signal(BOB, Signal::Typing(true));
    app.room_signal(CAROL, Signal::Typing(true));
    app.room.members.get_mut(&2).unwrap().name = "Robert".into();
    app.room_signal(CAROL, Signal::Typing(false));
    assert!(app.typing.remote.contains_key(&BOB));
    assert!(!app.typing.remote.contains_key(&CAROL));
    app.typing
        .remote
        .insert(BOB, Instant::now() - Duration::from_secs(5));
    app.typing.prune();
    assert!(app.typing.remote.is_empty());
    app.room_signal(BOB, Signal::Typing(true));
    app.room.leave(2);
    app.refresh_contacts();
    app.room_signal(BOB, Signal::Typing(true));
    assert!(app.typing.remote.is_empty());
    assert!(app.social.book.people.is_empty());
}

#[test]
fn invisible_hides_the_note_and_busy_quiets_alerts() {
    let mut app = room(1);
    app.social.loaded = true;
    app.social.book.note = "Soustředím se".into();
    app.social.book.status = Presence::Busy;
    app.load_social();
    assert!(app.alerts.quiet);
    assert_eq!(
        app.social.presence(),
        Signal::Presence(Presence::Busy, "Soustředím se".into())
    );
    app.social.book.status = Presence::Invisible;
    app.load_social();
    assert_eq!(
        app.social.presence(),
        Signal::Presence(Presence::Invisible, String::new())
    );
    assert_eq!(app.social.book.note, "Soustředím se");
}

fn friend(owner: Profile, peer: Profile, secret: [u8; 24]) -> BitWave {
    let mut app = room(1);
    app.room.members.get_mut(&1).unwrap().profile = Some(owner);
    app.room.members.get_mut(&2).unwrap().profile = Some(peer);
    app.social.book.owner = Some(owner);
    app.social.loaded = true;
    app.alerts.private = true;
    add(&mut app, peer, secret, Relation::Friend);
    app
}

fn poll_pair(a: &mut BitWave, b: &mut BitWave, done: impl Fn(&Chat, &Chat) -> bool) {
    let ctx = Context::default();
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        a.poll_social(&ctx);
        b.poll_social(&ctx);
        let left = a.social.links.values().next().unwrap();
        let right = b.social.links.values().next().unwrap();
        for chat in [left, right] {
            assert!(chat.failure.is_none(), "{}", chat.problem);
        }
        if done(left, right) {
            return;
        }
        assert!(Instant::now() < end, "paired social updates timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn friends_exchange_private_messages_presence_and_typing_separately_from_the_room() {
    // Launch the second Session where its thread-local test signer lives.
    // Neither client opens a device, sends a toast or loads the Windows profile.
    let ka = test_profile();
    let secret = rand::random();
    let (tx, rx) = std::sync::mpsc::channel();
    let remote = std::thread::spawn(move || {
        let kb = test_profile();
        tx.send(kb).unwrap();
        let mut app = friend(kb, ka, secret);
        app.ensure_links();
        app.social.links.remove(&ka).unwrap()
    });
    let kb = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let mut alice = friend(ka, kb, secret);
    let mut bob = friend(kb, ka, secret);
    bob.social.links.insert(ka, remote.join().unwrap());
    poll_pair(&mut alice, &mut bob, |a, b| {
        a.connected && b.connected && a.presence.is_some() && b.presence.is_some()
    });

    // The same verified friend is present in the shared room. Room controls
    // must not start a private call or change the private presence.
    bob.room_signal(ka, Signal::Ring(42));
    bob.room_signal(ka, Signal::Presence(Presence::Busy, "Cizí stav".into()));
    assert!(bob.social.call.is_none() && bob.social.audio.is_none());
    assert_eq!(
        bob.social.links[&ka].presence,
        Some((Presence::Online, String::new()))
    );
    for status in [Presence::Busy, Presence::Invisible] {
        bob.social.book.status = status;
        bob.direct_signal(ka, Some(Signal::Ring(43)));
        assert!(bob.social.call.is_none() && bob.social.audio.is_none());
    }
    bob.social.book.status = Presence::Online;
    assert!(alice.social.send(kb, Signal::Typing(true)));
    poll_pair(&mut alice, &mut bob, |_, b| {
        b.typing.remote.contains_key(&ka)
    });
    assert!(bob.typing.remote.is_empty());

    alice.social.book.status = Presence::Invisible;
    assert!(alice.social.send(kb, alice.social.presence()));
    assert!(alice.social.send(kb, Signal::Typing(true)));
    assert!(
        alice.social.links[&kb]
            .session
            .action(Action::Chat("Ahoj".into()))
    );
    poll_pair(&mut alice, &mut bob, |a, b| {
        a.messages.len() == 1
            && b.messages.len() == 1
            && matches!(b.presence, Some((Presence::Invisible, _)))
    });
    assert!(bob.social.links[&ka].typing.remote.is_empty());
    assert_eq!(bob.social.links[&ka].messages[0].body, "Ahoj");
    assert_eq!(bob.social.count(), 1);
    assert_eq!(alice.social.count(), 0);

    alice.social.open = true;
    alice.social.choose(kb);
    alice.alerts.focused = true;
    assert!(
        bob.social.links[&ka]
            .session
            .action(Action::Chat("Odpověď".into()))
    );
    poll_pair(&mut alice, &mut bob, |a, b| {
        a.messages.len() == 2 && b.messages.len() == 2
    });
    assert!(
        alice.social.links[&kb]
            .messages
            .iter()
            .any(|m| m.key == kb && m.body == "Odpověď")
    );
    assert_eq!(alice.social.count(), 0);
    assert!(alice.chat.is_empty() && bob.chat.is_empty());
}

#[test]
fn cancel_is_scoped_to_pending_request_and_verified_sender() {
    let mut app = room(1);
    app.room_signal(BOB, Signal::Offer(TOKEN));
    app.room_signal(CAROL, Signal::Cancel(TOKEN));
    app.room_signal(BOB, Signal::Cancel(OTHER));
    assert_eq!(app.social.count(), 1);
    app.room_signal(BOB, Signal::Cancel(TOKEN));
    assert!(app.social.book.people.is_empty());
    add(&mut app, BOB, TOKEN, Relation::Friend);
    app.room_signal(BOB, Signal::Cancel(TOKEN));
    assert!(app.social.book.people[&BOB].relation == Relation::Friend);
}

#[test]
fn ring_cannot_open_an_audio_device_and_lock_closes_the_private_link() {
    let mut app = friend(test_profile(), BOB, rand::random());
    app.ensure_links();
    app.social.links.get_mut(&BOB).unwrap().connected = true;
    app.direct_signal(BOB, Some(Signal::Ring(77)));
    assert!(app.social.call.is_some());
    app.direct_signal(CAROL, Some(Signal::Answer(77, true)));
    app.direct_signal(BOB, Some(Signal::Answer(77, true)));
    app.direct_signal(BOB, Some(Signal::Hangup(78)));
    assert!(
        app.social
            .call
            .as_ref()
            .is_some_and(|c| c.phase == Phase::Incoming)
    );
    assert!(app.social.audio.is_none() && !app.active_mic());
    app.social.open = true;
    app.lock_media();
    assert!(app.social.links.is_empty() && app.social.call.is_none());
    assert!(!app.social.open && !app.active_mic());
    app.room_signal(CAROL, Signal::Offer(TOKEN));
    assert!(app.social.book.people.is_empty());
}

#[test]
#[ignore = "Uses a silent Windows audio output without opening the microphone"]
fn muted_direct_call_keeps_ptt_blocked_across_room_switches() {
    let mut app = friend(test_profile(), BOB, rand::random());
    app.voice_settings.set_silent(true);
    app.keys.config.ptt = true;
    app.session = Some(Session::start("Test".into(), None));
    app.ensure_links();
    app.social.links.get_mut(&BOB).unwrap().connected = true;
    app.direct_signal(BOB, Some(Signal::Ring(7)));
    app.answer_direct();
    assert!(app.social.audio.is_some(), "{}", app.social.error);
    assert!(!app.active_mic() && app.keys.blocked);
    let original = app.tab_id;
    app.add_room();
    assert!(app.session.is_none() && app.keys.blocked && !app.active_mic());
    app.activate(original);
    assert!(app.session.is_some() && app.keys.blocked && !app.active_mic());
    app.direct_signal(CAROL, Some(Signal::Hangup(7)));
    assert!(app.social.audio.is_some());
    app.direct_signal(BOB, Some(Signal::Hangup(7)));
    assert!(app.social.audio.is_none() && app.social.call.is_none());
}
