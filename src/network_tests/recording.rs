use super::*;

fn hold(viewer: &Session, delayed: bool) {
    let (tx, rx) = std::sync::mpsc::channel();
    viewer
        .tx
        .try_send(Input::HoldRecordingInfo(delayed, tx))
        .unwrap();
    rx.recv_timeout(Duration::from_secs(3)).unwrap();
}

#[test]
fn recording_late_approval_after_timeout_releases_slot_and_allows_retry() {
    let (a, host, code) = open("Autor", None);
    let (b, viewer, _) = open("Divák", Some(&code));
    full(&a, 2);
    full(&b, 2);
    assert!(a.request_share(false, true));
    let Output::Report(Event::State(initial)) = wait(
        &b,
        "permission",
        |o| matches!(o, Output::Report(Event::State(r)) if r.sharing == Some(host) && r.recording.is_some()),
    ) else {
        unreachable!()
    };
    let grant = initial.recording.unwrap().0;
    hold(&b, true);
    let receipt = grant.start(false).unwrap();
    state(&a, "presenter accepted", |r| {
        r.recording_info.recorder == Some(viewer)
    });
    let deadline = Instant::now() + Duration::from_secs(15);
    while receipt.result().is_none() {
        assert!(Instant::now() < deadline, "request did not expire");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(receipt.result().unwrap().contains("nedorazilo včas"));
    assert!(!grant.occupied() && !grant.active());
    hold(&b, false);
    state(&a, "late grant returned", |r| {
        r.recording_info.turn == 1 && r.recording_info.recorder.is_none()
    });
    until("ready for retry", || !grant.occupied());
    assert!(!grant.active() && !grant.take_key());
    grant.start(false).unwrap();
    state(&a, "new click accepted", |r| {
        r.recording_info.turn == 1 && r.recording_info.recorder == Some(viewer)
    });
    until("writer started", || grant.active());
    grant.stop();
    state(&a, "slot released", |r| r.recording_info.turn == 2);
}

#[test]
#[ignore = "Requires BitWave.Media and D3D12, uses synthetic audio and video"]
fn recording_viewer_saves_only_after_manual_start() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let (a, presenter, invite) = open("Autor", None);
    let (b, _, _) = open("Divák", Some(&invite));
    full(&a, 2);
    full(&b, 2);
    assert!(a.request_share(true, true));
    let Output::Report(Event::State(room)) = wait(
        &b,
        "share",
        |o| matches!(o, Output::Report(Event::State(r)) if r.sharing == Some(presenter)),
    ) else {
        unreachable!()
    };
    let info = room.recording_info;
    let rec = room.recording.unwrap().0;
    let mut encoder = crate::video::Compressor::new(crate::video::Quality::default())?;
    let image = crate::video::sample(1920, 1080);
    let mut send = || -> anyhow::Result<()> {
        let mut frame = encoder.encode(&image, true)?;
        let now = crate::metrics::clock::micros();
        if !frame.is_empty() {
            crate::video::stamp(&mut frame, now);
            a.tx.try_send(Input::Screen(frame.into())).unwrap();
        }
        a.tx.try_send(Input::Sound(vec![7; crate::app_sound::BYTES], now))
            .unwrap();
        std::thread::sleep(Duration::from_millis(25));
        Ok(())
    };
    for _ in 0..4 {
        send()?;
    }
    assert!(!rec.active());
    let receipt = rec.start_in(false, Some(dir.path().into())).unwrap();
    until("exclusive permission", || rec.active());
    for _ in 0..16 {
        send()?;
    }
    assert!(rec.active(), "{:?}", rec.status());
    until("writer received first frame", || rec.writing());
    a.set_recording_allowed(&info, false);
    state(&a, "awaiting viewer", |r| r.recording_pending.len() == 1);
    state(&a, "viewer revoked", |r| {
        r.recording_info.revision == 1 && r.recording_pending.is_empty()
    });
    assert!(!rec.allowed() && !rec.active());
    for _ in 0..4 {
        send()?;
    }
    assert!(a.action(Action::Share(false)));
    state(&b, "end", |r| r.sharing.is_none());
    rec.finish();
    assert!(rec.status().1.starts_with("Uloženo"), "{:?}", rec.status());
    let result = receipt.result().unwrap();
    assert!(result.starts_with("Uloženo") && !result.contains(['/', '\\']));
    let files = std::fs::read_dir(dir.path())?.collect::<Result<Vec<_>, _>>()?;
    assert_eq!(files.len(), 1);
    let bytes = std::fs::read(files[0].path())?;
    assert!(bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]));
    assert!(bytes.windows(5).any(|w| w == b"V_AV1"));
    assert!(bytes.windows(5).any(|w| w == b"A_AAC"));
    Ok(())
}

