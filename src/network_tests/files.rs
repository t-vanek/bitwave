use super::*;
use crate::files::{self, Job, Meta};
use std::fs;

fn finish(job: Job) -> Result<String, String> {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(result) = job.result() {
            return result;
        }
        assert!(Instant::now() < end, "file job timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}
#[test]
fn file_transfer_signed_history_resume_and_delete() {
    use archive::Change;
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("Žlutá data 📦.bin");
    let dst = dir.path().join("uloženo.bin");
    let data: Vec<_> = (0..files::CHUNK * 6 + 139)
        .map(|i| (i % 251) as u8)
        .collect();
    fs::write(&src, &data).unwrap();
    let (a, _, code) = open("Jana", None);
    let (b, _, _) = open("Petr", Some(&code));
    full(&a, 2);
    full(&b, 2);
    action(&b, Action::Chat("Podklady".into()));
    let Output::Post(asked) = wait(
        &a,
        "question",
        |o| matches!(o,Output::Post(p) if p.body=="Podklady"),
    ) else {
        unreachable!()
    };
    let caption = "  **Odpověď**\n\n\tčau  ";
    finish(Job::upload(&a, src.clone(), caption.into(), Some(asked.details.id)).unwrap()).unwrap();
    let Output::Post(offer) = wait(
        &b,
        "file",
        |o| matches!(o,Output::Post(p) if p.details.file.is_some()),
    ) else {
        unreachable!()
    };
    assert_eq!(offer.body, caption);
    assert!(offer.details.markdown);
    assert_eq!(offer.details.reply, Some(asked.details.id));
    let meta = offer.details.file.unwrap();
    let files::Validity::Until(end) = meta.validity else {
        panic!("default expiry")
    };
    assert!((86_390_000..=86_400_000).contains(&(end - offer.stamp)));
    let id = offer.details.id;
    assert!(!dst.exists());
    assert_eq!(meta.size, data.len() as u64);
    assert_eq!(meta.name, "Žlutá data 📦.bin");
    let download =
        |s: &Session, info: &Meta| finish(Job::download(s, id, dst.clone(), info).unwrap());
    let mut stale = meta.clone();
    stale.hash[0] ^= 1;
    assert!(download(&b, &stale).is_err());
    a.tx.try_send(Input::Change(Change::Edit(id, "Opraveno".into())))
        .unwrap();
    wait(
        &b,
        "caption",
        |o| matches!(o,Output::Post(p) if p.body=="Opraveno" && p.details.id==id && p.details.file.as_ref()==Some(&meta)),
    );
    // A new member receives the signed descriptor, never the source path or bytes.
    let (c, _, _) = open("Karel", Some(&code));
    full(&c, 3);
    wait(
        &c,
        "history",
        |o| matches!(o,Output::Post(p) if p.historical && p.details.file.as_ref()==Some(&meta) && p.body=="Opraveno"),
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    a.lock_media();
    assert!(download(&c, &meta).is_err());
    a.unlock_media();
    let mut changed = data.clone();
    changed[files::CHUNK * 3 + 9] ^= 1;
    fs::write(&src, &changed).unwrap();
    assert!(download(&b, &meta).is_err());
    assert!(!dst.exists());
    let partial = fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .find(|e| e.path() != src)
        .expect("resumable file");
    assert_eq!(partial.metadata().unwrap().len(), 3 * files::CHUNK as u64);
    fs::write(&src, &data).unwrap();
    download(&b, &meta).unwrap();
    assert_eq!(fs::read(&dst).unwrap(), data);
    assert!(download(&c, &meta).is_err());
    assert_eq!(fs::read(&dst).unwrap(), data);
    fs::remove_file(&dst).unwrap();
    download(&c, &meta).unwrap();
    assert_eq!(fs::read(&dst).unwrap(), data);
    fs::remove_file(&dst).unwrap();
    a.tx.try_send(Input::Change(Change::Delete(id))).unwrap();
    wait(
        &b,
        "delete",
        |o| matches!(o,Output::Post(p) if p.details.id==id && p.details.deleted && p.details.file.is_none()),
    );
    assert!(download(&b, &meta).is_err());
    assert!(!dst.exists() && src.exists());
    assert!(room_files(&b).is_empty());
}
#[test]
fn file_descriptor_limits() {
    let mut m = Meta {
        validity: Default::default(),
        name: "Videa z hor.zip".into(),
        size: (100 << 30) + 7,
        hash: [1; 32],
        token: [2; 32],
        root: [3; 32],
    };
    assert_eq!(m.blocks(), 102401);
    assert_eq!(m.chunk_len(102399), Some(files::CHUNK));
    assert_eq!(m.chunk_len(102400), Some(7));
    assert_eq!(m.chunk_len(102401), None);
    assert_eq!(Meta::decode(&m.encode("").unwrap()).unwrap().0, m);
    m.size = (4 << 40) + 7;
    assert_eq!(m.block_size(), 2 * files::CHUNK);
    assert_eq!(m.chunk_len(m.blocks() - 1), Some(7));
    assert_eq!(Meta::decode(&m.encode("").unwrap()).unwrap().0, m);
    m.size = (1u64 << 35) + 7;
    assert_eq!(m.chunk_len(32768), Some(7));
    let text = m.encode(" poznámka\nřádek ").unwrap();
    assert_eq!(Meta::decode(&text), Some((m.clone(), " poznámka\nřádek ")));
    // Spaces in the caption are signed content. The header remains canonical.
    assert!(Meta::decode(&(m.encode("").unwrap() + " ")).is_none());
    let max = "😀".repeat(crate::room::CHAT_LIMIT);
    let at_limit = m.encode(&max).unwrap();
    assert_eq!(Meta::decode(&at_limit).unwrap().1, max);
    assert!(m.encode(&(max + "a")).is_err());
    m.size = 0;
    assert_eq!(m.chunk_len(0), Some(0));
    assert_eq!(m.chunk_len(1), None);
    m.size = 32_736 << 30;
    assert_eq!(m.block_size(), files::WINDOW_BYTES);
    assert_eq!(m.chunk_len(m.blocks() - 1), Some(files::WINDOW_BYTES));
    assert!(m.encode("").is_ok());
    m.size += 1;
    assert!(m.encode("").is_err());
    m.size = u64::MAX;
    assert!(m.chunk_len(0).is_none());
    assert!(m.encode("").is_err());
    for name in [
        "",
        "..",
        "aux.txt",
        "a:b",
        "a\\b",
        "foo/",
        "COM¹.png",
        "x\u{202e}exe.txt",
        "n. ",
        "foo\n.txt",
        "LPT3 .txt",
    ] {
        assert!(files::validate_name(name).is_err(), "{name}");
    }
}

#[test]
#[ignore = "two 20 GiB transfers on loopback, requires 62 GiB free on NTFS"]
fn file_transfer_twenty_gibibytes() {
    use std::io::{Read, Seek, SeekFrom, Write};
    let size = (20u64 << 30) + 139;
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("20GiB.bin");
    let dst = dir.path().join("received.bin");
    let offsets = [
        0,
        (4u64 << 30) - 5,
        8u64 << 30,
        (16u64 << 30) + 17,
        size - 8,
    ];
    let mut file = fs::File::create_new(&src).unwrap();
    file.set_len(size).unwrap();
    for at in offsets {
        file.seek(SeekFrom::Start(at)).unwrap();
        file.write_all(&at.to_le_bytes()).unwrap();
    }
    drop(file);
    let (a, _, code) = open("Odesílatel", None);
    let (b, _, _) = open("Příjemce", Some(&code));
    let (c, _, _) = open("Třetí", Some(&code));
    for peer in [&a, &b, &c] {
        full(peer, 3);
    }
    let run = |label: &str, job: &Job| {
        let start = Instant::now();
        let mut next = Duration::from_secs(10);
        while job.active() {
            if start.elapsed() >= next {
                println!(
                    "{label} · {} / {} · {} s",
                    files::size(job.test_bytes()),
                    files::size(size),
                    start.elapsed().as_secs()
                );
                next += Duration::from_secs(10);
            }
            assert!(start.elapsed() < Duration::from_secs(1200), "timed out");
            std::thread::sleep(Duration::from_millis(100));
        }
        let result = job.result().unwrap();
        result.unwrap();
        assert_eq!(job.test_bytes(), size);
        println!(
            "{label} · {size} B · {:.2} s",
            start.elapsed().as_secs_f64()
        );
    };
    run(
        "Příprava",
        &Job::upload(&a, src.clone(), String::new(), None).unwrap(),
    );
    let Output::Post(offer) = wait(
        &b,
        "file",
        |o| matches!(o,Output::Post(p) if p.details.file.is_some()),
    ) else {
        unreachable!()
    };
    let meta = offer.details.file.unwrap();
    assert_eq!(meta.size, size);
    let id = offer.details.id;
    assert_eq!(signed_offer(&c).0, id);
    let first = Job::start_download(&b, id, dst.clone(), &meta, 1024).unwrap();
    let deadline = Instant::now() + Duration::from_secs(90);
    while first.test_bytes() < (1 << 30) {
        assert!(
            first.active() && Instant::now() < deadline,
            "first GiB: {:?}",
            first.result()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    let copy = dir.path().join("third.bin");
    let other = Job::download(&c, id, copy.clone(), &meta).unwrap();
    run("Stažení ze dvou zdrojů", &other);
    assert_eq!(other.test_contributors(), 2);
    assert_eq!(fs::metadata(copy).unwrap().len(), size);
    println!("Ověřeno ze dvou zdrojů, odpojuji autora.");
    drop(a);
    full(&b, 2);
    full(&c, 2);
    fs::remove_file(src).unwrap();
    first.hold_after(0);
    run("Dokončení bez autora", &first);
    assert_eq!(first.test_contributors(), 2);
    let mut received = fs::File::open(&dst).unwrap();
    assert_eq!(received.metadata().unwrap().len(), size);
    for at in offsets {
        received.seek(SeekFrom::Start(at)).unwrap();
        let mut buf = [0; 8];
        received.read_exact(&mut buf).unwrap();
        assert_eq!(at, u64::from_le_bytes(buf));
    }
}
fn signed_offer(s: &Session) -> ([u8; 32], Box<Meta>) {
    let Output::Post(offer) = wait(
        s,
        "file",
        |o| matches!(o,Output::Post(p) if p.details.file.is_some()),
    ) else {
        unreachable!()
    };
    (offer.details.id, offer.details.file.unwrap())
}

// start_download holds the worker just after the selected block. Arm the
// real pause before releasing that test barrier, even on a fast loopback.
fn pause_at_block(job: &Job, blocks: u64) {
    let bytes = blocks * files::CHUNK as u64;
    until("initial blocks received", || {
        job.test_bytes() >= bytes || !job.active()
    });
    assert!(job.active(), "{:?}", job.result());
    job.pause();
    job.hold_after(0);
    until("worker acknowledged pause", || {
        job.paused() || !job.active()
    });
    assert!(job.active() && job.paused(), "{:?}", job.result());
    assert_eq!(job.test_bytes(), bytes);
}

#[test]
fn file_parallel_downloads_interleave_without_exhausting_manifest_queries() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _, code) = open("Autor", None);
    let (b, _, _) = open("Příjemce", Some(&code));
    full(&a, 2);
    full(&b, 2);
    let mut jobs = Vec::new();
    let size = 12 * files::CHUNK + 13;
    for byte in 1..=3u8 {
        let src = dir.path().join(format!("source-{byte}.bin"));
        let target = dir.path().join(format!("target-{byte}.bin"));
        fs::write(&src, vec![byte; size]).unwrap();
        finish(Job::upload(&a, src, String::new(), None).unwrap()).unwrap();
        let (id, meta) = signed_offer(&b);
        let job = Job::start_download(&b, id, target.clone(), &meta, 1).unwrap();
        jobs.push((job, target, byte));
    }
    // Keep requests interleaved even if one worker starts much earlier.
    // A one-item manifest cache would exhaust 24 lookups in this window.
    for block in 1..=12 {
        for (job, _, _) in &jobs {
            until("parallel downloads advanced", || {
                !job.active() || job.bytes() >= block * files::CHUNK as u64
            });
            assert!(job.active(), "{:?}", job.message());
        }
        for (job, _, _) in &jobs {
            job.hold_after(if block == 12 { 0 } else { block + 1 });
        }
    }
    for (job, target, byte) in jobs {
        finish(job).unwrap();
        assert_eq!(fs::read(target).unwrap(), vec![byte; size]);
    }
}

#[test]
fn file_pause_resumes_verified_prefix_from_new_replica_after_author_leaves() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("source.bin");
    let seed = dir.path().join("seed.bin");
    let target = dir.path().join("target.bin");
    // More than the prefetch window, with a short last block.
    let bytes = vec![47; files::CHUNK * 12 + 19];
    fs::write(&src, &bytes).unwrap();
    let (a, _, code) = open("Autor", None);
    let (b, _, _) = open("Bára", Some(&code));
    let (c, _, _) = open("Cyril", Some(&code));
    for peer in [&a, &b, &c] {
        full(peer, 3);
    }
    finish(Job::upload(&a, src.clone(), String::new(), None).unwrap()).unwrap();
    let (id, meta) = signed_offer(&c);
    assert_eq!(signed_offer(&b).0, id);
    let job = Job::start_download(&c, id, target.clone(), &meta, 2).unwrap();
    pause_at_block(&job, 2);
    assert_eq!(job.test_contributors(), 1);
    assert!(!target.exists());

    // B only becomes a source after C pauses. After A leaves, B is the
    // sole source of later blocks. Its first block cannot be reused.
    finish(Job::download(&b, id, seed.clone(), &meta).unwrap()).unwrap();
    drop(a);
    full(&b, 2);
    full(&c, 2);
    fs::remove_file(src).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(seed)
        .unwrap()
        .write_all(&[0])
        .unwrap();
    assert!(job.active() && job.paused());
    assert_eq!(job.test_bytes(), 2 * files::CHUNK as u64);
    assert!(!target.exists());
    job.resume();
    until("resumed transfer completed", || !job.active());
    job.result().unwrap().unwrap();
    assert_eq!(job.test_contributors(), 2);
    assert_eq!(job.test_bytes(), meta.size);
    assert_eq!(fs::read(target).unwrap(), bytes);
}

#[test]
fn file_pause_exits_when_room_runtime_stops_before_ui() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("source.bin");
    let target = dir.path().join("target.bin");
    fs::write(&src, vec![61; files::CHUNK + 1]).unwrap();
    let (mut room, _, _) = open("Autor", None);
    finish(Job::upload(&room, src, String::new(), None).unwrap()).unwrap();
    let (id, meta) = signed_offer(&room);
    let job = Job::start_download(&room, id, target.clone(), &meta, 1).unwrap();
    pause_at_block(&job, 1);
    // Keep both UI handles alive as when an unexpected room failure is
    // pending. Runtime shutdown cannot wait for the user to click Resume.
    room.stop_network();
    until("shutdown interrupted pause", || !job.active());
    assert!(job.result().unwrap().is_err());
    assert!(job.retryable());
    assert!(!target.exists());
    drop(room);
}

#[test]
fn file_pause_allows_cancel_and_author_withdrawal_without_resume() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("source.bin");
    let target = dir.path().join("target.bin");
    fs::write(&src, vec![61; files::CHUNK * 3 + 17]).unwrap();
    let (a, _, code) = open("Autor", None);
    let (b, _, _) = open("Bára", Some(&code));
    full(&a, 2);
    full(&b, 2);
    finish(Job::upload(&a, src, String::new(), None).unwrap()).unwrap();
    let (id, meta) = signed_offer(&b);
    let job = Job::start_download(&b, id, target.clone(), &meta, 1).unwrap();
    pause_at_block(&job, 1);
    job.cancel();
    until("cancel interrupted pause", || !job.active());
    assert!(!job.retryable());
    assert!(finish(job).unwrap_err().contains("zrušen"));
    assert!(!target.exists());

    // Reopen the same partial, receive another block, then withdraw the offer
    // while no new requests are being sent by the paused recipient.
    let job = Job::start_download(&b, id, target.clone(), &meta, 2).unwrap();
    pause_at_block(&job, 2);
    a.tx.try_send(Input::Change(archive::Change::StopSharing(id)))
        .unwrap();
    until("withdrawal interrupted pause", || !job.active());
    assert!(!job.retryable());
    assert!(finish(job).unwrap_err().contains("ukončeno"));
    assert!(!target.exists());
    assert!(finish(Job::download(&b, id, target, &meta).unwrap()).is_err());
}

