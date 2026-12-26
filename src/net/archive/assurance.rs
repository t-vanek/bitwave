//! Release acceptance checks on disposable rooms. This module is test-only.
use super::*;

fn isolated() -> Archive {
    Archive::new(&Ticket(rand::random(), Route::Dht))
}

fn ids(g: &dag::Graph) -> Result<Vec<Hash>> {
    Ok(g.range(0, g.len())?.iter().map(Node::id).collect())
}

fn message(a: &mut Archive, text: &str, reply: Option<Hash>) -> Result<Hash> {
    let bytes = a.create("Eva", text, &[], reply)?;
    Ok(a.insert(bytes, Origin::Local)?.unwrap().details.id)
}

fn reopen(a: &mut Archive, path: &Path) -> Result<()> {
    let (_, entries, graph) = load(path, &a.scope)?;
    validate(&entries, a.scope)?;
    a.entries = entries;
    a.graph = graph;
    a.recent.clear();
    Ok(())
}

#[test]
fn vault_migration_preserves_pins_signatures_and_writable_history() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut a = isolated();
    let path = tmp
        .path()
        .join("chat")
        .join(format!("{}.dpapi", B64.encode(a.scope)));
    fs::create_dir_all(path.parent().unwrap())?;
    let image = crate::picture::fixture(true);
    let first = a.create("Eva", "Příloha", &image, None)?;
    let id = a.insert(first, Origin::Local)?.unwrap().details.id;
    for i in 1..32 {
        message(&mut a, &format!("Odpověď {i}"), Some(id))?;
    }
    let save = |room: &Archive| {
        write_checkpoint(
            &path,
            &room.entries,
            room.graph.freeze(room.scope),
            &mut content::Files::default(),
            &room.secret,
        )
    };
    save(&a)?;
    reopen(&mut a, &path)?;
    let before = pin(&path, a.scope)?;
    let dpapi = fs::read(&path)?;
    assert_eq!(digest(&dpapi), before.hash);
    assert!(storage::Footprint::read(&path)?.recovery > 0);
    let signed = postcard::to_allocvec(&a.graph.range(0, a.graph.len())?)?;
    let original_ids = ids(&a.graph)?;
    let photo = a.find(id)?;

    crate::vault::test_migrate(tmp.path())?;
    let migrated = fs::read(&path)?;
    assert_eq!(migrated.len(), dpapi.len() + crate::vault::OVERHEAD);
    assert_eq!(checkpoint_digest(&migrated)?, before.hash);
    assert_eq!(
        checkpoint_digest(&fs::read(path.with_extension("mirror"))?)?,
        before.hash
    );
    reopen(&mut a, &path)?;
    let after = pin(&path, a.scope)?;
    assert_eq!(
        (after.generation, after.hash),
        (before.generation, before.hash)
    );
    assert_eq!(
        postcard::to_allocvec(&a.graph.range(0, a.graph.len())?)?,
        signed
    );
    assert_eq!(a.find(id)?, photo);

    // Both the primary and mirror must now require the device key. While
    // locked, failed reads must neither rewrite the pin nor repair the file.
    crate::vault::lock();
    assert!(load(&path, &a.scope).is_err());
    assert!(a.find(id).is_err());
    assert!(history::protect(b"locked", true).is_err());
    assert_eq!(fs::read(&path)?, migrated);
    crate::vault::test_unlock();
    // Exercise recovery of a torn outer envelope from the independent copy.
    fs::write(&path, &migrated[..migrated.len() - 1])?;
    reopen(&mut a, &path)?;
    assert_eq!(ids(&a.graph)?, original_ids);
    assert_eq!(a.find(id)?, photo);
    assert_eq!(checkpoint_digest(&fs::read(&path)?)?, before.hash);

    // Publish a permanent group and a new signed reply under the same key.
    assert_eq!(run(&path, a.scope, &a.secret)?, 1);
    reopen(&mut a, &path)?;
    assert_eq!(ids(&a.graph)?, original_ids);
    let reply = message(&mut a, "Po odemčení", Some(id))?;
    save(&a)?;
    let updated = pin(&path, a.scope)?;
    assert_eq!(updated.generation, before.generation + 2);
    assert_ne!(updated.hash, before.hash);
    crate::vault::lock();
    assert!(load(&path, &a.scope).is_err());
    crate::vault::test_unlock();
    reopen(&mut a, &path)?;
    assert_eq!(a.graph.groups.permanent(), 1);
    assert_eq!(pin(&path, a.scope)?.hash, updated.hash);
    let reply = a.entries.iter().find(|e| e.id == reply).unwrap().post(
        &a.scope,
        a.secret.public(),
        None,
    )?;
    assert_eq!(reply.details.reply, Some(id));
    assert_eq!(reply.body, "Po odemčení");
    let original = a.find(id)?;
    assert_eq!(Bundle::parse(&a.scope, &original)?.doc.message.image, image);
    Ok(())
}