#[test]
#[ignore = "Requires synthetic D3D12 frames and BitWave.Media"]
fn recording_delayed_stop_blocks_new_media_until_confirmation() {
    let (a, presenter, invite) = open("Autor", None);
    let (b, viewer, _) = open("Divák", Some(&invite));
    full(&a, 2);
    full(&b, 2);
    assert!(a.request_share(true, true));
    let Output::Report(Event::State(initial)) = wait(
        &b,
        "permission",
        |o| matches!(o, Output::Report(Event::State(r)) if r.sharing == Some(presenter) && r.recording.is_some()),
    ) else {
        unreachable!()
    };
    let grant = initial.recording.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let receipt = grant.0.start_in(false, Some(dir.path().into())).unwrap();
    state(&a, "armed but waiting", |r| {
        r.recording_info.recorder == Some(viewer) && r.recording_info.waiting
    });
    until("exclusive permission", || grant.0.active());
    let mut enc = crate::video::Compressor::new(crate::video::Quality::default()).unwrap();
    let image = crate::video::sample(1920, 1080);
    let mut send = || {
        for _ in 0..8 {
            let frame = enc.encode(&image, true).unwrap();
            if !frame.is_empty() {
                a.tx.try_send(Input::Screen(frame.into())).unwrap();
            }
            a.tx.try_send(Input::Sound(
                vec![7; crate::app_sound::BYTES],
                crate::metrics::clock::micros(),
            ))
            .unwrap();
            std::thread::sleep(Duration::from_millis(35));
        }
    };
    hold(&b, true);
    a.set_recording_allowed(&initial.recording_info, false);
    state(&a, "fenced", |r| r.recording_pending.contains(&viewer));
    send();
    assert!(grant.0.active());
    assert_eq!(b.track.len(), 0);
    assert!(b.latest.borrow().is_none());
    hold(&b, false);
    state(&a, "confirmed", |r| {
        r.recording_info.revision == 1 && r.recording_pending.is_empty()
    });
    assert!(!grant.0.allowed() && !grant.0.active());
    send();
    until("viewing resumed", || {
        b.track.len() > 0 && b.latest.borrow().is_some()
    });
    grant.0.finish();
    assert!(receipt.result().unwrap().contains("Bez obrazu"));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn recording_missing_confirmation_ends_sharing_without_dropping_the_call() {
    let (a, host, code) = open("Autor", None);
    let (b, viewer, _) = open("Divák", Some(&code));
    full(&a, 2);
    full(&b, 2);
    a.action(Action::Call {
        listening: true,
        mic: false,
    });
    assert!(a.request_share(false, true));
    let Output::Report(Event::State(initial)) = wait(
        &b,
        "permission",
        |o| matches!(o, Output::Report(Event::State(r)) if r.sharing == Some(host) && r.recording.is_some()),
    ) else {
        unreachable!()
    };
    hold(&b, true);
    a.set_recording_allowed(&initial.recording_info, false);
    state(&a, "fenced", |r| r.recording_pending.contains(&viewer));
    state(&a, "timeout", |r| {
        r.sharing.is_none() && r.members[&host].listening
    });
    state(&b, "end", |r| r.sharing.is_none());
    assert!(!initial.recording.unwrap().0.allowed());
}

#[test]
fn recording_live_policy_and_names_follow_writer_state() {
    let (a, host, code) = open("Autor", None);
    let (b, viewer, _) = open("Divák", Some(&code));
    full(&a, 2);
    full(&b, 2);
    let snapshot = |s: &Session, revision: u64, active: Option<Id>| {
        let Output::Report(Event::State(room)) =
            wait(s, &format!("recording status {revision} {active:?}"), |o| {
                matches!(o, Output::Report(Event::State(r)) if r.sharing == Some(host)
                && r.recording_info.revision == revision
                && r.recording_info.recorder == active)
            })
        else {
            unreachable!()
        };
        room
    };
    assert!(a.request_share(false, false));
    let initial = snapshot(&a, 0, None);
    let other = snapshot(&b, 0, None);
    assert!(initial.recording.is_none() && other.recording.is_none());
    b.set_recording_allowed(&other.recording_info, true);
    a.set_recording_allowed(&initial.recording_info, true);
    let enabled = snapshot(&a, 1, None);
    let granted = snapshot(&b, 1, None);
    let local = enabled.recording.as_ref().unwrap();
    let remote = granted.recording.as_ref().unwrap();
    assert!(!local.0.active() && !remote.0.active());
    remote.0.start(false);
    snapshot(&a, 1, Some(viewer));
    until("viewer starts", || remote.0.active());
    assert!(local.0.start(true).is_none());
    assert!(!local.0.active());
    let (c, _, _) = open("Později", Some(&code));
    let late = snapshot(&c, 1, Some(viewer)).recording.unwrap();
    assert!(late.0.start(false).is_none());
    remote.0.stop();
    snapshot(&a, 1, None);
    snapshot(&c, 1, None);
    local.0.start(true).unwrap();
    snapshot(&a, 1, Some(host));
    snapshot(&b, 1, Some(host));
    assert!(local.0.active() && !remote.0.active());
    a.set_recording_allowed(&enabled.recording_info, false);
    for session in [&a, &b, &c] {
        assert!(snapshot(session, 2, None).recording.is_none());
    }
    for grant in [local, remote] {
        assert!(!grant.0.allowed() && !grant.0.active());
    }
    state(&a, "everyone confirmed", |r| {
        r.recording_info.revision == 2 && r.recording_pending.is_empty()
    });
    let disabled = RecordingInfo {
        revision: 2,
        ..initial.recording_info
    };
    a.set_recording_allowed(&disabled, true);
    let fresh = snapshot(&b, 3, None);
    let next = fresh.recording.unwrap();
    assert_ne!(&next, remote);
    assert!(!next.0.active());
    next.0.start(false);
    snapshot(&a, 3, Some(viewer));
    snapshot(&c, 3, Some(viewer));
    drop(b);
    state(&a, "recorder left", |r| {
        !r.members.contains_key(&viewer) && r.recording_info.recorder.is_none()
    });
    let after_disconnect = snapshot(&c, 3, None);
    after_disconnect.recording.unwrap().0.start(false).unwrap();
    state(&a, "reassigned after disconnect", |r| {
        r.recording_info.recorder.is_some()
    });
}

#[test]
fn recording_two_simultaneous_requests_have_only_one_winner_and_no_queue() {
    let (a, host, code) = open("Autor", None);
    let (b, bob, _) = open("Bob", Some(&code));
    let (c, carol, _) = open("Karolína", Some(&code));
    for s in [&a, &b, &c] {
        full(s, 3);
    }
    assert!(a.request_share(false, true));
    let grant = |s: &Session| {
        let Output::Report(Event::State(r)) = wait(
            s,
            "room grant",
            |o| matches!(o, Output::Report(Event::State(r)) if r.sharing == Some(host) && r.recording.is_some()),
        ) else {
            unreachable!()
        };
        r.recording.unwrap().0
    };
    let (local, first, second) = (grant(&a), grant(&b), grant(&c));
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            barrier.wait();
            first.start(true);
        });
        scope.spawn(|| {
            barrier.wait();
            second.start(false);
        });
    });
    let Output::Report(Event::State(room)) = wait(
        &a,
        "one winner",
        |o| matches!(o, Output::Report(Event::State(r)) if r.recording_info.recorder.is_some()),
    ) else {
        unreachable!()
    };
    let (winner, loser, next) = match room.recording_info.recorder.unwrap() {
        id if id == bob => (&first, &second, carol),
        id if id == carol => (&second, &first, bob),
        _ => panic!("presenter did not request recording"),
    };
    until("all see the winner", || {
        winner.active() && loser.occupied() && !loser.requesting()
    });
    assert!(!loser.active() && !loser.take_key() && !local.active());
    assert!(loser.start(false).is_none() && local.start(false).is_none());
    winner.stop();
    until("slot returned", || {
        !loser.occupied() && !winner.occupied() && !local.occupied()
    });
    assert!(!loser.active() && !loser.requesting());
    loser.start(false).unwrap();
    state(&a, "manual handoff", |r| {
        r.recording_info.recorder == Some(next) && r.recording_info.turn == 1
    });
    until("second writer", || loser.active());
    assert!(!winner.active());
}

