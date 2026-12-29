use crate::{net::*, room::*};
mod downloads;
mod files;
use std::time::{Duration, Instant};

fn wait(s: &Session, what: &str, mut accept: impl FnMut(&Output) -> bool) -> Output {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        let o =
            s.rx.recv_timeout(end.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|e| panic!("{what}: {e}"));
        if let Output::Failed(e) = &o {
            panic!("{what}: {e}");
        }
        if accept(&o) {
            return o;
        }
    }
}

#[test]
fn room_customization_survives_creator_departure() {
    use custom::*;
    let (a, _, invite) = open("Petr", None);
    let Output::Settings(board) = wait(
        &a,
        "owner",
        |o| matches!(o,Output::Settings(b) if b.owner().is_some()),
    ) else {
        unreachable!()
    };
    let author = board.owner().unwrap();
    let (b, _, _) = open("Eva", Some(&invite));
    full(&a, 2);
    let style = Style {
        title: "Sever".into(),
        banner: Art {
            frames: 1,
            data: vec![44; 288 * 72 * 2],
        },
        ..Default::default()
    };
    a.tx.try_send(Input::Settings(Box::new(
        board.edit(author, Value::Style(style)),
    )))
    .unwrap();
    let check = |s: &Session| {
        wait(
            s,
            "banner",
            |o| matches!(o,Output::Settings(v) if v.owner()==Some(author) && v.style().is_some_and(|s|s.title=="Sever" && s.banner.data.len()==41472)),
        );
    };
    check(&b);
    drop(a);
    state(&b, "left", |r| r.members.len() == 1);
    let (c, _, _) = open("Jan", Some(&invite));
    check(&c);
}

fn action(s: &Session, a: Action) {
    s.tx.try_send(Input::Do(a)).unwrap();
}
fn state(s: &Session, what: &str, check: impl Fn(&Room) -> bool) {
    wait(
        s,
        what,
        |o| matches!(o,Output::Report(Event::State(r)) if check(r)),
    );
}

fn open(name: &str, invite: Option<&str>) -> (Session, Id, String) {
    opened(
        Session::start(name.into(), invite.map(String::from)),
        invite,
    )
}