#[test]
fn two_generations_keep_replies_tombstones_votes_and_every_id() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("two.dpapi");
    let mut a = isolated();
    let id = message(&mut a, "first", None)?;
    let reply = message(&mut a, "reply", Some(id))?;
    let gone = message(&mut a, "gone", None)?;
    let del = a.revise(gone, None)?;
    a.insert(del, Origin::Local)?;
    let edit = a.revise(id, Some("second"))?;
    a.insert(edit, Origin::Local)?;
    let vote = a.toggle(id, "👍")?;
    a.react(&vote, a.public())?;
    for i in 6..31 {
        message(&mut a, &format!("item {i}"), None)?;
    }
    commit(&path, &a.entries, a.graph.freeze(a.scope))?;
    assert_eq!(run(&path, a.scope, &a.secret)?, 0);
    for groups in 1..=2 {
        while a.graph.len() < 32 * groups + 2 {
            message(&mut a, "filler", None)?;
        }
        let prior = ids(&a.graph)?;
        let heads = a.graph.heads();
        let chain = a.graph.prefix(prior.len());
        let meta: Vec<_> = a
            .entries
            .iter()
            .map(|e| (e.id, e.author, e.stamp, e.deleted, e.meta.payload))
            .collect();
        commit(&path, &a.entries, a.graph.freeze(a.scope))?;
        let generation = pin(&path, a.scope)?.generation;
        assert_eq!(run(&path, a.scope, &a.secret)?, 1);
        assert_eq!(pin(&path, a.scope)?.generation, generation + 1);
        reopen(&mut a, &path)?;
        assert_eq!(a.graph.groups.permanent(), groups);
        assert_eq!(a.graph.heads(), heads);
        assert_eq!(a.graph.prefix(prior.len()), chain);
        assert_eq!(ids(&a.graph)?, prior);
        assert_eq!(
            a.entries
                .iter()
                .map(|e| (e.id, e.author, e.stamp, e.deleted, e.meta.payload))
                .collect::<Vec<_>>(),
            meta
        );
        let all = a.graph.range(0, a.graph.len())?;
        assert!(!all[0].grouped() && !all.last().unwrap().grouped());
        assert!(all[1..=32 * groups].iter().all(Node::grouped));
        let post = |key| {
            a.entries
                .iter()
                .find(|e| e.id == key)
                .unwrap()
                .post(&a.scope, a.secret.public(), None)
        };
        assert_eq!(post(reply)?.details.reply, Some(id));
        assert!(post(gone)?.details.deleted);
        assert_eq!(post(id)?.body, if groups == 1 { "second" } else { "third" });
        assert_eq!(post(id)?.details.counts[16], u8::from(groups == 1));
        assert_eq!(run(&path, a.scope, &a.secret)?, 0);
        assert_eq!(pin(&path, a.scope)?.generation, generation + 1);
        if groups == 1 {
            let vote = a.toggle(id, "👍")?;
            a.react(&vote, a.public())?;
            let edit = a.revise(id, Some("third"))?;
            a.insert(edit, Origin::Local)?;
        }
    }
    Ok(())
}

#[test]
fn revoked_device_is_retained_while_active_device_is_converted() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("devices.dpapi");
    let mut a = isolated();
    a.seed(32);
    assert_eq!(a.compact_groups(1)?, 1);
    let original = postcard::to_allocvec(&a.graph.range(0, 33)?)?;
    let former = a.device();
    a.device = SecretKey::from_bytes(&rand::random());
    a.revoke(former)?;
    a.seed(32);
    assert_eq!(a.compact_groups(1)?, 1);
    let prior = ids(&a.graph)?;
    commit(&path, &a.entries, a.graph.freeze(a.scope))?;
    assert_eq!(run(&path, a.scope, &a.secret)?, 1);
    reopen(&mut a, &path)?;
    assert_eq!(a.graph.groups.permanent(), 1);
    assert_eq!(a.graph.groups.len(), 2);
    assert_eq!(ids(&a.graph)?, prior);
    assert_eq!(postcard::to_allocvec(&a.graph.range(0, 33)?)?, original);
    assert!(a.is_blocked(a.public(), former));
    assert!(!a.is_blocked(a.public(), a.device()));
    assert!(a.graph.range(33, 2)?.iter().all(|n| !n.grouped()));
    assert_eq!(
        a.graph
            .range(35, 32)?
            .iter()
            .filter(|n| n.grouped())
            .count(),
        32
    );
    assert!(storage::Footprint::read(&path)?.recovery > 0);
    assert_eq!(run(&path, a.scope, &a.secret)?, 0);
    Ok(())
}