#[test]
fn swarm_active_and_paused_sources_then_departure_of_author() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("velká příloha.bin");
    let bytes: Vec<_> = (0..files::CHUNK * 15 + 11)
        .map(|i| (i % 251) as u8)
        .collect();
    fs::write(&src, &bytes).unwrap();
    let (a, _, code) = open("Autor", None);
    let (b, _, _) = open("Bára", Some(&code));
    let (c, _, _) = open("Cyril", Some(&code));
    let (d, _, _) = open("Dana", Some(&code));
    for s in [&a, &b, &c, &d] {
        full(s, 4);
    }
    finish(Job::upload(&a, src.clone(), String::new(), None).unwrap()).unwrap();
    let (id, meta) = signed_offer(&b);
    assert_eq!(signed_offer(&c).0, id);
    assert_eq!(signed_offer(&d).0, id);
    let download =
        |s: &Session, name: &str| Job::download(s, id, dir.path().join(name), &meta).unwrap();
    let check_copy = |job: Job, name: &str| {
        until("finished", || !job.active());
        job.result().unwrap().unwrap();
        assert_eq!(fs::read(dir.path().join(name)).unwrap(), bytes);
        assert!(job.test_sources() >= 2, "parallel streams");
        assert!(
            job.test_contributors() >= 2,
            "verified bytes from distinct connections"
        );
    };
    let first = Job::start_download(&b, id, dir.path().join("b.bin"), &meta, 4).unwrap();
    until("verified live prefix", || {
        first.test_bytes() >= 4 * files::CHUNK as u64
    });
    assert!(first.active());
    check_copy(download(&c, "c.bin"), "c.bin");
    first.cancel();
    assert!(finish(first).is_err());
    // The verified prefix is now served directly from B's unfinished file.
    // C owns a complete renamed copy. No file data is read from the author.
    drop(a);
    for s in [&b, &c, &d] {
        full(s, 3);
    }
    fs::remove_file(src).unwrap();
    check_copy(download(&d, "d.bin"), "d.bin");
    // Resume B using C and D, both of whom were originally recipients.
    check_copy(download(&b, "b.bin"), "b.bin");
    // Damage a saved copy without changing its size. Other sources can still
    // finish the request, and the changed bytes must never be published.
    fs::write(dir.path().join("b.bin"), vec![77; bytes.len()]).unwrap();
    finish(download(&d, "recovered.bin")).unwrap();
    assert_eq!(fs::read(dir.path().join("recovered.bin")).unwrap(), bytes);
    c.lock_media();
    assert!(finish(download(&d, "locked.bin")).is_err());
    assert!(!dir.path().join("locked.bin").exists());
}
#[test]
fn swarm_reassigns_in_flight_blocks_after_sender_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("video.dat");
    let data = vec![42u8; files::CHUNK * 16 + 1];
    fs::write(&src, &data).unwrap();
    let (a, _, code) = open("Ada", None);
    let (b, _, _) = open("Petr", Some(&code));
    let (c, _, _) = open("Iva", Some(&code));
    for s in [&a, &b, &c] {
        full(s, 3);
    }
    finish(Job::upload(&a, src, String::new(), None).unwrap()).unwrap();
    let (id, meta) = signed_offer(&b);
    assert_eq!(signed_offer(&c).0, id);
    finish(Job::download(&b, id, dir.path().join("seed"), &meta).unwrap()).unwrap();
    let dst = dir.path().join("file");
    let job = Job::start_download(&c, id, dst.clone(), &meta, 3).unwrap();
    until("both senders", || {
        job.test_contributors() == 2 && job.test_bytes() >= 3 * files::CHUNK as u64
    });
    assert!(job.active() && !dst.exists());
    drop(a);
    full(&c, 2);
    job.hold_after(0);
    finish(job).unwrap();
    assert_eq!(fs::read(dst).unwrap(), data);
}
#[test]
fn live_only_never_redistributes_received_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("záznam.dat");
    fs::write(&src, b"jen pro aktualni ucastniky").unwrap();
    let a = Session::configured("Jan".into(), None, None, false, false, true);
    let Output::Invite(code) = wait(&a, "ticket", |o| matches!(o, Output::Invite(_))) else {
        unreachable!()
    };
    assert!(live_only(&code));
    let (b, _, _) = open("Eva", Some(&code));
    let (c, _, _) = open("Iva", Some(&code));
    for s in [&a, &b, &c] {
        full(s, 3);
    }
    finish(Job::upload(&a, src, String::new(), None).unwrap()).unwrap();
    let (id, meta) = signed_offer(&b);
    assert_eq!(signed_offer(&c).0, id);
    finish(Job::download(&b, id, dir.path().join("copy"), &meta).unwrap()).unwrap();
    drop(a);
    full(&c, 2);
    let dst = dir.path().join("lost");
    assert!(finish(Job::download(&c, id, dst.clone(), &meta).unwrap()).is_err());
    assert!(!dst.exists());
    let rows = room_files(&c);
    let counts = file_sources(&c, &rows[0]).unwrap();
    assert_eq!((counts.full, counts.partial), (0, 0));
}