fn opened(s: Session, invite: Option<&str>) -> (Session, Id, String) {
    let Output::Invite(code) = wait(&s, "invitation", |o| matches!(o, Output::Invite(_))) else {
        unreachable!()
    };
    if let Some(old) = invite {
        assert_eq!(code, old);
    }
    let Output::Report(Event::Welcome(me)) = wait(&s, "identity", |o| {
        matches!(o, Output::Report(Event::Welcome(_)))
    }) else {
        unreachable!()
    };
    (s, me, code)
}
pub(crate) fn full(s: &Session, count: usize) {
    state(s, "full mesh", |r| {
        let complete = r.members.len() == count && r.members.values().all(|m| m.links == count - 1);
        if complete {
            assert_eq!(r.members.values().filter(|m| m.hybrid).count(), count - 1);
        }
        complete
    });
    assert_eq!(stats(s).0, count - 1);
}
pub(crate) fn stats(s: &Session) -> (usize, u64) {
    let (tx, rx) = std::sync::mpsc::channel();
    s.tx.try_send(Input::Stats(tx)).unwrap();
    rx.recv_timeout(Duration::from_secs(3)).unwrap()
}
fn until(label: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(6);
    while !done() {
        assert!(Instant::now() < end, "{label}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "requires OZ_TEST_RELEASE and isolated OZ_TEST_CACHE"]
fn transfer_signed_update() {
    let cache = std::env::var("OZ_TEST_CACHE").unwrap();
    let source = std::env::var("OZ_TEST_RELEASE").unwrap();
    let (h, _, code) = open("Host", None);
    let (a, _, _) = open("Eva", Some(&code));
    full(&a, 2);
    drop(h);
    full(&a, 1);
    let (b, _, _) = open("Ada", Some(&code));
    let (c, _, _) = open("Bob", Some(&code));
    for s in [&a, &b, &c] {
        full(s, 3);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    b.tx.try_send(Input::UpdatePeers(tx)).unwrap();
    let peers = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert_eq!(peers.len(), 2);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let progress = std::sync::Arc::<crate::updates::Progress>::default();
    let offer = rt
        .block_on(crate::updates::check(
            peers.clone(),
            progress.clone(),
            false,
            0,
            true,
        ))
        .unwrap();
    assert!(matches!(offer, crate::updates::Outcome::Offered(_)));
    assert_eq!(progress.bytes.load(std::sync::atomic::Ordering::Acquire), 0);
    let download = rt
        .block_on(crate::updates::check(
            peers,
            progress.clone(),
            true,
            0,
            true,
        ))
        .unwrap();
    assert!(
        matches!(download,crate::updates::Outcome::Stored(v) if v.to_string()==crate::updates::CURRENT)
    );
    assert_eq!(
        progress.bytes.load(std::sync::atomic::Ordering::Acquire),
        std::fs::metadata(&source).unwrap().len()
    );
    assert!(std::fs::read(cache).unwrap() == std::fs::read(source).unwrap());
}

#[test]
fn relay_requires_a_willing_common_member() {
    let (h, helper, code) = open("Petr", None);
    h.tx.try_send(Input::Forward(false)).unwrap();
    let (a, alice, _) = open("Eva", Some(&code));
    let (b, bob, _) = open("Jan", Some(&code));
    for s in [&h, &a, &b] {
        full(s, 3);
    }
    for (s, other) in [(&a, bob), (&b, alice)] {
        s.tx.try_send(Input::BlockDirect(other, true)).unwrap();
    }
    std::thread::sleep(Duration::from_secs(5));
    assert_eq!(stats(&a).0, 1);
    assert_eq!(stats(&b).0, 1);
    assert_eq!(stats(&h).0, 2);
    h.tx.try_send(Input::Forward(true)).unwrap();
    for (s, other) in [(&a, bob), (&b, alice)] {
        state(s, "new helper", |r| {
            r.members.get(&other).is_some_and(|p| p.via == Some(helper))
        });
    }
    h.tx.try_send(Input::Forward(false)).unwrap();
    for (s, other) in [(&a, bob), (&b, alice)] {
        state(s, "last helper disabled", |r| {
            r.members.contains_key(&helper) && !r.members.contains_key(&other)
        });
    }
}

#[test]
fn relay_blocked_pair_failover_and_recovery() {
    // Shared history can race the live message during route changes. Require
    // real-time delivery over the tunnel, with no alternate history source.
    let (h, helper, code) = opened(
        Session::configured("Hana".into(), None, None, false, false, true),
        None,
    );
    assert!(live_only(&code));
    let (a, alice, _) = open("Eva", Some(&code));
    let (b, bob, _) = open("Jan", Some(&code));
    for s in [&h, &a, &b] {
        full(s, 3);
    }
    for (s, other) in [(&a, bob), (&b, alice)] {
        s.tx.try_send(Input::BlockDirect(other, true)).unwrap();
    }
    let via = |s: &Session, other, hop| {
        state(s, "relay", |r| {
            r.members
                .get(&other)
                .is_some_and(|m| m.via == Some(hop) && m.hybrid && r.members[&hop].hybrid)
        })
    };
    via(&a, bob, helper);
    via(&b, alice, helper);
    println!("Blocked A-B connected via H");
    for s in [&a, &b] {
        action(
            s,
            Action::Call {
                listening: true,
                mic: true,
            },
        );
    }
    for s in [&a, &b] {
        state(s, "relay call", |r| {
            r.members.values().filter(|m| m.mic).count() == 2
        });
    }
    a.tx.try_send(Input::Voice(vec![31; VOICE_BYTES])).unwrap();
    until("missing tunneled audio", || b.mixer.first(alice).is_some());
    assert!(h.mixer.first(alice).is_none());
    let chat = |msg: &str| {
        action(&b, Action::Chat(msg.into()));
        wait(
            &a,
            "tunneled chat",
            |o| matches!(o,Output::Post(p) if p.details.sender==Some(bob) && p.body==*msg),
        );
    };
    chat(&"ě".repeat(1450));
    action(&a, Action::ShareWithSound);
    for s in [&a, &b, &h] {
        state(s, "relay share", |r| r.sharing == Some(alice) && r.sound);
    }
    b.tx.try_send(Input::Rename("Janek".into())).unwrap();
    for s in [&a, &b, &h] {
        state(s, "rename over relay during share", |r| {
            r.sharing == Some(alice)
                && r.sound
                && r.members[&bob].name == "Janek"
                && r.members[&bob].mic
        });
    }
    chat("nové jméno přes relay");
    let portrait = vec![91; crate::picture::AVATAR_BYTES];
    b.tx.try_send(Input::Avatar(portrait.clone())).unwrap();
    wait(
        &a,
        "avatar over relay",
        |o| matches!(o,Output::Names(n) if n.avatars().any(|r|r.pixels()==portrait)),
    );
    a.tx.try_send(Input::Sound(vec![12; crate::app_sound::BYTES]))
        .unwrap();
    until("shared sound", || b.track.len() == 240);
    let mut enc = crate::video::Compressor::new(crate::video::Quality::default()).unwrap();
    let raw = crate::video::sample(1920, 1080);
    for _ in 0..6 {
        let frame = enc.encode(&raw, true).unwrap();
        if !frame.is_empty() {
            a.tx.try_send(Input::Screen(frame.into())).unwrap();
        }
        std::thread::sleep(Duration::from_millis(55));
    }
    until("missing relay video", || {
        b.latest.borrow().is_some() && stats(&b).1 > 0
    });
    assert_eq!(b.latest.borrow().as_ref().unwrap().0, alice);
    state(&h, "forwarded packets", |r| r.forwarded_bytes > 0);
    action(&a, Action::Share(false));
    state(&b, "stop share", |r| r.sharing.is_none());
    println!("Chat, microphone, shared sound and screen passed");
    let (d, backup, _) = open("Dana", Some(&code));
    for s in [&a, &b, &d, &h] {
        full(s, 4);
    }
    h.tx.try_send(Input::Forward(false)).unwrap();
    via(&a, bob, backup);
    via(&b, alice, backup);
    chat("druhá cesta");
    println!("Forwarding disabled on H, switched to D");
    h.tx.try_send(Input::Forward(true)).unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    drop(d);
    via(&a, bob, helper);
    via(&b, alice, helper);
    chat("záloha po odchodu");
    println!("D left abruptly, H resumed forwarding");
    for (s, other) in [(&a, bob), (&b, alice)] {
        s.tx.try_send(Input::BlockDirect(other, false)).unwrap();
    }
    for (s, other) in [(&a, bob), (&b, alice)] {
        state(s, "direct path restored", |r| {
            r.members.get(&other).is_some_and(|m| m.via.is_none())
        });
    }
    drop(h);
    for s in [&a, &b] {
        full(s, 2);
    }
    chat("opět přímo");
    println!("Direct connection restored, both helpers gone");
}

#[test]
fn media_reconnect_preserves_mute_audio_and_manual_stop() {
    // All audio is synthetic. No device is opened by either endpoint.
    let (a, alice, code) = open("Alice", None);
    let (b, bob, _) = open("Bob", Some(&code));
    full(&a, 2);
    full(&b, 2);
    let call = |s: &Session, mic| {
        assert!(s.action(Action::Call {
            listening: true,
            mic
        }))
    };
    let block = |blocked| {
        for (s, other) in [(&a, bob), (&b, alice)] {
            s.tx.try_send(Input::BlockDirect(other, blocked)).unwrap();
        }
    };
    let outage = || {
        block(true);
        for s in [&a, &b] {
            state(s, "lost peer", |r| r.reconnecting && r.members.len() == 1);
        }
        assert_eq!(stats(&a).0, 0);
        assert!(a.metrics.video.suspended());
        assert_eq!(b.track.len(), 0);
        assert!(b.mixer.first(alice).is_none());
    };
    let restored = |sharing: bool| {
        block(false);
        for s in [&a, &b] {
            state(s, "restored media", |r| {
                !r.reconnecting
                    && r.members.len() == 2
                    && r.members.values().all(|m| m.links == 1)
                    && r.members[&alice].listening == sharing
                    && !r.members[&alice].mic
                    && r.members[&bob].listening
                    && r.members[&bob].mic
                    && r.sharing == sharing.then_some(alice)
                    && r.sound == sharing
            });
        }
    };
    call(&a, true);
    call(&b, true);
    for s in [&a, &b] {
        state(s, "active call", |r| r.members.values().all(|m| m.mic));
    }
    assert!(a.action(Action::ShareWithSound));
    for s in [&a, &b] {
        state(s, "started sharing", |r| {
            r.sharing == Some(alice) && r.sound
        });
    }
    let voice = |s: &Session| s.tx.try_send(Input::Voice(vec![22; VOICE_BYTES])).unwrap();
    let sound = || {
        a.tx.try_send(Input::Sound(vec![12; crate::app_sound::BYTES]))
            .unwrap()
    };
    voice(&a);
    sound();
    until("initial audio", || {
        b.track.len() > 0 && b.mixer.first(alice).is_some()
    });
    outage();
    // Backpressure on media packets cannot delay mute until after reconnect.
    let full_queue = a.tx.try_reserve_many(a.tx.max_capacity()).unwrap();
    assert_eq!(a.tx.capacity(), 0);
    call(&a, false);
    state(&a, "muted while offline", |r| {
        !r.members[&alice].mic && r.members[&alice].listening
    });
    drop(full_queue);
    restored(true);
    until("resumed broadcaster", || {
        !a.metrics.video.suspended() && a.metrics.video.take_key()
    });
    voice(&a);
    voice(&b);
    sound();
    until("remote voice and shared sound", || {
        b.track.len() > 0 && a.mixer.first(bob).is_some()
    });
    assert!(b.mixer.first(alice).is_none());

    // A migrated path with no link loss also needs a fresh keyframe,
    // while continuing the same call and application sound.
    while b.rx.try_recv().is_ok() {}
    let _ = a.metrics.video.take_key();
    a.tx.try_send(Input::RouteChanged).unwrap();
    until("keyframe on path change", || a.metrics.video.take_key());
    state(&b, "mute on migrated path", |r| {
        r.members.len() == 2
            && r.members[&alice].listening
            && !r.members[&alice].mic
            && r.sharing == Some(alice)
            && r.sound
    });
    // A microphone that was already muted must not switch on at rejoin.
    outage();
    restored(true);
    voice(&a);
    sound();
    until("sound after second outage", || b.track.len() > 0);
    assert!(b.mixer.first(alice).is_none());

    outage();
    let full_queue = a.tx.try_reserve_many(a.tx.max_capacity()).unwrap();
    assert!(a.action(Action::Share(false)));
    assert!(a.action(Action::Call {
        listening: false,
        mic: false
    }));
    state(&a, "stopped while offline", |r| {
        !r.members[&alice].listening && r.sharing.is_none()
    });
    drop(full_queue);
    restored(false);
    assert_eq!(b.track.len(), 0);
    assert!(b.mixer.first(alice).is_none());
}

#[test]
fn media_reconnect_stop_share_keeps_muted_call() {
    reconnect_after_one_stop(Action::Share(false));
}

#[test]
fn media_reconnect_hang_up_keeps_shared_application_audio() {
    reconnect_after_one_stop(Action::Call {
        listening: false,
        mic: false,
    });
}

fn reconnect_after_one_stop(stop: Action) {
    let keep_call = matches!(stop, Action::Share(false));
    let keep_share = !keep_call;
    let (a, alice, code) = open("Alice", None);
    let (b, bob, _) = open("Bob", Some(&code));
    full(&a, 2);
    full(&b, 2);
    for (s, mic) in [(&a, false), (&b, true)] {
        assert!(s.action(Action::Call {
            listening: true,
            mic
        }));
    }
    assert!(a.action(Action::ShareWithSound));
    for s in [&a, &b] {
        state(s, "muted call and sharing", |r| {
            r.members[&alice].listening
                && !r.members[&alice].mic
                && r.members[&bob].mic
                && r.sharing == Some(alice)
                && r.sound
        });
    }

    // Both streams are synthetic. Session never opens a microphone or a window.
    let send_audio = || {
        b.tx.try_send(Input::Voice(vec![22; VOICE_BYTES])).unwrap();
        a.tx.try_send(Input::Sound(vec![12; crate::app_sound::BYTES]))
            .unwrap();
    };
    send_audio();
    until("both audio streams", || {
        a.mixer.first(bob).is_some() && b.track.len() > 0
    });
    let block = |blocked| {
        for (s, other) in [(&a, bob), (&b, alice)] {
            s.tx.try_send(Input::BlockDirect(other, blocked)).unwrap();
        }
    };
    block(true);
    for s in [&a, &b] {
        state(s, "offline", |r| r.reconnecting && r.members.len() == 1);
    }
    assert!(a.mixer.first(bob).is_none());
    assert_eq!(b.track.len(), 0);
    let _ = a.metrics.video.take_key();
    let expected = |r: &Room| {
        r.members[&alice].listening == keep_call
            && !r.members[&alice].mic
            && r.sharing == keep_share.then_some(alice)
            && r.sound == keep_share
    };
    assert!(a.action(stop));
    state(&a, "stopped only one stream while offline", expected);
    block(false);
    for (s, other) in [(&a, bob), (&b, alice)] {
        let mut confirmed = false;
        wait(s, "individual media state restored", |event| {
            let Output::Report(Event::State(r)) = event else {
                return false;
            };
            if r.members.len() != 2 {
                return false;
            }
            confirmed |= r.members[&other].profile.is_some();
            if !confirmed {
                assert!(r.reconnecting, "transport connected before room admission");
                return false;
            }
            !r.reconnecting
                && r.members.values().all(|m| m.links == 1)
                && r.members[&bob].mic
                && expected(r)
        });
    }
    if keep_share {
        until("resumed video after hangup", || {
            !a.metrics.video.suspended() && a.metrics.video.take_key()
        });
    }
    send_audio();
    until("remaining audio stream", || {
        a.mixer.first(bob).is_some() == keep_call && (b.track.len() > 0) == keep_share
    });
}

#[test]
fn full_mesh_media_and_same_invite() {
    let (h, _, code) = open("Petr", None);
    let (a, alice, _) = open("Ada", Some(&code));
    let (b, bob, _) = open("Bob", Some(&code));
    let (c, _, _) = open("Cyril", Some(&code));
    for s in [&h, &a, &b, &c] {
        full(s, 4);
    }
    println!("4 peers, 6 independent links");
    action(&a, Action::Chat("Ahoj!".into()));
    for who in [&h, &a, &b, &c] {
        wait(
            who,
            "chat",
            |o| matches!(o,Output::Post(p) if p.details.sender==Some(alice) && p.name=="Ada" && p.body=="Ahoj!"),
        );
    }
    for s in [&a, &b, &c] {
        action(
            s,
            Action::Call {
                listening: true,
                mic: true,
            },
        );
    }
    for s in [&a, &b, &c] {
        state(s, "call", |r| {
            r.members.values().filter(|m| m.mic).count() == 3
        });
    }
    a.tx.try_send(Input::Voice(vec![42; VOICE_BYTES])).unwrap();
    until("missing PCM", || {
        b.mixer.first(alice).is_some() && c.mixer.first(alice).is_some()
    });
    assert_eq!(b.mixer.first(alice), Some(0x2a2a as f32 / 32768.));
    assert!(h.mixer.first(alice).is_none());
    action(&a, Action::ShareWithSound);
    for s in [&h, &a, &b, &c] {
        state(s, "share", |r| r.sharing == Some(alice) && r.sound);
    }
    action(&b, Action::Share(true));
    wait(&b, "refusal", |o| {
        matches!(o, Output::Report(Event::Notice(_)))
    });
    b.tx.try_send(Input::Screen(vec![9; 256].into())).unwrap();
    b.tx.try_send(Input::Sound(vec![12; crate::app_sound::BYTES]))
        .unwrap();
    a.tx.try_send(Input::Sound(vec![13; crate::app_sound::BYTES]))
        .unwrap();
    let mut enc = crate::video::Compressor::new(crate::video::Quality::default()).unwrap();
    let raw = crate::video::sample(1920, 1080);
    for _ in 0..6 {
        let frame = enc.encode(&raw, true).unwrap();
        if !frame.is_empty() {
            a.tx.try_send(Input::Screen(frame.into())).unwrap();
        }
        std::thread::sleep(Duration::from_millis(32));
    }
    for who in [&h, &b, &c] {
        until("missing frame", || who.latest.borrow().is_some());
        let (id, frame) = who.latest.borrow().clone().unwrap();
        assert_eq!(id, alice);
        assert_eq!(frame.size, [1920, 1080]);
        assert_eq!(who.track.len(), 240);
        let sent = stats(who).1;
        println!("viewer forwarded {sent} bytes");
        assert!(sent > 0);
    }
    drop(h);
    for s in [&a, &b, &c] {
        full(s, 3);
    }
    b.tx.try_send(Input::Voice(vec![24; VOICE_BYTES])).unwrap();
    until("voice after departure", || c.mixer.first(bob).is_some());
    action(&b, Action::Chat("Pokračujeme".into()));
    for s in [&a, &b, &c] {
        wait(
            s,
            "chat after departure",
            |o| matches!(o,Output::Post(p) if p.details.sender==Some(bob)&&p.body=="Pokračujeme"),
        );
    }
    let (d, _, _) = open("Petr", Some(&code));
    for s in [&a, &b, &c, &d] {
        full(s, 4);
    }
    let mut enc2 = crate::video::Compressor::new(crate::video::Quality::default()).unwrap();
    let frame = enc2
        .encode(&crate::video::sample(1920, 1080), true)
        .unwrap();
    a.tx.try_send(Input::Screen(frame.into())).unwrap();
    for s in [&b, &c, &d] {
        until("new viewer", || {
            s.latest
                .borrow()
                .as_ref()
                .is_some_and(|(_, f)| f.size == [1920, 1080])
        });
    }
    drop(a);
    for s in [&b, &c, &d] {
        full(s, 3);
        until("release preview on disconnect", || {
            s.latest.borrow().is_none()
        });
    }
    action(&b, Action::Share(true));
    for s in [&b, &c, &d] {
        state(s, "released", |r| r.sharing == Some(bob) && !r.sound);
    }
    drop(c);
    drop(d);
    state(&b, "last peer", |r| {
        r.members.len() == 1 && r.sharing == Some(bob)
    });
    let (e, _, _) = open("Nový", Some(&code));
    full(&e, 2);
}

#[test]
fn custom_role_revocation_stops_active_screen_on_both_clients() {
    use custom::*;
    let (a, _, invite) = open("Adam", None);
    let Output::Settings(board) = wait(
        &a,
        "signed policy",
        |o| matches!(o,Output::Settings(b) if b.owner().is_some()),
    ) else {
        unreachable!()
    };
    let (b, _, _) = open("Eva", Some(&invite));
    full(&a, 2);
    full(&b, 2);
    action(&b, Action::Share(true));
    for peer in [&a, &b] {
        state(peer, "live", |r| r.sharing.is_some());
    }
    let change = board.edit(
        board.owner().unwrap(),
        Value::Policy(Policy {
            default: 3,
            ..Default::default()
        }),
    );
    a.tx.try_send(Input::Settings(Box::new(change))).unwrap();
    for peer in [&a, &b] {
        state(peer, "role revoked", |r| r.sharing.is_none());
    }
    action(&b, Action::Share(true));
    wait(
        &b,
        "guest blocked",
        |o| matches!(o,Output::Report(Event::Notice(msg)) if msg.contains("Role nepovoluje")),
    );
}

#[test]
fn simultaneous_shares_converge() {
    let (a, _, code) = open("Adam", None);
    let (b, _, _) = open("Bob", Some(&code));
    let (c, _, _) = open("Cyril", Some(&code));
    for s in [&a, &b, &c] {
        full(s, 3);
    }
    for _ in 0..6 {
        action(&a, Action::Share(true));
        action(&b, Action::Share(true));
        let mut winner = None;
        for s in [&a, &b, &c] {
            let Output::Report(Event::State(r)) = wait(
                s,
                "one sharer",
                |o| matches!(o,Output::Report(Event::State(r)) if r.sharing.is_some()),
            ) else {
                unreachable!()
            };
            let name = r.members[&r.sharing.unwrap()].name.clone();
            assert_eq!(winner.get_or_insert(name.clone()), &name);
        }
        let source = if winner.as_deref() == Some("Adam") {
            &a
        } else {
            &b
        };
        action(source, Action::Share(false));
        for s in [&a, &b, &c] {
            state(s, "released", |r| r.sharing.is_none());
        }
    }
}

#[test]
fn ten_members_all_to_all() {
    let (a, _, code) = open("Zero", None);
    let mut group = vec![a];
    for i in 1..CAPACITY {
        group.push(Session::start(format!("user {i}"), Some(code.clone())));
    }
    for member in &group {
        full(member, CAPACITY);
    }
    for (i, s) in group.iter().enumerate() {
        action(s, Action::Chat(format!("hello {i}")));
    }
    for member in &group {
        let mut received = std::collections::BTreeSet::new();
        for _ in 0..CAPACITY {
            let Output::Post(post) = wait(
                member,
                "group chat",
                |o| matches!(o, Output::Post(p) if !p.historical),
            ) else {
                unreachable!()
            };
            assert!(received.insert(post.details.sender.unwrap()));
        }
    }
    println!("10 members, 45 independent links and 100 chat deliveries");
}

#[test]
#[ignore = "requires permission to use multicast on the Windows loopback interface"]
fn discovery_private_saved_and_public_lan_without_approval() {
    use crate::net::{history::Saved, nearby};
    let (a, _, code) = open("Lukáš", None);
    let tag = nearby::room_tag(&code).unwrap();
    // Start the directory before probing the remembered invitation.
    std::thread::sleep(Duration::from_millis(450));
    let browser = nearby::Browser::start(vec![Saved {
        title: "Klub".into(),
        code: code.clone(),
        ..Default::default()
    }]);
    until("saved room not found", || {
        browser.snapshot().known.get(&tag) == Some(&Some(1))
    });
    assert!(browser.snapshot().rooms.is_empty());
    assert_eq!(stats(&a).0, 0);
    let host = Session::configured(
        "Adam".into(),
        None,
        None,
        false,
        false,
        crate::net::RoomOptions::Public {
            title: "Klub".into(),
            live_only: false,
        },
    );
    let Output::Invite(code) = wait(&host, "public code", |o| matches!(o, Output::Invite(_)))
    else {
        unreachable!()
    };
    let public = nearby::room_tag(&code).unwrap();
    until("LAN offer", || {
        browser.snapshot().rooms.contains_key(&public)
    });
    browser.visible(vec![public], 24);
    until("signed live QUIC status", || {
        browser
            .snapshot()
            .rooms
            .get(&public)
            .is_some_and(|r| r.latency.is_some())
    });
    let entry = browser.snapshot().rooms[&public].clone();
    assert_eq!(entry.title(), "Klub");
    assert_eq!(entry.source(), "LAN");
    assert_eq!(entry.count, 1);
    assert!(!browser.snapshot().rooms.contains_key(&tag));
    let b = Session::configured("Jana".into(), None, Some(entry), false, true, false);
    wait(
        &b,
        "public admission",
        |o| matches!(o,Output::Invite(t) if t==&code),
    );
    full(&b, 2);
    full(&host, 2);
    until("LAN occupancy update", || {
        browser
            .snapshot()
            .rooms
            .get(&public)
            .is_some_and(|r| r.count == 2)
    });
    drop(host);
    full(&b, 1);
    until("LAN surviving publisher", || {
        browser
            .snapshot()
            .rooms
            .get(&public)
            .is_some_and(|r| r.count == 1)
    });
    let (other, _, _) = open("Další", Some(&code));
    full(&other, 2);
}

#[test]
#[ignore = "AV1 D3D12 encode and decode hardware"]
fn hardware_av1_repair_over_mesh() {
    use crate::video::{Compressor, Quality, negotiation::Offer};
    let (a, who, code) = open("Zdroj", None);
    let (b, _, _) = open("Divák", Some(&code));
    full(&a, 2);
    full(&b, 2);
    action(&a, Action::Share(true));
    for s in [&a, &b] {
        state(s, "start", |r| r.sharing == Some(who));
    }
    let quality = Quality::default();
    let spec = Offer::new((1920, 1080), quality);
    assert_eq!(a.metrics.video.negotiate(spec), Some(Some(spec)));
    until("initial key", || a.metrics.video.take_key());
    let mut enc = Compressor::new(quality).unwrap();
    let pixels = crate::av1::sample(1920, 1080);
    let send = |data: Vec<u8>| a.tx.try_send(Input::Screen(data.into())).unwrap();
    send(enc.encode(&pixels, true).unwrap());
    until("initial frame", || b.metrics.snapshot().frames == 1);
    let _lost = enc.encode(&pixels, false).unwrap();
    let delta = enc.encode(&pixels, false).unwrap();
    assert_eq!(delta[4] & 1, 0);
    let start = Instant::now();
    send(delta);
    until("keyframe feedback", || a.metrics.video.take_key());
    println!("Repair request after {:?}", start.elapsed());
    assert!(start.elapsed() < Duration::from_secs(1));
    send(enc.encode(&pixels, true).unwrap());
    until("recovered", || b.metrics.snapshot().frames == 2);
    assert!(!b.metrics.snapshot().video_error);
    until("visible", || b.latest.borrow().is_some());
    let last = std::sync::Arc::downgrade(&b.latest.borrow().as_ref().unwrap().1);
    action(&a, Action::Share(false));
    state(&b, "stopped", |r| r.sharing.is_none());
    until("release the last surface", || {
        b.latest.borrow().is_none() && last.upgrade().is_none()
    });
    // Reusing the same peer ID must not reuse the previous decoder state.
    action(&a, Action::Share(true));
    for s in [&a, &b] {
        state(s, "restart", |r| r.sharing == Some(who));
    }
    send(enc.encode(&pixels, true).unwrap());
    until("restarted", || b.latest.borrow().is_some());
}

#[test]
fn klipy_reference_and_reply_survive_history_without_a_file() {
    let (a, _, code) = open("Jan", None);
    let (b, _, _) = open("Eva", Some(&code));
    full(&a, 2);
    full(&b, 2);
    let id = crate::klipy::Id::new(crate::klipy::Kind::Gif, "hello--ktag").unwrap();
    let text = id.message("Na zdraví!");
    action(&a, Action::Chat(text.clone()));
    let Output::Post(original) = wait(
        &b,
        "KLIPY message",
        |o| matches!(o,Output::Post(p) if p.body==text),
    ) else {
        unreachable!()
    };
    assert!(!original.historical && original.image.is_none() && original.details.file.is_none());
    let target = original.details.id;
    let reply = crate::klipy::Id::new(crate::klipy::Kind::Meme, "party")
        .unwrap()
        .message("");
    b.tx.try_send(Input::Change(archive::Change::Reply(
        target,
        reply.clone(),
        None,
    )))
    .unwrap();
    wait(
        &a,
        "KLIPY reply",
        |o| matches!(o,Output::Post(p) if p.details.reply==Some(target) && p.body==reply && p.image.is_none()),
    );
    let (c, _, _) = open("Tom", Some(&code));
    wait(
        &c,
        "KLIPY history",
        |o| matches!(o,Output::Post(p) if p.historical && p.details.reply==Some(target) && p.body==reply && p.image.is_none() && p.details.file.is_none()),
    );
}

#[test]
fn markdown_utf8_limit_survives_transfer_edit_and_history() {
    let (a, _, code) = open("Jan", None);
    let (b, _, _) = open("Eva", Some(&code));
    full(&a, 2);
    full(&b, 2);
    let text = "😀".repeat(crate::room::CHAT_LIMIT);
    action(&a, Action::Chat(text.clone()));
    let Output::Post(original) = wait(
        &b,
        "long post",
        |o| matches!(o,Output::Post(p) if p.body==text && p.details.markdown),
    ) else {
        unreachable!()
    };
    let edited = format!("  \n**{}**\n\t", "🙂".repeat(crate::room::CHAT_LIMIT - 9));
    let id = original.details.id;
    a.tx.try_send(Input::Change(archive::Change::Edit(id, edited.clone())))
        .unwrap();
    wait(
        &b,
        "long edit",
        |o| matches!(o,Output::Post(p) if p.details.id == id && p.body==edited),
    );
    let (c, _, _) = open("Tom", Some(&code));
    wait(
        &c,
        "long history",
        |o| matches!(o,Output::Post(p) if p.historical && p.details.id == id && p.details.markdown && p.body==edited),
    );
}

#[test]
fn receipts_group_revision_delivery_and_read() {
    use crate::net::receipts::{Event as Notice, Receipt, Revision};
    let (a, _, code) = open("Jana", None);
    let (b, _, _) = open("Petr", Some(&code));
    let (c, _, _) = open("Eva", Some(&code));
    full(&a, 3);
    full(&b, 3);
    full(&c, 3);
    action(&a, Action::Chat("Verze A".into()));
    let Output::Receipt(Notice::Dispatch {
        revision,
        targets,
        queued,
        ..
    }) = wait(&a, "dispatch", |o| {
        matches!(o, Output::Receipt(Notice::Dispatch { .. }))
    })
    else {
        unreachable!()
    };
    assert!(queued);
    assert_eq!(targets.len(), 2);
    let receive = |s: &Session, version: &str| {
        let Output::Post(p) = wait(
            s,
            version,
            |o| matches!(o,Output::Post(p) if p.body==version),
        ) else {
            unreachable!()
        };
        p
    };
    let p = receive(&b, "Verze A");
    let q = receive(&c, "Verze A");
    assert_eq!(Revision::of(&p), revision);
    assert!(p.details.receipt_due && q.details.receipt_due);
    let ack = |s: &Session, r, read| {
        s.tx.try_send(Input::Confirm(
            p.key,
            vec![Receipt {
                revision: r,
                read,
                at: None,
            }],
            false,
        ))
        .unwrap()
    };
    let expect = |name: &str, r, read| {
        let Output::Receipt(Notice::Confirmed((key, n), v)) = wait(&a, "peer receipt", |o| {
            matches!(o, Output::Receipt(Notice::Confirmed(..)))
        }) else {
            unreachable!()
        };
        assert_eq!(n, name);
        assert!(targets.contains(&(key, n)));
        assert_eq!(
            v,
            vec![Receipt {
                revision: r,
                read,
                at: None
            }]
        );
    };
    ack(&b, revision, false);
    expect("Petr", revision, false);
    ack(&c, revision, true);
    expect("Eva", revision, true);
    a.tx.try_send(Input::Change(archive::Change::Edit(
        revision.id,
        "Verze B".into(),
    )))
    .unwrap();
    let edit = receive(&b, "Verze B");
    assert!(edit.details.receipt_due);
    let next = Revision::of(&edit);
    assert_ne!(revision, next);
    ack(&b, revision, true);
    ack(&b, next, false);
    expect("Petr", next, false);
}
#[test]
fn signed_chat_after_author_leaves() {
    let (a, _, code) = open("Jana", None);
    action(&a, Action::Chat("Ahoj 😀".into()));
    wait(
        &a,
        "self",
        |o| matches!(o,Output::Post(p) if p.body=="Ahoj 😀"),
    );
    let (b, _, _) = open("Petr", Some(&code));
    full(&a, 2);
    let Output::Post(archived) = wait(
        &b,
        "history",
        |o| matches!(o,Output::Post(p) if p.historical && p.body=="Ahoj 😀"),
    ) else {
        unreachable!()
    };
    assert!(!archived.mine);
    let gif = std::sync::Arc::new(crate::picture::fixture(true));
    a.tx.try_send(Input::Image("Tanec".into(), gif.clone()))
        .unwrap();
    wait(
        &b,
        "live gif",
        |o| matches!(o,Output::Post(p) if !p.mine && !p.historical && p.image.as_ref()==Some(&gif) && p.key==archived.key),
    );
    drop(a);
    state(&b, "alone", |r| r.members.len() == 1);
    let (c, _, _) = open("Eva", Some(&code));
    let mut text = false;
    let mut image = false;
    wait(&c, "forwarded signed history", |o| {
        if let Output::Post(p) = o {
            assert!(p.historical && !p.mine && p.key == archived.key && p.name == "Jana");
            text |= p.body == "Ahoj 😀";
            image |= p.body == "Tanec" && p.image.as_ref() == Some(&gif);
        }
        text && image
    });
}

#[test]
fn edits_replies_reactions_and_deletion_converge() {
    use archive::{Change, Post};
    fn change(s: &Session, op: Change) {
        s.tx.try_send(Input::Change(op)).unwrap();
    }
    fn read(s: &Session, label: &str, test: impl Fn(&Post) -> bool) -> Post {
        let Output::Post(p) = wait(s, label, |o| matches!(o,Output::Post(p) if test(p))) else {
            unreachable!()
        };
        p
    }
    let (a, _, code) = open("Jana", None);
    let (b, _, _) = open("Petr", Some(&code));
    full(&a, 2);
    full(&b, 2);
    action(&a, Action::Chat("První".into()));
    let orig = read(&b, "original", |p| p.body == "První");
    let id = orig.details.id;
    assert!(!orig.details.editable);
    change(&b, Change::Delete(id));
    wait(&b, "not author", |o| matches!(o, Output::ChatError(_)));
    change(&b, Change::Reply(id, "Souhlasím".into(), None));
    let reply = read(&a, "reply", |p| p.details.reply == Some(id))
        .details
        .id;
    change(&b, Change::React(reply, "👍".into()));
    change(&a, Change::React(reply, "👍".into()));
    for peer in [&a, &b] {
        let post = read(peer, "two reactions", |p| {
            p.details.id == reply && p.details.counts[16] == 2
        });
        assert_eq!(post.details.selected, 1 << 16);
    }
    change(&a, Change::React(reply, "👍".into()));
    read(&b, "removed reaction", |p| {
        p.details.id == reply && p.details.counts[16] == 1
    });
    change(&b, Change::React(id, archive::PIN.into()));
    read(&a, "pinned by peer", |p| {
        p.details.id == id && p.details.pin() == Some(false)
    });
    change(&a, Change::Edit(id, "Opraveno".into()));
    read(&b, "edit", |p| {
        p.details.id == id && p.details.revision == 1 && p.body == "Opraveno"
    });
    let (c, _, _) = open("Eva", Some(&code));
    let mut parent = false;
    let mut child = false;
    wait(&c, "history with reply and edit", |o| {
        if let Output::Post(p) = o {
            assert!(p.historical && !p.mine);
            parent |= p.details.id == id && p.body == "Opraveno" && p.details.pin() == Some(false);
            child |=
                p.details.reply == Some(id) && p.details.counts[16] == 1 && p.details.selected == 0;
        }
        parent && child
    });
    change(&c, Change::React(id, archive::PIN.into()));
    read(&b, "two pins", |p| {
        p.details.id == id && p.details.extra == vec![(archive::PIN.into(), 2, true)]
    });
    change(&b, Change::React(id, archive::PIN.into()));
    read(&c, "still pinned", |p| {
        p.details.id == id && p.details.extra == vec![(archive::PIN.into(), 1, true)]
    });
    change(&c, Change::React(id, archive::PIN.into()));
    read(&a, "unpinned", |p| {
        p.details.id == id && p.details.revision == 1 && p.details.pin().is_none()
    });
    change(&a, Change::React(reply, "👍🏽".into()));
    read(&b, "Windows emoji", |p| {
        p.details.id == reply && p.details.extra == vec![("👍🏽".to_owned(), 1, false)]
    });
    change(&a, Change::Delete(id));
    for peer in [&b, &c] {
        read(peer, "signed delete", |p| {
            p.details.id == id && p.details.deleted && p.body.is_empty()
        });
    }
    drop(a);
    state(&b, "author departed", |r| r.members.len() == 2);
    let (d, _, _) = open("Lenka", Some(&code));
    read(&d, "deletion forwarded", |p| {
        p.details.id == id && p.historical && p.details.deleted
    });
}

#[test]
fn live_only_excludes_old_text_edits_and_photos() {
    let a = Session::configured("Jan".into(), None, None, false, false, true);
    let Output::Invite(code) = wait(&a, "ticket", |o| matches!(o, Output::Invite(_))) else {
        unreachable!()
    };
    assert!(live_only(&code));
    let portrait = vec![118; crate::picture::AVATAR_BYTES];
    a.tx.try_send(Input::Avatar(portrait.clone())).unwrap();
    action(&a, Action::Chat("dříve".into()));
    let Output::Post(old) = wait(&a, "early", |o| matches!(o, Output::Post(_))) else {
        unreachable!()
    };
    let gif = std::sync::Arc::new(crate::picture::fixture(true));
    a.tx.try_send(Input::Image("původní".into(), gif.clone()))
        .unwrap();
    wait(&a, "early photo", |o| matches!(o, Output::Post(_)));
    let (b, _, _) = open("Eva", Some(&code));
    full(&a, 2);
    a.tx.try_send(Input::Change(archive::Change::Edit(
        old.details.id,
        "upraveno".into(),
    )))
    .unwrap();
    action(&a, Action::Chat("teď".into()));
    a.tx.try_send(Input::Image("nový".into(), gif.clone()))
        .unwrap();
    let mut text = false;
    let mut photo = false;
    let mut profile = false;
    wait(&b, "live only", |o| {
        if let Output::Names(n) = o {
            profile |= n.avatars().any(|r| r.pixels() == portrait);
        }
        if let Output::Post(p) = o {
            assert!(!p.historical && ["teď", "nový"].contains(&p.body.as_str()));
            text |= p.body == "teď";
            photo |= p.body == "nový" && p.image.as_ref() == Some(&gif);
        }
        text && photo && profile
    });
    b.tx.try_send(Input::Browse(archive::Direction::Older((
        u64::MAX,
        [255; 32],
    ))))
    .unwrap();
    let Output::Page(result) = wait(&b, "local page", |e| matches!(e, Output::Page(_))) else {
        unreachable!()
    };
    let p = result.unwrap();
    assert_eq!(p.posts.len(), 2);
    assert!(
        !p.older
            && p.posts
                .iter()
                .all(|p| ["teď", "nový"].contains(&p.body.as_str()))
    );
    let end = Instant::now() + Duration::from_secs(3);
    while let Ok(o) =
        b.rx.recv_timeout(end.saturating_duration_since(Instant::now()))
    {
        assert!(!matches!(o, Output::Post(_)));
    }
}

#[test]
fn signed_graph_converges_after_founder_leaves() {
    fn checkpoint(s: &Session) -> [u8; 32] {
        let Output::Ledger(status) = wait(
            s,
            "DAG",
            |o| matches!(o,Output::Ledger(l) if l.missing==0 && l.confirmed==2 && l.events>=4),
        ) else {
            unreachable!()
        };
        status.checkpoint
    }
    let (a, _, code) = open("Eva", None);
    assert!(!live_only(&code));
    let (b, _, _) = open("Jan", Some(&code));
    full(&a, 2);
    action(&a, Action::Chat("jedna".into()));
    action(&b, Action::Chat("dvě".into()));
    let first = checkpoint(&a);
    assert_eq!(first, checkpoint(&b));
    drop(a);
    full(&b, 1);
    let (c, _, _) = open("Anna", Some(&code));
    assert_eq!(first, checkpoint(&c));
}

#[test]
#[ignore = "large local QUIC catch-up"]
fn mesh_17k_ordered_catchup() {
    let (a, _, code) = open("Jana", None);
    a.tx.try_send(Input::SeedGraph(17_000)).unwrap();
    let Output::Ledger(expected) = wait(
        &a,
        "signed history",
        |e| matches!(e,Output::Ledger(l) if l.events>17_000),
    ) else {
        unreachable!()
    };
    let (b, _, _) = open("Petr", Some(&code));
    let mut negotiated = false;
    let Output::Ledger(actual) = wait(&b, "DAG4 catchup", |e| {
        if let Output::Ledger(l) = e {
            assert!(!l.older);
            negotiated |= l.remaining > 0;
            return l.events == expected.events && l.missing == 0;
        }
        if let Output::ChatError(e) = e {
            panic!("{e}");
        }
        false
    }) else {
        unreachable!()
    };
    assert!(negotiated);
    assert_eq!(expected.checkpoint, actual.checkpoint);
    action(&a, Action::Chat("Po synchronizaci".into()));
    wait(
        &b,
        "live after sync",
        |o| matches!(o,Output::Post(p) if p.body=="Po synchronizaci"),
    );
    wait(
        &b,
        "verified live",
        |o| matches!(o,Output::Ledger(l) if l.confirmed==1 && l.missing==0),
    );
}

#[test]
#[ignore = "full segment recovery over local QUIC"]
fn repair_from_online_member() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _, code) = open("Adam", None);
    a.tx.try_send(Input::SeedGraph(4100)).unwrap();
    let Output::Ledger(expected) = wait(
        &a,
        "signed",
        |e| matches!(e,Output::Ledger(l) if l.events>4100),
    ) else {
        unreachable!()
    };
    let (b, _, _) = open("Eva", Some(&code));
    wait(
        &b,
        "synced",
        |e| matches!(e,Output::Ledger(l) if l.checkpoint==expected.checkpoint),
    );
    b.tx.try_send(Input::DamageGraph(dir.path().join("archive.dpapi")))
        .unwrap();
    wait(
        &b,
        "broken",
        |e| matches!(e,Output::Ledger(l) if l.repairing.is_some()),
    );
    wait(
        &b,
        "repair",
        |e| matches!(e,Output::Ledger(l) if l.repairing.is_none() && l.checkpoint==expected.checkpoint && l.missing==0),
    );
    action(&b, Action::Chat("zase funguje".into()));
    wait(
        &a,
        "after repair",
        |e| matches!(e,Output::Post(p) if p.body=="zase funguje"),
    );
}

#[test]
fn older_pages_over_mesh_after_scroll() {
    let (a, _, code) = open("Eva", None);
    let mut ids = std::collections::BTreeSet::new();
    let gif = std::sync::Arc::new(crate::picture::fixture(true));
    for i in 0..153 {
        if i == 2 {
            a.tx.try_send(Input::Image("zpráva 2".into(), gif.clone()))
                .unwrap();
        } else {
            action(&a, Action::Chat(format!("zpráva {i}")));
        }
        let Output::Post(p) = wait(&a, "self", |e| matches!(e, Output::Post(_))) else {
            unreachable!()
        };
        ids.insert((p.stamp, p.details.id));
    }
    let target = *ids.iter().nth(32).unwrap();
    let (reply, rx) = std::sync::mpsc::channel();
    a.tx.try_send(Input::Scan(archive::Scan {
        before: Some(target),
        reply,
    }))
    .unwrap();
    let batch = rx.recv_timeout(Duration::from_secs(8)).unwrap().unwrap();
    assert_eq!(batch.posts.len(), archive::PAGE);
    assert!(
        batch.older
            && batch
                .posts
                .iter()
                .all(|p| p.image.is_none() && (p.stamp, p.details.id) < target)
    );
    a.tx.try_send(Input::Browse(archive::Direction::At(target)))
        .unwrap();
    let Output::Page(result) = wait(&a, "jump to hit", |o| matches!(o, Output::Page(_))) else {
        unreachable!()
    };
    let selected = result.unwrap();
    assert!(selected.newer && selected.older);
    assert!(
        selected
            .posts
            .iter()
            .any(|p| (p.stamp, p.details.id) == target)
    );
    let (b, _, _) = open("Jan", Some(&code));
    let mut cursors = std::collections::BTreeSet::new();
    while cursors.len() < archive::PAGE {
        let Output::Post(p) = wait(&b, "latest", |e| matches!(e, Output::Post(_))) else {
            unreachable!()
        };
        assert!(p.image.is_none());
        cursors.insert((p.stamp, p.details.id));
    }
    assert_eq!(cursors.first(), ids.iter().rev().nth(archive::PAGE - 1));
    let mut image = false;
    for _ in 0..10 {
        let before = *cursors.first().unwrap();
        b.tx.try_send(Input::Browse(archive::Direction::Older(before)))
            .unwrap();
        let Output::Page(result) = wait(&b, "older", |e| matches!(e, Output::Page(_))) else {
            unreachable!()
        };
        let page = result.unwrap();
        assert!(!page.posts.is_empty() && page.posts.len() <= archive::PAGE);
        for p in page.posts {
            assert!(p.historical && p.body.starts_with("zpráva"));
            if p.body == "zpráva 2" {
                assert_eq!(p.image.as_ref(), Some(&gif));
                image = true;
            }
            assert!(cursors.insert((p.stamp, p.details.id)));
        }
        if !page.older {
            break;
        }
    }
    assert!(image);
    assert_eq!(cursors, ids);
    let pivot = *ids.first().unwrap();
    b.tx.try_send(Input::Browse(archive::Direction::Newer(pivot)))
        .unwrap();
    let Output::Page(result) = wait(&b, "newer", |e| matches!(e, Output::Page(_))) else {
        unreachable!()
    };
    let p = result.unwrap();
    assert!(p.newer);
    assert_eq!(
        p.posts
            .iter()
            .map(|p| (p.stamp, p.details.id))
            .collect::<Vec<_>>(),
        ids.into_iter()
            .skip(1)
            .take(archive::PAGE)
            .collect::<Vec<_>>()
    );
}

#[test]
fn permanent_room_cold_start_and_offline_branches() {
    let (founder, _, code) = open("Zakladatel", None);
    drop(founder);
    let restart = |name: &str| {
        let s = Session::configured(name.into(), Some(code.clone()), None, false, true, false);
        wait(
            &s,
            "unchanged invitation",
            |e| matches!(e,Output::Invite(v) if *v==code),
        );
        state(&s, "local replica", |r| r.members.len() == 1);
        s
    };
    let a = restart("Jan");
    for i in 0..57 {
        action(&a, Action::Chat(format!("offline {i}")));
        wait(
            &a,
            "signed offline",
            |o| matches!(o,Output::Post(p) if p.mine),
        );
    }
    let b = restart("Eva");
    action(&b, Action::Chat("druhá větev".into()));
    wait(
        &b,
        "second branch",
        |o| matches!(o,Output::Post(p) if p.mine),
    );
    let checkpoint = |s: &Session| {
        let Output::Ledger(status) = wait(
            s,
            "DAG and all offline bodies",
            |o| matches!(o,Output::Ledger(l) if l.missing==0 && l.records==58 && l.confirmed==58 && !l.syncing),
        ) else {
            unreachable!()
        };
        status.checkpoint
    };
    assert_eq!(checkpoint(&a), checkpoint(&b));
    drop(a);
    state(&b, "last member", |r| r.members.len() == 1);
    action(&b, Action::Chat("po odpojení".into()));
    wait(
        &b,
        "continue offline",
        |o| matches!(o,Output::Post(p) if p.body=="po odpojení"),
    );
    let c = restart("Anna");
    wait(
        &c,
        "continued sync",
        |o| matches!(o,Output::Post(p) if p.body=="po odpojení"),
    );
}

#[test]
fn live_nickname_signed_chat_late_join_and_conflict() {
    let (a, alice, code) = open("Alice", None);
    let (b, bob, _) = open("Bob", Some(&code));
    let (c, _, _) = open("Cyril", Some(&code));
    for s in [&a, &b, &c] {
        full(s, 3);
    }
    let read = |s: &Session, body: &str, name: &str| {
        let Output::Post(p) = wait(s, body, |o| matches!(o,Output::Post(p) if p.body==body)) else {
            unreachable!()
        };
        assert_eq!(p.name, name);
        assert_eq!(p.details.sender, Some(alice));
        p.key
    };
    action(&a, Action::Chat("před změnou".into()));
    let key = read(&b, "před změnou", "Alice");
    for invalid in ["  ", "bOB", "Ne\nplatné", "0123456789012345678901234"] {
        a.tx.try_send(Input::Rename(invalid.into())).unwrap();
        wait(&a, "reject invalid nickname", |o| {
            matches!(o, Output::ChatError(_))
        });
    }
    a.tx.try_send(Input::Rename("  Ája  ".into())).unwrap();
    state(&a, "local rename", |r| r.members[&alice].name == "Ája");
    action(&a, Action::Chat("po změně".into()));
    for s in [&b, &c] {
        state(s, "remote rename", |r| {
            r.members[&alice].name == "Ája" && r.members[&bob].name == "Bob"
        });
        assert_eq!(read(s, "po změně", "Ája"), key);
    }
    let (late, _, _) = open("Dana", Some(&code));
    state(&late, "new member sees renamed profile", |r| {
        r.members.len() == 4
            && r.members.values().all(|m| m.links == 3)
            && r.members.get(&alice).is_some_and(|m| m.name == "Ája")
    });
    for s in [&a, &b, &c] {
        full(s, 4);
    }
    b.tx.try_send(Input::Rename("ája".into())).unwrap();
    wait(&b, "reject duplicate after rename", |o| {
        matches!(o, Output::ChatError(_))
    });
    a.tx.try_send(Input::Rename("ÁJA".into())).unwrap();
    for s in [&a, &b, &c, &late] {
        state(s, "case change", |r| r.members[&alice].name == "ÁJA");
    }
    action(&a, Action::Chat("pro všechny".into()));
    for s in [&b, &c, &late] {
        assert_eq!(read(s, "pro všechny", "ÁJA"), key);
    }
}

#[test]
fn nickname_offline_and_simultaneous_claims() {
    let (a, alice, code) = open("A", None);
    a.tx.try_send(Input::Rename("Eva".into())).unwrap();
    state(&a, "rename alone", |r| r.members[&alice].name == "Eva");
    let (b, bob, _) = open("B", Some(&code));
    full(&a, 2);
    state(&b, "renamed before join", |r| {
        r.members.len() == 2
            && r.members.values().all(|m| m.links == 1)
            && r.members[&alice].name == "Eva"
    });
    for s in [&a, &b] {
        s.tx.try_send(Input::Rename("Společné".into())).unwrap();
    }
    let outcome = |s: &Session, id: Id| {
        let o = wait(s, "name race", |o| {
            matches!(o, Output::ChatError(_))
                || matches!(o,Output::Report(Event::State(r)) if r.members[&id].name=="Společné")
        });
        !matches!(o, Output::ChatError(_))
    };
    let won_a = outcome(&a, alice);
    let won_b = outcome(&b, bob);
    assert!(!(won_a && won_b));
    for s in [&a, &b] {
        action(
            s,
            Action::Call {
                listening: true,
                mic: true,
            },
        );
    }
    for s in [&a, &b] {
        state(s, "same names on both clients after race", |r| {
            r.members.values().all(|m| m.mic)
                && r.members[&alice].name == if won_a { "Společné" } else { "Eva" }
                && r.members[&bob].name == if won_b { "Společné" } else { "B" }
        });
    }
}

#[test]
fn signed_name_reaches_late_reader_after_author_left() {
    let (a, alice, code) = open("Eliška", None);
    let (b, _, _) = open("B", Some(&code));
    full(&a, 2);
    full(&b, 2);
    action(&a, Action::Chat("původní podpis".into()));
    let Output::Post(original) = wait(
        &b,
        "original",
        |o| matches!(o,Output::Post(p) if p.body=="původní podpis"),
    ) else {
        unreachable!()
    };
    let author = original.key;
    a.tx.try_send(Input::Rename("Ela".into())).unwrap();
    wait(
        &b,
        "signed name",
        |o| matches!(o,Output::Names(names) if names.get(&author)==Some("Ela")),
    );
    let image = crate::picture::avatar(&crate::picture::fixture(false)).unwrap();
    a.tx.try_send(Input::Avatar(image.clone())).unwrap();
    wait(
        &b,
        "signed portrait",
        |o| matches!(o,Output::Names(p) if p.avatar(&author).is_some_and(|r|r.pixels()==image)),
    );
    drop(a);
    state(&b, "author left", |r| !r.members.contains_key(&alice));
    let (c, _, _) = open("Nový", Some(&code));
    let (mut name, mut avatar, mut post) = (false, false, false);
    wait(
        &c,
        "profile and original document from remaining participant",
        |o| {
            match o {
                Output::Names(names) => {
                    name |= names.get(&author) == Some("Ela");
                    avatar |= names.avatar(&author).is_some_and(|r| r.pixels() == image);
                }
                Output::Post(p) if p.details.id == original.details.id => {
                    assert_eq!(p.key, author);
                    assert_eq!(p.name, "Eliška");
                    post = true;
                }
                _ => {}
            }
            name && avatar && post
        },
    );
}

#[test]
fn avatar_replacement_and_removal_converge_during_call() {
    let (a, alice, code) = open("Ada", None);
    let (b, _, _) = open("B", Some(&code));
    let (c, _, _) = open("C", Some(&code));
    for s in [&a, &b, &c] {
        full(s, 3);
    }
    action(
        &a,
        Action::Call {
            listening: true,
            mic: true,
        },
    );
    action(&a, Action::Chat("před obrázkem".into()));
    let mut keys = vec![];
    for s in [&a, &b, &c] {
        state(s, "authenticated profile", |r| {
            r.members[&alice].mic && r.members[&alice].profile.is_some()
        });
        let Output::Post(post) = wait(
            s,
            "original",
            |o| matches!(o,Output::Post(p) if p.body=="před obrázkem"),
        ) else {
            unreachable!()
        };
        keys.push(post.key);
    }
    assert!(keys.iter().all(|k| k == &keys[0]));
    for pixels in [
        crate::picture::avatar(&crate::picture::fixture(true)).unwrap(),
        crate::picture::avatar(&crate::picture::fixture(false)).unwrap(),
        vec![],
    ] {
        a.tx.try_send(Input::Avatar(pixels.clone())).unwrap();
        for s in [&a, &b, &c] {
            wait(
                s,
                "avatar change",
                |o| matches!(o,Output::Names(p) if p.avatar(&keys[0]).is_some_and(|r|r.pixels()==pixels)),
            );
            assert_eq!(stats(s).0, 2);
        }
    }
    action(&a, Action::Chat("po odebrání".into()));
    wait(
        &c,
        "still signed by same key",
        |o| matches!(o,Output::Post(p) if p.key==keys[0] && p.body=="po odebrání"),
    );
}

#[test]
fn hybrid_status_three_members_and_departure() {
    let (a, me, code) = open("Alice", None);
    let (b, _, _) = open("Bob", Some(&code));
    let (c, _, _) = open("Cyril", Some(&code));
    for session in [&a, &b, &c] {
        state(session, "mutual PQ reports", |room| {
            room.members.len() == 3 && room.other_pairs() == 1 && room.reported_pairs == 1
        });
    }
    drop(c);
    state(&a, "discard stale PQ reports", |r| {
        r.members.len() == 2 && r.reported_pairs == 0 && r.hybrid_links(me) == (1, 1)
    });
}

#[test]
fn detached_gif_reloads_from_another_member() {
    let (a, _, code) = open("Eva", None);
    let (b, _, _) = open("Petr", Some(&code));
    full(&a, 2);
    let gif = std::sync::Arc::new(crate::picture::fixture(true));
    a.tx.try_send(Input::Image("Tanec".into(), gif.clone()))
        .unwrap();
    let Output::Post(original) = wait(
        &b,
        "received",
        |o| matches!(o,Output::Post(p) if p.image.as_ref()==Some(&gif)),
    ) else {
        unreachable!()
    };
    let id = original.details.id;
    b.tx.try_send(Input::AgeAttachments).unwrap();
    wait(
        &b,
        "evicted",
        |o| matches!(o,Output::Evicted(ids) if ids==&[id]),
    );
    b.tx.try_send(Input::Attachment(id)).unwrap();
    wait(
        &b,
        "redownloaded",
        |o| matches!(o,Output::Post(p) if p.details.id==id && p.historical && p.image.as_ref()==Some(&gif) && !p.details.missing_image),
    );
}

#[test]
fn history_page_uses_one_measured_transfer() {
    let (a, _, code) = open("Eva", None);
    for i in 0..archive::PAGE {
        action(&a, Action::Chat(format!("Položka {i}")));
        wait(&a, "self", |o| matches!(o, Output::Post(_)));
    }
    let (b, _, _) = open("Petr", Some(&code));
    let Output::Ledger(status) = wait(
        &b,
        "history stats",
        |o| matches!(o,Output::Ledger(l) if l.storage.traffic.objects>=archive::PAGE as u64),
    ) else {
        unreachable!()
    };
    let t = status.storage.traffic;
    assert_eq!(t.batches, 1);
    assert_eq!(t.objects, archive::PAGE as u64);
    assert!(t.bytes > 0 && t.avoided > 0 && !t.elapsed.is_zero());
    eprintln!(
        "QUIC batch {} objects, {} bytes, {:?} incl. verification",
        t.objects, t.bytes, t.elapsed
    );
}

#[test]
fn merkle_groups_forwarded_after_author_leaves() {
    let (a, _, code) = open("Jana", None);
    a.tx.try_send(Input::SeedGraph(65)).unwrap();
    let Output::Ledger(expected) = wait(
        &a,
        "signed groups",
        |o| matches!(o,Output::Ledger(l) if l.storage.groups==2),
    ) else {
        unreachable!()
    };
    let (b, _, _) = open("Petr", Some(&code));
    let check = |o: &Output| matches!(o,Output::Ledger(l) if l.storage.groups==2 && l.storage.waiting==0 && l.checkpoint==expected.checkpoint);
    wait(&b, "received groups", check);
    drop(a);
    state(&b, "alone", |r| r.members.len() == 1);
    let (c, _, _) = open("Eva", Some(&code));
    wait(&c, "forwarded groups", check);
}

#[test]
fn permanent_proofs_across_three_peers() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, _, code) = open("Jana", None);
    for i in 0..32 {
        action(&a, Action::Chat(format!("Historie {i}")));
        wait(&a, "signed post", |o| matches!(o, Output::Post(_)));
    }
    a.tx.try_send(Input::PruneTest(tmp.path().join("a.dpapi")))
        .unwrap();
    let Output::Ledger(expected) = wait(
        &a,
        "permanent",
        |o| matches!(o,Output::Ledger(l) if l.storage.permanent==1),
    ) else {
        unreachable!()
    };
    let (b, _, _) = open("Petr", Some(&code));
    let check = |o: &Output| matches!(o,Output::Ledger(l) if l.storage.permanent==1 && l.checkpoint==expected.checkpoint && l.storage.traffic.objects>=24);
    wait(&b, "compact history", check);
    drop(a);
    state(&b, "alone", |r| r.members.len() == 1);
    let (c, _, _) = open("Eva", Some(&code));
    wait(&c, "forwarded compact history", check);
}

