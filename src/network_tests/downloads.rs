//! Test the scheduler with real signed offers, not mocked completion events.
use super::{full, open, until, wait};
use crate::{
    files::{CHUNK, Downloads, Job, Meta, store::queue_store},
    net::{Output, Session, archive::Hash},
};
use eframe::egui::Context;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

struct Offer {
    id: Hash,
    meta: Box<Meta>,
    source: PathBuf,
    target: PathBuf,
}

fn contents(n: u8) -> Vec<u8> {
    vec![n; 2 * CHUNK + 97]
}

fn send(a: &Session, b: &Session, dir: &Path, n: u8) -> Offer {
    let name = format!("source-{n}.bin");
    let source = dir.join(&name);
    fs::write(&source, contents(n)).unwrap();
    let job = Job::upload(a, source.clone(), String::new(), None).unwrap();
    until("signed offer", || !job.active());
    job.result().unwrap().unwrap();
    let Output::Post(offer) = wait(
        b,
        "remote file",
        |o| matches!(o, Output::Post(p) if p.details.file.as_ref().is_some_and(|f| f.name == name)),
    ) else {
        unreachable!()
    };
    Offer {
        id: offer.details.id,
        meta: offer.details.file.unwrap(),
        source,
        target: dir.join(format!("received-{n}.bin")),
    }
}

fn drive(q: &mut Downloads, s: &Session, done: impl Fn(&Downloads) -> bool) {
    let ctx = Context::default();
    let start = Instant::now();
    loop {
        q.tick(s, &ctx, true);
        if done(q) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(15), "queue stalled");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn held(q: &Downloads, id: Hash) -> bool {
    q.job(id)
        .is_some_and(|job| job.active() && job.test_bytes() == CHUNK as u64)
}

#[test]
fn file_queue_parallel_pause_cancel_and_restore_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _, code) = open("Autor", None);
    let (b, _, _) = open("Bára", Some(&code));
    full(&a, 2);
    full(&b, 2);
    let offers: [_; 4] = std::array::from_fn(|i| send(&a, &b, dir.path(), i as u8 + 1));
    let [first, second, third, fourth] = offers.each_ref().map(|offer| offer.id);
    // Synthetic, per-test storage key. Never open a saved user's room queue.
    let (scope, owner) = (first, offers[0].meta.token);
    let mut q = Downloads::default();
    q.bind(scope, owner, true);
    for o in &offers {
        q.enqueue(o.id, &o.meta, o.target.clone()).unwrap();
        q.hold_after(o.id, 1);
    }
    drive(&mut q, &b, |q| {
        [first, second, third].iter().all(|&id| held(q, id))
    });
    assert!(q.has(fourth) && q.job(fourth).is_none());
    let job = q.job(first).unwrap();
    job.pause();
    job.hold_after(0);
    drive(&mut q, &b, |q| held(q, fourth));
    assert!(q.has(first) && held(&q, second) && held(&q, third));

    q.cancel(second);
    q.job(third).unwrap().hold_after(0);
    drive(&mut q, &b, |q| !q.has(second) && !q.has(third));
    assert_eq!(fs::read(&offers[2].target).unwrap(), contents(3));
    q.interrupt();
    drop(q);

    // In a real restart the OS releases all exclusive handles before relaunch.
    let parts: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "bwpart"))
        .collect();
    assert_eq!(parts.len(), 3);
    until("partial handles released", || {
        parts.iter().all(|p| fs::File::open(p).is_ok())
    });
    let rows = queue_store::load(scope, owner).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|r| r.id == first && r.paused));
    assert!(rows.iter().any(|r| r.id == fourth && !r.paused));

    // The only sender can no longer supply either first block. The recovered
    // downloads must use the verified prefix at each original destination.
    for offer in [&offers[0], &offers[3]] {
        fs::OpenOptions::new()
            .write(true)
            .open(&offer.source)
            .unwrap()
            .write_all(&[0])
            .unwrap();
    }
    let mut restored = Downloads::default();
    restored.bind(scope, owner, true);
    assert!(!restored.has(second) && !restored.has(third));
    drive(&mut restored, &b, |q| !q.has(fourth));
    assert_eq!(fs::read(&offers[3].target).unwrap(), contents(4));
    assert!(restored.has(first) && !offers[0].target.exists());
    restored.resume(first);
    drive(&mut restored, &b, |q| !q.has(first));
    assert_eq!(fs::read(&offers[0].target).unwrap(), contents(1));
    assert!(!offers[1].target.exists());
    assert!(queue_store::load(scope, owner).unwrap().is_empty());
    restored.clear().unwrap();
}

#[test]
fn file_queue_reconnect_restarts_only_interrupted_work() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _, code) = open("Autor", None);
    let (b, _, _) = open("Bára", Some(&code));
    full(&a, 2);
    full(&b, 2);
    let offer = send(&a, &b, dir.path(), 5);
    let id = offer.id;
    let mut q = Downloads::default();
    q.bind(id, offer.meta.token, true);
    q.enqueue(id, &offer.meta, offer.target.clone()).unwrap();
    q.hold_after(id, 1);
    drive(&mut q, &b, |q| held(q, id));
    let ctx = Context::default();
    q.tick(&b, &ctx, false);
    assert!(q.has(id) && !offer.target.exists());
    assert!(q.job(id).is_none());
    q.hold_after(id, 0);
    drive(&mut q, &b, |q| !q.has(id));
    assert_eq!(fs::read(&offer.target).unwrap(), contents(5));
    assert!(queue_store::load(id, offer.meta.token).unwrap().is_empty());
    q.clear().unwrap();
}