#[test]
#[ignore = "uses the process-wide sharing preference, run in a separate test process"]
fn file_sharing_switch_stops_existing_seeds() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("test.dat");
    fs::write(&src, b"shared data").unwrap();
    let (a, _, code) = open("Autor", None);
    let (b, _, _) = open("Berta", Some(&code));
    let (c, _, _) = open("Cyril", Some(&code));
    for s in [&a, &b, &c] {
        full(s, 3);
    }
    finish(Job::upload(&a, src, String::new(), None).unwrap()).unwrap();
    let (id, meta) = signed_offer(&b);
    assert_eq!(signed_offer(&c).0, id);
    finish(Job::download(&b, id, dir.path().join("seed"), &meta).unwrap()).unwrap();
    drop(a);
    full(&c, 2);
    let get = |name: &str| finish(Job::download(&c, id, dir.path().join(name), &meta).unwrap());
    get("first").unwrap();
    let rows = room_files(&c);
    assert_eq!(file_sources(&c, &rows[0]).unwrap().full, 2);
    files::set_sharing(false);
    let counts = file_sources(&c, &rows[0]).unwrap();
    assert_eq!((counts.full, counts.partial, counts.local), (0, 0, false));
    assert!(get("blocked").is_err());
    assert!(!dir.path().join("blocked").exists());
    files::set_sharing(true);
    assert_eq!(file_sources(&c, &rows[0]).unwrap().full, 2);
    get("again").unwrap();
}