#[test]
fn password_room_rejects_wrong_password_before_offline_open_and_keeps_saved_access() {
    let options = |pass: &str| RoomOptions::Password {
        password: zeroize::Zeroizing::new(pass.into()),
        live_only: true,
    };
    let pass = "heslo pouze pro místní test";
    let (a, _, local) = opened(
        Session::configured("Jan".into(), None, None, false, false, options(pass)),
        None,
    );
    let code = a.invitation(&local).unwrap();
    assert!(live_only(&code));
    for (invite, opt) in [
        (code.clone(), options("chybná fráze k testu")),
        (code.clone(), RoomOptions::Private(false)),
        (local.clone(), RoomOptions::Private(false)),
    ] {
        let bad = Session::configured("Eva".into(), Some(invite), None, false, true, opt);
        assert!(matches!(
            bad.rx.recv_timeout(Duration::from_secs(8)),
            Ok(Output::Failed(_))
        ));
    }
    let (b, _, saved) = opened(
        Session::configured(
            "Eva".into(),
            Some(code.clone()),
            None,
            false,
            false,
            options(pass),
        ),
        Some(&local),
    );
    full(&b, 2);
    full(&a, 2);
    drop(a);
    full(&b, 1);
    let (c, _, _) = opened(
        Session::configured(
            "Jan".into(),
            Some(saved),
            None,
            false,
            false,
            RoomOptions::Saved,
        ),
        Some(&local),
    );
    full(&c, 2);
    full(&b, 2);
    // Every copy gets a fresh nonce. Verify the same room and access instead.
    let renewed = c.invitation(&local).unwrap();
    assert!(renewed != code);
    let (d, _, _) = opened(
        Session::configured(
            "Lukáš".into(),
            Some(renewed),
            None,
            false,
            false,
            options(pass),
        ),
        Some(&local),
    );
    full(&d, 3);
}

