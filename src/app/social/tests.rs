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
fn auto_away_uses_windows_idle_without_saving_it_or_changing_the_note() {
    let mut app = room(1);
    let ctx = Context::default();
    assert!(app.save_presence(Presence::Online, None, Some("Pracuji".into())));
    app.update_auto_away(&ctx, Some(299));
    assert_eq!(app.social.effective_status(), Presence::Online);
    app.update_auto_away(&ctx, Some(300));
    assert_eq!(app.social.book.status, Presence::Online);
    assert_eq!(
        app.roster_info(&app.room.members[&1]).presence,
        Some(Presence::Away)
    );
    assert_eq!(
        app.social.presence(),
        Signal::Presence(Presence::Away, "Pracuji".into())
    );
    assert!(!app.alerts.quiet);
    app.update_auto_away(&ctx, None);
    assert_eq!(app.social.effective_status(), Presence::Away);
    app.update_auto_away(&ctx, Some(0));
    assert_eq!(app.social.effective_status(), Presence::Online);
}

#[test]
fn auto_away_respects_manual_states_and_rechecks_after_quiet_timer() {
    let mut app = room(1);
    let ctx = Context::default();
    for status in [Presence::Away, Presence::Busy, Presence::Invisible] {
        assert!(app.save_presence(Presence::Online, None, None));
        app.update_auto_away(&ctx, Some(301));
        assert!(app.save_presence(status, None, Some("Pauza".into())));
        for idle in [0, 900] {
            app.update_auto_away(&ctx, Some(idle));
            assert!(!app.social.auto_away);
            assert_eq!(app.social.effective_status(), status);
            assert_eq!(app.alerts.quiet, status == Presence::Busy);
        }
    }
    assert_eq!(
        app.social.presence(),
        Signal::Presence(Presence::Invisible, String::new())
    );
    assert!(app.save_presence(Presence::Online, None, None));
    app.update_auto_away(&ctx, Some(300));
    assert!(app.start_quiet(Some(1)));
    assert_eq!(
        app.social.book.quiet_timer.unwrap().resume,
        Presence::Online
    );
    app.check_quiet_timer(&ctx);
    app.update_auto_away(&ctx, Some(301));
    assert_eq!(app.social.effective_status(), Presence::Away);
    assert!(!app.alerts.quiet);
}

#[test]
fn auto_away_respects_custom_timeout_and_own_presentation() {
    let mut app = room(1);
    let ctx = Context::default();
    app.preferences.auto_away.minutes = 1;
    app.room.sharing = Some(2);
    app.update_auto_away(&ctx, Some(60));
    assert_eq!(app.social.effective_status(), Presence::Away);
    app.room.sharing = app.me;
    app.update_auto_away(&ctx, Some(61));
    assert_eq!(app.social.effective_status(), Presence::Online);
    app.preferences.auto_away.keep_online = false;
    app.update_auto_away(&ctx, Some(62));
    assert_eq!(app.social.effective_status(), Presence::Away);
    app.preferences.auto_away.enabled = false;
    app.update_auto_away(&ctx, Some(63));
    assert_eq!(app.social.effective_status(), Presence::Online);
}

#[test]
fn quiet_timer_survives_note_edits_and_restores_the_original_state_after_restart() {
    let mut app = room(1);
    let ctx = Context::default();
    assert!(app.save_presence(Presence::Invisible, None, None));
    let now = chrono::Utc::now().timestamp();
    assert!(app.start_quiet(Some(now + 900)));
    assert!(app.start_quiet(Some(now + 3600)));
    let timer = app.social.book.quiet_timer.unwrap();
    assert_eq!(timer.resume, Presence::Invisible);
    assert!(app.save_presence(Presence::Busy, Some(timer), Some("Na cestě".into())));
    app.check_quiet_timer(&ctx);
    assert!(app.alerts.quiet);
    let mut restarted = room(1);
    restarted.social.book = app.social.book.clone();
    restarted.social.book.quiet_timer.as_mut().unwrap().until = now - 1;
    restarted.social.loaded = true;
    restarted.load_social();
    restarted.check_quiet_timer(&ctx);
    assert_eq!(restarted.social.book.status, Presence::Invisible);
    assert_eq!(restarted.social.book.note, "Na cestě");
    assert_eq!(restarted.social.book.quiet_timer, None);
    assert!(!restarted.alerts.quiet);
    assert_eq!(
        restarted.social.presence(),
        Signal::Presence(Presence::Invisible, String::new())
    );
}