#[test]
fn offer_formats_keep_signed_expiry_and_legacy_separate() {
    use files::Validity;
    let mut m = Meta {
        validity: Validity::Legacy,
        name: "Příloha.txt".into(),
        hash: [2; 32],
        token: [3; 32],
        size: 99,
        root: [7; 32],
    };
    let legacy = m.encode("starší").unwrap();
    assert!(legacy.contains("BitWave.File/1 99 "));
    assert_eq!(Meta::decode(&legacy), Some((m.clone(), "starší")));
    for mode in [Validity::Until(1_750_000_000_123), Validity::Original] {
        m.validity = mode;
        let msg = m.encode("text\nřádek").unwrap();
        assert_eq!(Meta::decode(&msg), Some((m.clone(), "text\nřádek")));
        assert!(Meta::decode(&msg.replace("File/2 ", "File/1 ")).is_none());
        assert!(Meta::decode(&msg.replace("File/2 ", "File/3 ")).is_none());
        if let Validity::Until(_) = mode {
            assert!(Meta::decode(&msg.replace("until=1750000000123", "until=0")).is_none());
            assert!(
                Meta::decode(&msg.replace("until=1750000000123", "until=01750000000123")).is_none()
            );
        }
    }
}

#[test]
fn timed_offer_can_use_a_replica_until_expiry_then_stops_in_flight() {
    use files::{Lifetime, Validity};
    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("čas.bin");
    fs::write(&src, vec![137; files::CHUNK * 3 + 33]).unwrap();
    let (a, _, code) = open("Autor", None);
    let (b, _, _) = open("Berta", Some(&code));
    let (c, _, _) = open("Cyril", Some(&code));
    for peer in [&a, &b, &c] {
        full(peer, 3);
    }
    finish(Job::upload_with(&a, src, String::new(), None, Lifetime::Seconds(4)).unwrap()).unwrap();
    let (id, meta) = signed_offer(&b);
    assert_eq!(signed_offer(&c).0, id);
    let Validity::Until(end) = meta.validity else {
        panic!("missing deadline")
    };
    let seed = temp.path().join("seed.bin");
    finish(Job::download(&b, id, seed.clone(), &meta).unwrap()).unwrap();
    drop(a);
    full(&c, 2);
    let target = temp.path().join("partial.bin");
    let job = Job::start_download(&c, id, target.clone(), &meta, 1).unwrap();
    pause_at_block(&job, 1);
    assert!(job.active() && !target.exists());
    assert!(archive::now() < end);
    until("expiry", || meta.expired());
    until("expiry interrupted pause", || !job.active());
    assert!(!job.retryable());
    assert!(finish(job).unwrap_err().contains("vypršela"));
    assert!(!target.exists());
    assert!(Job::download(&c, id, target, &meta).is_err());
    assert_eq!(fs::metadata(seed).unwrap().len(), meta.size);
    let rows = room_files(&c);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].details.file.as_ref(), Some(&meta));
    assert!(rows[0].details.file.as_ref().unwrap().expired());
    assert!(file_sources(&c, &rows[0]).is_err());
}