#[test]
fn detached_photo_survives_conversion_and_page_refetch() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("photo.dpapi");
    let mut a = isolated();
    let mut b = isolated();
    b.scope = a.scope;
    let photo = crate::picture::fixture(true);
    let original = a.create("Eva", "photo", &photo, None)?;
    let id = a
        .insert(original.clone(), Origin::Local)?
        .unwrap()
        .details
        .id;
    a.seed(31);
    assert_eq!(a.compact_groups(1)?, 1);
    for n in a.graph.range(0, a.graph.len())? {
        b.graph.receive(&b.scope, n)?;
    }
    for cert in a.graph.groups.certificates() {
        assert!(b.graph.accept_group(cert.clone())?);
    }
    b.insert(original.clone(), Origin::History)?;
    let vote = b.toggle(id, "👍")?;
    b.react(&vote, b.public())?;
    assert_eq!(b.test_cleanup()?, [id]);
    commit(&file, &b.entries, b.graph.freeze(b.scope))?;
    assert_eq!(run(&file, b.scope, &b.secret)?, 1);
    reopen(&mut b, &file)?;
    assert_eq!(b.usage().missing, 1);
    let heads = b.graph.heads();
    let post = b.insert(original, Origin::Page)?.unwrap();
    assert_eq!(post.image.as_deref(), Some(&photo));
    assert_eq!(post.details.counts[16], 1);
    assert_eq!(b.graph.heads(), heads);
    commit(&file, &b.entries, b.graph.freeze(b.scope))?;
    reopen(&mut b, &file)?;
    assert_eq!(b.usage().missing, 0);
    assert_eq!(b.graph.groups.permanent(), 1);
    Ok(())
}

// The child writes only in a newly-created disposable directory. Terminate
// the child without unwinding the migration stack, then replay in the parent.
// The two processes use the same synthetic identity to prime the test-only
// key cache. No production profile is read or written.
fn fixture() -> Result<Archive> {
    let mut a = Archive::new(&Ticket([45; 24], Route::Dht));
    a.secret = hybrid::Signer::from_seeds(&[18; 32], &[19; 32])?;
    a.secret.remember()?;
    Ok(a)
}
#[test]
fn process_exit_and_writer_policy() -> Result<()> {
    const STEP: &str = "BITWAVE_TEST_PUBLICATION_STEP";
    if let Ok(value) = std::env::var(STEP) {
        let step = value.parse::<u8>()?;
        ensure!((1..=8).contains(&step));
        let root = PathBuf::from(std::env::var("BITWAVE_TEST_PUBLICATION_DIR")?);
        ensure!(root == std::env::current_dir()?.join("archive"));
        fs::create_dir(&root)?;
        let path = root.join("room.dpapi");
        let mut a = fixture()?;
        for i in 0..32 {
            message(&mut a, &format!("row {i}"), None)?;
        }
        fs::write(
            root.join("expected"),
            postcard::to_allocvec(&ids(&a.graph)?)?,
        )?;
        if matches!(step, 4 | 5) {
            // The policy is process-global. Exercise it only inside this child.
            if step == 5 {
                storage::configure(storage::Policy {
                    permanent_groups: true,
                    ..Default::default()
                });
            }
            let (tx, rx) = stdq::sync_channel(4);
            a.writer = Some(Writer::new(path, tx)?);
            a.checkpoint();
            drop(a);
            ensure!(rx.try_recv().is_err());
            return Ok(());
        }
        write_checkpoint(
            &path,
            &a.entries,
            a.graph.freeze(a.scope),
            &mut content::Files::default(),
            &a.secret,
        )?;
        migrate(&path, a.scope, &a.secret, |i| {
            if i == (if step >= 6 { step - 2 } else { step }) {
                std::process::exit(70 + step as i32)
            }
            Ok(())
        })?;
        bail!("Test did not reach phase {step}")
    }
    use std::os::windows::process::CommandExt;
    for step in 1..=8 {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("archive");
        let out = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                concat!(module_path!(), "::process_exit_and_writer_policy")
                    .split_once("::")
                    .unwrap()
                    .1,
                "--nocapture",
            ])
            .creation_flags(0x0800_0000)
            .current_dir(tmp.path())
            .env("LOCALAPPDATA", tmp.path())
            .env("BITWAVE_TEST_PUBLICATION_DIR", &root)
            .env(STEP, step.to_string())
            .output()?;
        assert_eq!(
            out.status.code(),
            Some(if step <= 3 || step >= 6 { 70 + step } else { 0 }),
            "{} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let mut a = fixture()?;
        let expected: Vec<Hash> = postcard::from_bytes(&fs::read(root.join("expected"))?)?;
        let path = root.join("room.dpapi");
        resume(&path, a.scope)?;
        assert!(!path.with_extension("scratch").exists());
        reopen(&mut a, &path)?;
        assert_eq!(ids(&a.graph)?, expected);
        let reversible = matches!(step, 1 | 4 | 6..=8);
        assert_eq!(a.graph.groups.permanent(), usize::from(!reversible));
        assert_eq!(storage::Footprint::read(&path)?.recovery > 0, reversible);
        if matches!(step, 4 | 5) {
            ensure!(!path.with_extension("dirty").exists());
        }
        assert_eq!(a.entries.len(), 32);
        assert!(!path.with_extension("prune").exists());
        assert_eq!(run(&path, a.scope, &a.secret)?, usize::from(reversible));
        reopen(&mut a, &path)?;
        assert_eq!(ids(&a.graph)?, expected);
        assert_eq!(a.graph.groups.permanent(), 1);
        assert_eq!(storage::Footprint::read(&path)?.recovery, 0);
    }
    Ok(())
}