#[test]
fn manual_status_and_unlimited_quiet_cancel_the_previous_deadline() {
    let mut app = room(1);
    let ctx = Context::default();
    assert!(app.start_quiet(Some(1)));
    assert!(app.save_presence(Presence::Away, None, None));
    app.check_quiet_timer(&ctx);
    assert_eq!(app.social.book.status, Presence::Away);
    assert_eq!(app.social.book.quiet_timer, None);
    assert!(app.start_quiet(Some(1)));
    assert!(app.start_quiet(None));
    app.check_quiet_timer(&ctx);
    assert!(app.alerts.quiet);
    assert_eq!(app.social.book.quiet_timer, None);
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

fn connected_friends() -> (BitWave, BitWave, Profile, Profile) {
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

    (alice, bob, ka, kb)
}

#[test]
fn auto_away_announces_each_transition_to_a_connected_friend() {
    let (mut alice, mut bob, _, kb) = connected_friends();
    let ctx = Context::default();
    for (idle, state) in [(300, Presence::Away), (0, Presence::Online)] {
        alice.update_auto_away(&ctx, Some(idle));
        assert!(alice.social.links[&kb].announced.is_none());
        poll_pair(&mut alice, &mut bob, |_, b| {
            b.presence == Some((state, String::new()))
        });
        let announced = alice.social.links[&kb].announced;
        assert!(announced.is_some());
        alice.update_auto_away(&ctx, Some(idle));
        assert_eq!(alice.social.links[&kb].announced, announced);
    }
}

#[test]
fn receipts_private_opt_in_visible_only() {
    use crate::net::receipts::Revision;
    let (mut a, mut b, ka, kb) = connected_friends();
    assert!(
        a.social.links[&kb]
            .session
            .action(Action::Chat("Zpráva pro B".into()))
    );
    poll_pair(&mut a, &mut b, |x, y| {
        x.messages.len() == 1
            && y.messages.len() == 1
            && x.delivery.counts(Revision::of(&x.messages[0])) == (0, 1, 1)
    });
    let r = Revision::of(&a.social.links[&kb].messages[0]);
    b.preferences.chat.receipts.read = true;
    b.quick_message(ka);
    b.alerts.focused = false;
    let ctx = Context::default();
    for i in 0..28 {
        b.alerts.focused = i >= 14;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(rect(0., 0., 1024., 750.)),
                time: Some(i as f64 / 10.),
                focused: i >= 14,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| b.people_page(ui));
            },
        );
        if i == 13 {
            assert!(!b.social.links[&ka].delivery.has_pending());
        }
    }
    assert!(b.social.links[&ka].delivery.has_pending());
    poll_pair(&mut a, &mut b, |x, _| x.delivery.counts(r) == (1, 1, 1));
}
#[test]
fn file_transfer_in_private_chat() {
    use crate::files::Job;
    let (mut alice, mut bob, ka, kb) = connected_friends();
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("poznámky.txt");
    let dst = dir.path().join("přijato.txt");
    let data = "Jen pro tebe.".as_bytes();
    std::fs::write(&src, data).unwrap();
    let chat = alice.social.links.get_mut(&kb).unwrap();
    chat.draft = "Soukromá příloha".into();
    chat.stage_file(src);
    chat.confirm_file();
    let attachments::Attachment::Transfer { job, .. } = std::mem::take(&mut chat.attachment) else {
        panic!("{}", chat.problem);
    };
    poll_pair(&mut alice, &mut bob, |_, b| {
        !job.active() && (job.failed() || b.messages.iter().any(|m| m.details.file.is_some()))
    });
    job.result().unwrap().unwrap();
    let chat = &bob.social.links[&ka];
    let post = chat
        .messages
        .iter()
        .find(|m| m.details.file.is_some())
        .unwrap();
    let id = post.details.id;
    assert_eq!(post.body, "Soukromá příloha");
    let file = post.details.file.as_deref().unwrap();
    assert!(!file.expired());
    assert!(!file.validity_label().is_empty());
    let job = Job::download(&chat.session, id, dst.clone(), file).unwrap();
    poll_pair(&mut alice, &mut bob, |_, _| !job.active());
    job.result().unwrap().unwrap();
    assert_eq!(std::fs::read(&dst).unwrap(), data);
    assert!(alice.chat.is_empty() && bob.chat.is_empty());
    alice.social.links[&kb]
        .session
        .tx
        .try_send(crate::net::Input::Change(
            crate::net::archive::Change::StopSharing(id),
        ))
        .unwrap();
    poll_pair(&mut alice, &mut bob, |_, b| {
        b.messages.iter().any(|m| {
            m.details.id == id
                && m.details.file.is_none()
                && !m.details.deleted
                && m.body.contains("Soukromá příloha")
        })
    });
    assert_eq!(std::fs::read(&dst).unwrap(), data);
    alice.social.links[&kb]
        .session
        .tx
        .try_send(crate::net::Input::Change(
            crate::net::archive::Change::Delete(id),
        ))
        .unwrap();
    poll_pair(&mut alice, &mut bob, |_, b| {
        b.messages
            .iter()
            .any(|m| m.details.id == id && m.details.deleted)
    });
}