#[test]
fn epoch_rotation_notifies_online_peers_and_disconnects() {
    use zeroize::Zeroizing;
    let pass = "První heslo sítě 54";
    let options = || RoomOptions::Password {
        password: Zeroizing::new(pass.into()),
        live_only: false,
    };
    let (a, _, local) = opened(
        Session::configured("Jan".into(), None, None, false, false, options()),
        None,
    );
    let code = a.invitation(&local).unwrap();
    let (b, _, _) = opened(
        Session::configured("Eva".into(), Some(code), None, false, false, options()),
        Some(&local),
    );
    full(&a, 2);
    full(&b, 2);
    action(&a, Action::Chat("Zpráva před změnou".into()));
    wait(
        &b,
        "message",
        |o| matches!(o,Output::Post(p) if p.body=="Zpráva před změnou"),
    );
    wait(
        &a,
        "confirmed",
        |o| matches!(o,Output::Ledger(l) if l.events>=2 && !l.syncing && l.missing==0),
    );
    let info = epoch::info(&local).unwrap();
    a.tx.try_send(Input::Rotate(epoch::Request {
        expected: info.expected,
        password: Zeroizing::new("Další heslo sítě 54".into()),
        transfer: None,
    }))
    .unwrap();
    let Output::Rotated(next) = wait(&a, "rotation", |o| matches!(o, Output::Rotated(_))) else {
        unreachable!()
    };
    let later = epoch::info(&next).unwrap();
    assert_eq!(later.log.len(), 2);
    assert_ne!(info.expected, later.expected);
    assert_eq!(identity::room_id(&next), identity::room_id(&local));
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        if let Output::Failed(reason) =
            b.rx.recv_timeout(end.saturating_duration_since(Instant::now()))
                .unwrap()
        {
            assert!(reason.contains("Vlastník změnil přístup"), "{reason}");
            break;
        }
    }
}