#[test]
fn policy_is_explicit_for_new_and_existing_profiles() -> Result<()> {
    assert!(!storage::Policy::default().permanent_groups);
    let old: storage::Policy = serde_json::from_str(r#"{"automatic":true,"days":90,"gib":5}"#)?;
    assert!(!old.valid().permanent_groups);
    Ok(())
}

#[test]
fn different_journal_orders_converge_before_and_after_pruning() -> Result<()> {
    let t = Ticket(rand::random(), Route::Dht);
    let mut a = Archive::new(&t);
    let mut b = Archive::new(&t);
    a.seed(64);
    b.seed(64);
    assert_eq!(a.compact_groups(2)?, 2);
    assert_eq!(b.compact_groups(2)?, 2);
    let x = a.graph.range(0, a.graph.len())?;
    let y = b.graph.range(0, b.graph.len())?;
    let dir = tempfile::tempdir()?;
    let mut results = vec![];
    for (index, (first, second)) in [(&x, &y), (&y, &x)].into_iter().enumerate() {
        let mut replica = Archive::new(&t);
        for (u, v) in first.iter().zip(second) {
            replica.graph.receive(&a.scope, u.clone())?;
            replica.graph.receive(&a.scope, v.clone())?;
        }
        for group in a
            .graph
            .groups
            .certificates()
            .chain(b.graph.groups.certificates())
        {
            assert!(replica.graph.accept_group(group.clone())?);
        }
        let file = dir.path().join(format!("replica{index}.dpapi"));
        let before = ids(&replica.graph)?;
        let heads = replica.graph.heads();
        let chain = replica.graph.prefix(before.len());
        commit(&file, &[], replica.graph.freeze(a.scope))?;
        assert_eq!(run(&file, a.scope, &replica.secret)?, 4);
        reopen(&mut replica, &file)?;
        let mut after = ids(&replica.graph)?;
        assert_eq!(after, before);
        assert_eq!(replica.graph.heads(), heads);
        assert_eq!(replica.graph.prefix(before.len()), chain);
        after.sort_unstable();
        results.push((heads, after));
    }
    assert_eq!(results[0], results[1]);
    Ok(())
}

#[test]
#[ignore = "Timing and file sizes on a synthetic, closed room"]
fn measure_full_segment_conversion() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("meter.dpapi");
    let mut a = isolated();
    let raw = a.create("Eva", "photo", &crate::picture::fixture(true), None)?;
    a.insert(raw, Origin::Local)?;
    a.seed(BLOCK - 1);
    a.compact_groups(BLOCK)?;
    let heads = a.graph.heads();
    let before = ids(&a.graph)?;
    commit(&path, &a.entries, a.graph.freeze(a.scope))?;
    let t = Instant::now();
    let groups = run(&path, a.scope, &a.secret)?;
    let elapsed = t.elapsed();
    let t = Instant::now();
    reopen(&mut a, &path)?;
    let reload = t.elapsed();
    assert_eq!(groups, BLOCK / groups::WIDTH);
    assert_eq!(ids(&a.graph)?, before);
    assert_eq!(a.graph.heads(), heads);
    let stats = storage::Footprint::read(&path)?;
    assert_eq!(stats.recovery, 0);
    let (old, new) = stats.last_compaction.unwrap();
    assert_eq!(new, storage::Footprint::total(&path)?);
    eprintln!(
        "{} nodes / {groups} groups, {old} -> {new} B. Conversion {elapsed:?}, reopen {reload:?}",
        before.len()
    );
    Ok(())
}