#[test]
fn original_only_requires_online_sender_and_rechecks_after_prefetch() {
    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("origin.bin");
    let moved = temp.path().join("moved.bin");
    let data = vec![42u8; files::CHUNK + 7];
    fs::write(&src, &data).unwrap();
    let (a, _, code) = open("Autor", None);
    let (b, _, _) = open("Berta", Some(&code));
    let (c, _, _) = open("Cyril", Some(&code));
    for s in [&a, &b, &c] {
        full(s, 3);
    }
    finish(
        Job::upload_with(
            &a,
            src.clone(),
            String::new(),
            None,
            files::Lifetime::Original,
        )
        .unwrap(),
    )
    .unwrap();
    let (id, meta) = signed_offer(&b);
    assert!(meta.original_only());
    assert_eq!(signed_offer(&c).0, id);
    let copy = temp.path().join("copy.bin");
    finish(Job::download(&b, id, copy.clone(), &meta).unwrap()).unwrap();
    let target = temp.path().join("received.bin");
    let request = || Job::download(&c, id, target.clone(), &meta).unwrap();
    let job = Job::start_download(&c, id, target.clone(), &meta, 2).unwrap();
    until("all bytes in partial", || job.test_bytes() == meta.size);
    assert!(job.active() && !target.exists());
    fs::rename(&src, &moved).unwrap();
    job.hold_after(0);
    until("missing original", || !job.active());
    assert!(!job.retryable());
    assert!(finish(job).is_err());
    assert!(!target.exists());
    fs::rename(&moved, &src).unwrap();
    assert!(
        finish(request()).is_err(),
        "an observed move cannot be undone by restoring the path"
    );
    drop(a);
    full(&c, 2);
    let offline = request();
    until("offline original", || !offline.active());
    assert!(offline.retryable());
    assert!(finish(offline).is_err(), "the saved copy must not seed");
    assert_eq!(fs::read(copy).unwrap(), data);
    assert_eq!(fs::read(src).unwrap(), data);
    assert!(!target.exists());
}