#[test]
fn file_queue_retries_unavailable_source_without_user_action() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _, code) = open("Autor", None);
    let (b, _, _) = open("Bára", Some(&code));
    let (c, _, _) = open("Cyril", Some(&code));
    for peer in [&a, &b, &c] {
        full(peer, 3);
    }
    let offer = send(&a, &b, dir.path(), 6);
    let id = offer.id;
    wait(
        &c,
        "signed offer",
        |event| matches!(event,Output::Post(p) if p.details.id==id),
    );
    let replica = Job::download(&c, id, dir.path().join("seed.bin"), &offer.meta).unwrap();
    until("complete replica", || !replica.active());
    replica.result().unwrap().unwrap();
    drop(a);
    full(&b, 2);
    full(&c, 2);
    c.lock_media();
    let mut q = Downloads::default();
    q.bind(id, offer.meta.token, false);
    q.enqueue(id, &offer.meta, offer.target.clone()).unwrap();
    // No accessible provider, even though the UI still sees a connected room.
    drive(&mut q, &b, |q| q.job(id).is_none());
    assert!(q.has(id) && !offer.target.exists());
    c.unlock_media();
    drive(&mut q, &b, |q| !q.has(id));
    assert_eq!(fs::read(offer.target).unwrap(), contents(6));
}

#[test]
fn file_queue_terminal_conditions_and_explicit_leave_do_not_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _, code) = open("Autor", None);
    let (b, _, _) = open("Bára", Some(&code));
    full(&a, 2);
    full(&b, 2);
    let offer = send(&a, &b, dir.path(), 7);
    let next = send(&a, &b, dir.path(), 8);
    let (scope, owner) = (offer.id, offer.meta.token);
    let mut q = Downloads::default();
    q.bind(scope, owner, true);
    fs::write(&offer.target, b"existing").unwrap();
    q.enqueue(offer.id, &offer.meta, offer.target.clone())
        .unwrap();
    assert!(
        q.enqueue(offer.id, &offer.meta, next.target.clone())
            .is_err()
    );
    assert!(
        q.enqueue(next.id, &next.meta, offer.target.clone())
            .is_err()
    );
    q.enqueue(next.id, &next.meta, next.target.clone()).unwrap();
    q.hold_after(next.id, 1);
    drive(&mut q, &b, |q| !q.has(offer.id) && held(q, next.id));
    assert!(q.job(offer.id).unwrap().failed());
    assert_eq!(fs::read(&offer.target).unwrap(), b"existing");
    assert_eq!(queue_store::load(scope, owner).unwrap().len(), 1);
    q.clear().unwrap();
    assert!(q.is_empty());
    assert!(queue_store::load(scope, owner).unwrap().is_empty());
}

#[test]
fn file_queue_process_exit_preserves_verified_prefix() {
    use std::{os::windows::process::CommandExt, process::Command};
    const CHILD: &str = "BITWAVE_QUEUE_PROCESS_TEST";
    // The test harness normally creates fresh identities in every new
    // session. Use one fixed storage binding in a private temporary profile.
    let scope = [74; 32];
    let owner = [91; 32];
    if let Some(stage) = std::env::var_os(CHILD) {
        let home = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
        let mut q = Downloads::default();
        q.bind(scope, owner, true);
        if stage == "download" {
            let (a, _, code) = open("Autor", None);
            let (b, _, _) = open("Bára", Some(&code));
            full(&a, 2);
            full(&b, 2);
            let offer = send(&a, &b, &home, 9);
            q.enqueue(offer.id, &offer.meta, offer.target).unwrap();
            q.hold_after(offer.id, 1);
            drive(&mut q, &b, |q| held(q, offer.id));
            // No Queue/Session/Partial destructors, save-on-exit or shutdown.
            std::process::exit(78);
        }
        let records = queue_store::load(scope, owner).unwrap();
        assert_eq!(records.len(), 1);
        let r = &records[0];
        assert!(q.has(r.id) && !r.paused && !r.path.exists());
        assert_eq!(r.path, home.join("received-9.bin"));
        let data = contents(9);
        let hashes: Vec<Hash> = data
            .chunks(CHUNK)
            .map(|part| {
                ring::digest::digest(&ring::digest::SHA256, part)
                    .as_ref()
                    .try_into()
                    .unwrap()
            })
            .collect();
        let partial =
            crate::files::partial::Partial::open(&r.path, &r.meta, &hashes, || Ok(()), |_| {})
                .unwrap();
        assert_eq!(partial.next(), 1);
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let test = concat!(
        module_path!(),
        "::file_queue_process_exit_preserves_verified_prefix"
    )
    .split_once("::")
    .unwrap()
    .1;
    for (stage, code) in [("download", 78), ("recover", 0)] {
        let out = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--nocapture"])
            .env(CHILD, stage)
            .env("LOCALAPPDATA", tmp.path())
            .creation_flags(0x0800_0000)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(code),
            "{} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