#[test]
fn disk_pressure_and_interrupted_publication_preserve_history() -> Result<()> {
    for case in 0..5 {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("room.dpapi");
        let mut a = isolated();
        for i in 0..32 {
            message(&mut a, &format!("row {i}"), None)?;
        }
        let expected = ids(&a.graph)?;
        write_checkpoint(
            &path,
            &a.entries,
            a.graph.freeze(a.scope),
            &mut content::Files::default(),
            &a.secret,
        )?;
        if case == 0 {
            durable::TEST_SPACE.set(Some(0));
        }
        let result = migrate(&path, a.scope, &a.secret, |i| {
            match (case, i) {
                (1, 4) => durable::TEST_SPACE.set(Some(1)),
                (2, 1) => durable::FAIL_RENAME.set(Some("dpapi")),
                (3, 2) => durable::FAIL_RENAME.set(Some("pin2")),
                (4, 6) => durable::FAIL_RENAME.set(Some("mirror")),
                _ => {}
            }
            Ok(())
        });
        durable::TEST_SPACE.set(None);
        assert!(durable::FAIL_RENAME.take().is_none());
        let err = result.unwrap_err();
        if case < 2 {
            assert!(err.to_string().contains("Nedostatek místa"));
        } else {
            assert_eq!(
                err.downcast_ref::<std::io::Error>()
                    .and_then(|e| e.raw_os_error()),
                Some(112)
            );
        }
        assert!(storage::Footprint::read(&path)?.recovery > 0);
        resume(&path, a.scope)?;
        reopen(&mut a, &path)?;
        assert_eq!(ids(&a.graph)?, expected);
        assert_eq!(run(&path, a.scope, &a.secret)?, usize::from(case != 3));
        for ext in ["pin", "pin2"] {
            fs::write(path.with_extension(ext), b"partial")?;
            reopen(&mut a, &path)?;
            assert_eq!(ids(&a.graph)?, expected);
            assert_eq!(a.graph.groups.permanent(), 1);
        }
        for ext in ["pin", "pin2"] {
            fs::write(path.with_extension(ext), b"partial")?;
        }
        assert!(load(&path, &a.scope).is_err());
    }
    Ok(())
}

#[test]
fn first_mirror_and_locked_primary() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("room.dpapi");
    let mut a = isolated();
    for i in 0..32 {
        message(&mut a, &format!("row {i}"), None)?;
    }
    let expected = ids(&a.graph)?;
    durable::FAIL_RENAME.set(Some("dpapi"));
    let result = write_checkpoint(
        &path,
        &a.entries,
        a.graph.freeze(a.scope),
        &mut content::Files::default(),
        &a.secret,
    );
    assert!(durable::FAIL_RENAME.take().is_none() && result.is_err() && !path.exists());
    assert!(path.with_extension("mirror").exists());
    reopen(&mut a, &path)?;
    assert_eq!(ids(&a.graph)?, expected);
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)?;
    let result = migrate(&path, a.scope, &a.secret, |i| {
        if i == 4 {
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        Ok(())
    });
    drop(lock);
    assert!(result.is_err() && path.with_extension("prune").exists());
    assert!(storage::Footprint::read(&path)?.recovery > 0);
    resume(&path, a.scope)?;
    reopen(&mut a, &path)?;
    assert_eq!(ids(&a.graph)?, expected);
    assert_eq!(run(&path, a.scope, &a.secret)?, 1);
    reopen(&mut a, &path)?;
    assert_eq!(ids(&a.graph)?, expected);
    Ok(())
}