#[test]
fn only_author_can_stop_sharing_and_interrupt_a_prefetched_download() {
    use archive::Change;
    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("prezentace.bin");
    let target = temp.path().join("received.bin");
    let bytes = vec![37; files::CHUNK + 7];
    fs::write(&src, &bytes).unwrap();
    let (a, _, code) = open("Autor", None);
    let (b, _, _) = open("Bára", Some(&code));
    full(&a, 2);
    full(&b, 2);
    finish(Job::upload(&a, src.clone(), "Popisek".into(), None).unwrap()).unwrap();
    let (id, meta) = signed_offer(&b);
    assert_eq!(signed_offer(&a).0, id);
    let stop = |s: &Session| {
        s.tx.try_send(Input::Change(Change::StopSharing(id)))
            .unwrap()
    };
    stop(&b);
    wait(&b, "not the author", |o| matches!(o, Output::ChatError(_)));

    // The failed attempt must leave the offer usable. Hold the writer after
    // its short final block, so no outstanding request can signal the stop.
    let job = Job::start_download(&b, id, target.clone(), &meta, 2).unwrap();
    until("all bytes received", || job.test_bytes() == meta.size);
    assert!(job.active() && !target.exists());
    stop(&a);
    for peer in [&a, &b] {
        let Output::Post(p) = wait(
            peer,
            "stopped offer",
            |o| matches!(o, Output::Post(p) if p.details.id == id && p.details.revision > 0),
        ) else {
            unreachable!()
        };
        assert!(!p.details.deleted && p.details.file.is_none());
        assert!(p.body.contains("Sdílení ukončeno"));
        assert!(p.body.contains(&meta.name) && p.body.contains("Popisek"));
    }
    // The cancellation must reach the worker without manually releasing it.
    until("stopped paused writer", || !job.active());
    assert!(finish(job).is_err());
    assert!(!target.exists());
    assert_eq!(fs::read(src).unwrap(), bytes);
}