#[test]
fn file_queue_in_private_chat_preserves_the_pending_upload_and_caption() {
    let (mut alice, mut bob, ka, kb) = connected_friends();
    let dir = tempfile::tempdir().unwrap();
    for (index, name) in ["A.txt", "B.txt"].into_iter().enumerate() {
        let src = dir.path().join(name);
        std::fs::write(&src, name).unwrap();
        let job =
            crate::files::Job::upload(&alice.social.links[&kb].session, src, name.into(), None)
                .unwrap();
        poll_pair(&mut alice, &mut bob, |_, b| {
            !job.active() && (job.failed() || b.messages.len() > index && b.downloads_bound)
        });
        job.result().unwrap().unwrap();
    }

    let chat = bob.social.links.get_mut(&ka).unwrap();
    chat.stage_file(dir.path().join("A.txt"));
    chat.draft = "Rozepsaný popisek".into();
    for post in &chat.messages {
        let file = post.details.file.as_deref().unwrap();
        let target = dir.path().join(format!("staženo-{}", file.name));
        chat.downloads
            .enqueue(post.details.id, file, target)
            .unwrap();
        assert!(chat.downloads.has(post.details.id));
    }
    let a = dir.path().join("staženo-A.txt");
    let b = dir.path().join("staženo-B.txt");
    poll_pair(&mut alice, &mut bob, |_, _| a.exists() && b.exists());
    assert_eq!(std::fs::read(a).unwrap(), b"A.txt");
    assert_eq!(std::fs::read(b).unwrap(), b"B.txt");
    let chat = &bob.social.links[&ka];
    assert!(matches!(
        chat.attachment,
        attachments::Attachment::Pending { .. }
    ));
    assert_eq!(chat.draft, "Rozepsaný popisek");
    assert!(alice.social.links[&kb].downloads.is_empty());
}

#[test]
fn friends_exchange_private_messages_presence_and_typing_separately_from_the_room() {
    let (mut alice, mut bob, ka, kb) = connected_friends();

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

    alice.quick_message(kb);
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
fn thumbnail_can_decline_a_call_without_opening_audio() {
    let mut app = friend(test_profile(), BOB, rand::random());
    app.ensure_links();
    app.social.links.get_mut(&BOB).unwrap().connected = true;
    app.direct_signal(BOB, Some(Signal::Ring(77)));
    assert!(app.social.call.is_some());
    // The friend fixture starts with a private desktop.
    app.test_thumbnail_click(6);
    assert!(app.social.call.is_some());
    app.alerts.protect_notices(false);
    app.test_thumbnail_click(6);
    assert!(app.social.call.is_none() && app.social.audio.is_none());
    assert!(!app.active_mic());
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
    app.alerts.protect_notices(false);
    app.direct_signal(BOB, Some(Signal::Ring(7)));
    app.test_thumbnail_click(2);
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