#[test]
fn recording_turn_rejects_stale_requests_and_non_owner_release() {
    let mut info = RecordingInfo {
        allowed: true,
        ..Default::default()
    };
    assert!(info.apply(1, 0, RecordingAction::Request));
    assert!(!info.apply(2, 0, RecordingAction::Request));
    assert!(!info.apply(2, 0, RecordingAction::Release));
    assert!(!info.apply(2, 0, RecordingAction::Waiting(false)));
    assert!(info.apply(1, 0, RecordingAction::Release));
    assert!(!info.apply(2, 0, RecordingAction::Request));
    assert!(info.apply(2, 1, RecordingAction::Request));
    assert!(!info.apply(2, 0, RecordingAction::Release));
    assert_eq!(info.recorder, Some(2));
}

#[test]
fn recording_permission_belongs_to_one_stream_including_late_viewers() {
    let (a, presenter, invite) = open("Autor", None);
    let (b, _, _) = open("Divák", Some(&invite));
    full(&a, 2);
    full(&b, 2);
    let stream = |session: &Session| {
        let Output::Report(Event::State(room)) = wait(
            session,
            "live",
            |o| matches!(o, Output::Report(Event::State(r)) if r.sharing == Some(presenter)),
        ) else {
            unreachable!()
        };
        room
    };
    assert!(a.request_share(false, false));
    assert!(stream(&a).recording.is_none());
    assert!(stream(&b).recording.is_none());
    assert!(a.action(Action::Share(false)));
    for session in [&a, &b] {
        state(session, "release", |r| r.sharing.is_none());
    }

    assert!(a.request_share(true, true));
    let host = stream(&a).recording.unwrap();
    let viewer = stream(&b).recording.unwrap();
    assert!(host.0.allowed() && viewer.0.allowed());
    assert!(!host.0.active() && !viewer.0.active());
    let (c, _, _) = open("Později", Some(&invite));
    let late = stream(&c).recording.unwrap();
    assert!(late.0.allowed() && !late.0.active());
    viewer.0.start(false);
    assert!(!host.0.active() && !late.0.active());
    assert!(a.action(Action::Share(false)));
    for session in [&a, &b, &c] {
        state(session, "release", |r| {
            r.sharing.is_none() && r.recording.is_none()
        });
    }
    for grant in [&host, &viewer, &late] {
        assert!(!grant.0.allowed() && !grant.0.active());
        grant.0.start(false);
        assert!(!grant.0.take_key());
    }
}