#[test]
fn stopped_offer_retires_replica_and_syncs_without_author_but_keeps_other_offer() {
    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("foto.bin");
    let copy = temp.path().join("copy.bin");
    let bytes = b"two independent offers";
    fs::write(&src, bytes).unwrap();
    let (a, _, code) = open("Autor", None);
    let (b, _, _) = open("Bára", Some(&code));
    full(&a, 2);
    full(&b, 2);
    let scope = crate::net::identity::room_id(&code).unwrap();
    action(&b, Action::Chat("Prosím o soubor".into()));
    let Output::Post(question) = wait(
        &a,
        "question",
        |o| matches!(o, Output::Post(p) if p.body == "Prosím o soubor"),
    ) else {
        unreachable!()
    };
    let offer = |caption: &str, path| {
        finish(Job::upload(&a, src.clone(), caption.into(), Some(question.details.id)).unwrap())
            .unwrap();
        let (id, meta) = signed_offer(&b);
        finish(Job::download(&b, id, path, &meta).unwrap()).unwrap();
        assert!(files::store::replica(scope, id, question.key, &meta).is_ok());
        (id, meta)
    };
    let (id, meta) = offer("První", copy.clone());
    let (other, second) = offer("Druhá", temp.path().join("second.bin"));
    assert_ne!(id, other);
    a.tx.try_send(Input::Change(archive::Change::StopSharing(id)))
        .unwrap();
    wait(
        &b,
        "stopped",
        |o| matches!(o, Output::Post(p) if p.details.id == id && p.details.file.is_none()),
    );
    until("retire original and replica records", || {
        files::store::open(scope, &meta).is_err()
            && files::store::replica(scope, id, question.key, &meta).is_err()
    });
    assert!(files::store::replica(scope, other, question.key, &second).is_ok());
    drop(a);
    full(&b, 1);
    let (c, _, _) = open("Cyril", Some(&code));
    full(&b, 2);
    let mut stopped = false;
    let mut available = false;
    wait(&c, "both offers from replica history", |o| {
        if let Output::Post(p) = o {
            if p.details.id == id {
                assert!(p.historical && !p.details.deleted && p.details.file.is_none());
                assert_eq!(p.details.reply, Some(question.details.id));
                assert!(p.body.contains("Sdílení ukončeno") && p.body.contains("První"));
                stopped = true;
            } else if p.details.id == other {
                assert_eq!(p.details.file.as_ref(), Some(&second));
                available = true;
            }
        }
        stopped && available
    });
    let target = temp.path().join("from-replica.bin");
    assert!(finish(Job::download(&c, id, target.clone(), &meta).unwrap()).is_err());
    assert!(!target.exists());
    finish(Job::download(&c, other, target.clone(), &second).unwrap()).unwrap();
    for path in [src, copy, target] {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
    let rows = room_files(&c);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].details.id, other);
}

fn room_files(s: &Session) -> Vec<archive::Post> {
    let mut before = None;
    let mut rows = Vec::new();
    loop {
        let (reply, rx) = std::sync::mpsc::channel();
        s.tx.try_send(Input::FileScan(archive::FileScan { before, reply }))
            .unwrap();
        let page = rx.recv_timeout(Duration::from_secs(8)).unwrap().unwrap();
        rows.extend(page.posts);
        let Some(next) = page.next else {
            return rows;
        };
        assert!(before.is_none_or(|cursor| next < cursor));
        before = Some(next);
    }
}

fn file_sources(s: &Session, row: &archive::Post) -> Result<files::Sources, String> {
    let (reply, rx) = std::sync::mpsc::channel();
    s.tx.try_send(Input::FileSources(files::Probe {
        id: row.details.id,
        stamp: row.stamp,
        token: row.details.file.as_ref().unwrap().token,
        reply,
    }))
    .unwrap();
    rx.recv_timeout(Duration::from_secs(8)).unwrap()
}

#[test]
fn file_overview_counts_live_prefix_and_complete_sources_after_author_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("záznam.bin");
    let copy = dir.path().join("copy.bin");
    let size = files::CHUNK * 3 + 17;
    fs::write(&source, vec![61; size]).unwrap();
    let (a, _, code) = open("Autor", None);
    let (b, _, _) = open("Bára", Some(&code));
    let (c, _, _) = open("Cyril", Some(&code));
    for s in [&a, &b, &c] {
        full(s, 3);
    }
    finish(Job::upload(&a, source, "Popisek".into(), None).unwrap()).unwrap();
    let (id, meta) = signed_offer(&b);
    assert_eq!(signed_offer(&c).0, id);
    let rows = room_files(&c);
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.details.id, id);
    assert_eq!(row.details.file.as_ref(), Some(&meta));
    assert_eq!(meta.size, size as u64);
    assert_eq!(row.body, "Popisek");
    assert!(!row.mine);
    let counts = |s: &Session| {
        let counts = file_sources(s, row).unwrap();
        (counts.full, counts.partial, counts.local)
    };
    // Three members, but only the author holds data.
    assert_eq!(counts(&c), (1, 0, false));
    assert_eq!(counts(&a), (1, 0, true));

    let first = Job::start_download(&b, id, dir.path().join("partial"), &meta, 1).unwrap();
    until("verified prefix", || {
        first.test_bytes() >= files::CHUNK as u64
    });
    assert_eq!(counts(&c), (1, 1, false));
    finish(Job::download(&c, id, copy.clone(), &meta).unwrap()).unwrap();
    assert_eq!(counts(&b), (2, 1, true));

    drop(a);
    full(&b, 2);
    full(&c, 2);
    assert_eq!(counts(&b), (1, 1, true));
    assert_eq!(counts(&c), (1, 1, true));
    // A cached reader must not keep claiming a moved complete copy.
    fs::rename(copy, dir.path().join("moved.bin")).unwrap();
    assert_eq!(counts(&b), (0, 1, true));
    first.cancel();
    assert!(finish(first).is_err());
}

#[test]
fn file_overview_original_only_counts_no_replicas_and_rejects_stale_rows() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("origin.txt");
    fs::write(&source, b"author only").unwrap();
    let (a, _, code) = open("Autor", None);
    let (b, _, _) = open("Bára", Some(&code));
    full(&a, 2);
    full(&b, 2);
    finish(
        Job::upload_with(
            &a,
            source.clone(),
            String::new(),
            None,
            files::Lifetime::Original,
        )
        .unwrap(),
    )
    .unwrap();
    let (id, meta) = signed_offer(&b);
    finish(Job::download(&b, id, dir.path().join("copy"), &meta).unwrap()).unwrap();
    let rows = room_files(&b);
    let row = &rows[0];
    let counts = file_sources(&b, row).unwrap();
    assert_eq!((counts.full, counts.partial, counts.local), (1, 0, false));
    fs::rename(source, dir.path().join("moved.txt")).unwrap();
    let counts = file_sources(&b, row).unwrap();
    assert_eq!((counts.full, counts.partial, counts.local), (0, 0, false));

    a.tx.try_send(Input::Change(archive::Change::StopSharing(id)))
        .unwrap();
    wait(
        &b,
        "withdrawn",
        |o| matches!(o, Output::Post(p) if p.details.id == id && p.details.file.is_none()),
    );
    assert!(room_files(&b).is_empty());
    assert!(file_sources(&b, row).is_err());
}
