use super::*;
use std::cell::Cell;
use std::io::{Cursor, Write};

fn payload(bad: Option<&str>) -> Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for name in FILES {
        zip.start_file(
            if name == MEDIA {
                bad.unwrap_or(name)
            } else {
                name
            },
            zip::write::SimpleFileOptions::default(),
        )?;
        if name == APP {
            zip.write_all(&fs::read(std::env::current_exe()?)?)?;
        } else {
            zip.write_all(b"MZ test")?;
        }
    }
    Ok(zip.finish()?.into_inner())
}
pub(crate) fn fresh() -> Result<(tempfile::TempDir, PathBuf, Vec<u8>)> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("BitWave");
    let bytes = payload(None)?;
    setup::install(&root, b"MZ test launcher", &bytes)?;
    Ok((tmp, root, bytes))
}
pub(crate) fn stage(root: &Path, bytes: &[u8]) -> Result<State> {
    let mut state = State::read(root)?;
    let next = stable(&state.current.version)?.minor + 1;
    state.stage(
        root,
        Release {
            version: stable(&format!("0.{next}.0"))?,
            package: bytes,
        },
    )?;
    Ok(state)
}

// Run a copy of the test binary as a real child process, without accessing an actual profile.
#[test]
fn fixture_client() {
    if std::env::var_os("BUE_TEST_CHILD").is_none() {
        return;
    }
    fs::write("started", b"yes").unwrap();
    if let Ok(nonce) = std::env::var("BITWAVE_TRIAL") {
        if Path::new("fail").exists() {
            std::process::exit(19)
        }
        let ready = Path::new("../../ready");
        fs::write(ready, nonce).unwrap();
        for _ in 0..100 {
            if !ready.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        panic!("no health acknowledgement")
    }
}

#[test]
fn installer_does_not_replace_an_existing_directory() -> Result<()> {
    let t = tempfile::tempdir()?;
    let p = t.path().join("BitWave");
    fs::create_dir(&p)?;
    fs::write(p.join("mine"), b"personal")?;
    assert!(setup::install(&p, b"exe", b"bad").is_err());
    assert_eq!(fs::read(p.join("mine"))?, b"personal");
    assert!(setup::install(&t.path().join("other"), b"exe", b"truncated").is_err());
    assert!(!t.path().join("other").exists());
    let empty = t.path().join("empty");
    fs::create_dir(&empty)?;
    assert!(setup::install(&empty, b"exe", b"bad").is_err());
    assert!(empty.is_dir());
    Ok(())
}
#[test]
fn malformed_update_and_downgrade_leave_state_unchanged() -> Result<()> {
    let (_t, root, bytes) = fresh()?;
    let mut state = State::read(&root)?;
    let before = fs::read(root.join(STATE))?;
    assert!(
        state
            .stage(
                &root,
                Release {
                    version: stable("0.1.0")?,
                    package: &bytes
                }
            )
            .is_err()
    );
    assert!(stage(&root, &payload(Some("../escaped"))?).is_err());
    assert!(stage(&root, &bytes[..bytes.len() / 2]).is_err());
    fs::write(root.join(NEXT), &bytes)?;
    assert!(prepare(&root, &mut state).is_err());
    assert_eq!(fs::read(root.join(STATE))?, before);
    assert!(!root.join("escaped").exists());
    state.current.checked_app(&root)?;
    Ok(())
}
#[test]
fn crash_before_confirmation_restarts_previous_binary() -> Result<()> {
    let (_t, root, bytes) = fresh()?;
    let old = State::read(&root)?.current;
    let trial = stage(&root, &bytes)?;
    let bad_dir = trial
        .current
        .checked_app(&root)?
        .parent()
        .unwrap()
        .to_owned();
    fs::write(bad_dir.join("fail"), b"")?;
    fs::write(root.join("ready"), b"stale")?;
    let messages = Cell::new(0);
    // Cold start after interruption is tested separately below.
    launch(&root, trial, &[], |_| messages.set(messages.get() + 1))?;
    assert_eq!(messages.get(), 1);
    assert_eq!(State::read(&root)?.current, old);
    assert!(
        stage(&root, &bytes).is_err(),
        "an automatic rollback must not authorize replay"
    );
    assert!(old.checked_app(&root)?.with_file_name("started").exists());
    assert!(!bad_dir.join(APP).exists());
    Ok(())
}
#[test]
fn healthy_trial_persists_then_corruption_recovers() -> Result<()> {
    let (_t, root, bytes) = fresh()?;
    let trial = stage(&root, &bytes)?;
    let next = trial.current.clone();
    launch(&root, trial, &[], |s| panic!("{s}"))?;
    let good = State::read(&root)?;
    assert!(!good.trial);
    assert_eq!(good.current, next);
    fs::write(
        next.checked_app(&root)?
            .with_file_name("media")
            .join("BitWave.Media.dll"),
        b"corrupt",
    )?;
    supervise(&root, good, &[], |_| {})?;
    assert_eq!(
        State::read(&root)?.current.version,
        env!("CARGO_PKG_VERSION")
    );
    Ok(())
}
#[test]
fn interrupted_activation_rolls_back_without_starting_candidate() -> Result<()> {
    let (_t, root, bytes) = fresh()?;
    let before = State::read(&root)?.current;
    stage(&root, &bytes)?;
    supervise(&root, State::read(&root)?, &[], |_| {})?;
    assert_eq!(State::read(&root)?.current, before);
    Ok(())
}
#[test]
fn version_directory_cannot_escape_installation() -> Result<()> {
    for version in ["..", r"..\app", "C:/User", "0.1.0+build", "0.67.0-beta.1"] {
        assert!(stable(version).is_err());
    }
    Ok(())
}

#[test]
fn three_bad_launches_restore_recorded_slot_and_clear_counter() -> Result<()> {
    let (_t, root, bytes) = fresh()?;
    let old = State::read(&root)?.current;
    let mut verified = stage(&root, &bytes)?;
    verified.trial = false;
    verified.save(&root)?;
    for expected in 1..=2 {
        assert_eq!(
            engine::record_exit(&root, &verified.current, true)?,
            expected
        );
    }
    assert_eq!(engine::record_exit(&root, &verified.current, false)?, 0);
    for expected in 1..=3 {
        assert_eq!(
            engine::record_exit(&root, &verified.current, true)?,
            expected
        );
    }
    supervise(&root, State::read(&root)?, &[], |_| {})?;
    let back = State::read(&root)?;
    assert_eq!(back.current, old);
    assert_eq!(back.highest, verified.highest);
    assert_eq!(engine::failures(&root, &back.current), 0);
    Ok(())
}
#[test]
fn repair_only_replaces_known_files_and_preserves_receipt() -> Result<()> {
    let (_t, root, bytes) = fresh()?;
    let state = State::read(&root)?;
    let dir = state
        .current
        .checked_app(&root)?
        .parent()
        .unwrap()
        .to_owned();
    fs::write(dir.join("notes.txt"), b"mine")?;
    fs::write(dir.join(APP), b"broken")?;
    fs::remove_file(dir.join(MEDIA))?;
    assert!(state.current.checked_app(&root).is_err());
    assert!(setup::restore_files(&root, &state, &payload(Some("../other"))?).is_err());
    setup::restore_files(&root, &state, &bytes)?;
    assert_eq!(fs::read(dir.join("notes.txt"))?, b"mine");
    assert_eq!(State::read(&root)?.current, state.current);
    state.current.checked_app(&root)?;
    assert_eq!(setup::detect_mode(&root), Some(false));
    assert!(setup::existing(&root, true).is_err());
    assert!(setup::existing(&root, false)?.is_some());
    Ok(())
}
#[test]
fn portable_registration_and_unrelated_paths_are_separate() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let app = dir.path().join("Přenosný klient");
    setup::install_tree(&app, b"MZ stub", &payload(None)?, None, true)?;
    assert_eq!(setup::detect_mode(&app), Some(true));
    assert_eq!(setup::detect_mode(dir.path()), None);
    assert!(setup::existing(&app, false).is_err());
    assert!(setup::existing(&app, true)?.is_some());
    assert!(setup::check_path(Path::new("../relative"), true, 100).is_err());
    assert!(!app.join("installed.bue").exists());
    Ok(())
}
#[test]
#[ignore = "uses the signed release installer in a disposable portable directory"]
fn setup_release_transition_and_repair() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("BitWave test");
    let release = PathBuf::from(std::env::var_os("OZ_TEST_RELEASE").unwrap());
    let container = fs::read(release.with_file_name("BitWave-win-Setup.exe"))?;
    let package = fs::read(&release)?;
    let split = container.len() - 48 - package.len();
    let bundle = setup::Bundle {
        image: container[..container.len() - 48].to_vec(),
        split,
    };
    assert_eq!(bundle.parts().1, package);
    let report = wizard::inspect(&bundle)?;
    println!(
        "Setup GPU: {}. AV1 [send, receive] masks: {:?}. Checks: {:?}",
        report.model, report.rates, report.features
    );
    assert_eq!(report.hashes.len(), FILES.len() + 2);
    let launcher = bundle.parts().0;
    assert!(launcher.windows(9).any(|s| s == b"asInvoker"));
    let options = setup::Options {
        path: root.clone(),
        portable: true,
        desktop: false,
        startup: false,
    };
    if let Some(previous) = std::env::var_os("OZ_TEST_PREVIOUS") {
        let data = fs::read(previous)?;
        let v = verify(&data)?;
        let original = v.release.version.to_string();
        fs::create_dir(&root)?;
        let previous = unpack(&root, &original, v.release.package)?;
        State {
            current: previous.clone(),
            previous: None,
            trial: false,
            highest: original,
        }
        .save(&root)?;
        write_new(&root.join(APP), b"MZ old launcher")?;
        setup::deploy(&bundle, &options, |_| {})?;
        let mut state = State::read(&root)?;
        assert_eq!(state.current, previous);
        prepare_file(&root, &mut state, engine::QUEUE)?;
        assert!(state.trial);
        assert_eq!(state.previous.as_ref(), Some(&previous));
        assert_eq!(state.current.version, env!("CARGO_PKG_VERSION"));
        state.trial = false;
        state.save(&root)?;
    } else {
        setup::deploy(&bundle, &options, |_| {})?;
    }
    let state = State::read(&root)?;
    let app = state.current.checked_app(&root)?;
    fs::write(&app, b"damaged")?;
    let cache = root.join(engine::CACHE);
    let mut tampered = package.clone();
    *tampered.last_mut().unwrap() ^= 1;
    fs::write(&cache, &tampered)?;
    assert!(setup::repair_cached(&root, &state).is_err());
    assert_eq!(fs::read(&app)?, b"damaged");
    fs::write(&cache, &package)?;
    setup::repair_cached(&root, &state)?;
    state.current.checked_app(&root)?;
    fs::remove_file(&app)?;
    setup::deploy(&bundle, &options, |_| {})?;
    state.current.checked_app(&root)?;
    let scan = diagnostics::Scan::check(&root, true, &report)?;
    assert_eq!(scan.checked, FILES.len() + 2);
    assert!(scan.issues.is_empty());
    assert_eq!(fs::read(root.join(APP))?, bundle.parts().0);
    assert!(!root.join("installed.bue").exists());

    // Exercise removal on the actual signed payload in a second private test
    // folder. The registration callback never touches the real user account.
    let account = tmp.path().join("Instalace pro účet");
    setup::install_tree(
        &account,
        launcher,
        bundle.check()?.release.package,
        Some(&package),
        false,
    )?;
    let installed = State::read(&account)?;
    installed.current.checked_app(&account)?;
    assert!(!setup::removal::remove_test_copy(
        &account,
        &installed,
        || Ok(())
    )?);
    assert!(!account.exists());
    state.current.checked_app(&root)?;
    Ok(())
}

#[test]
fn setup_scan_zip_manifest_and_repair_preserve_uppercase_receipt() -> Result<()> {
    let (_temp, root, bytes) = fresh()?;
    let mut state = State::read(&root)?;
    let dir = state
        .current
        .checked_app(&root)?
        .parent()
        .unwrap()
        .to_owned();
    let mut doc = serde_json::to_value(&state.current)?;
    for key in ["app", "media"] {
        doc[key] = doc[key].as_str().unwrap().to_uppercase().into();
    }
    let report = diagnostics::Report {
        slot: Some(state.current.clone()),
        hashes: vec![
            (APP, sha(&fs::read(dir.join(APP))?)),
            (MEDIA, sha(&fs::read(dir.join(MEDIA))?)),
        ],
        ..Default::default()
    };
    fs::remove_file(root.join("installed.bue"))?;
    state.current = serde_json::from_value(doc)?;
    state.save(&root)?;
    let receipt = state.current.receipt()?;
    fs::remove_file(dir.join(MEDIA))?;
    fs::write(dir.join(APP), b"MZ broken")?;
    let scan = diagnostics::Scan::check(&root, true, &report)?;
    assert_eq!(scan.issues, vec![(APP, false), (MEDIA, true)]);
    setup::restore_files(&root, &state, &bytes)?;
    assert_eq!(State::read(&root)?.current.receipt()?, receipt);
    assert!(
        diagnostics::Scan::check(&root, true, &report)?
            .issues
            .is_empty()
    );
    let mut changed = serde_json::to_value(&state.current)?;
    changed["media"] = "0".repeat(64).into();
    state.current = serde_json::from_value(changed)?;
    state.save(&root)?;
    assert!(diagnostics::Scan::check(&root, true, &report).is_err());
    assert!(setup::restore_files(&root, &state, &bytes).is_err());
    Ok(())
}
#[test]
fn repair_sharing_violation_restores_first_file_and_keeps_foreign_data() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let (_temp, root, bytes) = fresh()?;
    let state = State::read(&root)?;
    let app = state.current.checked_app(&root)?;
    let media = app.parent().unwrap().join(MEDIA);
    fs::write(&app, b"old content")?;
    fs::write(&media, b"damaged media")?;
    fs::write(root.join("custom.txt"), b"mine")?;
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&media)?;
    let error = setup::restore_files(&root, &state, &bytes).unwrap_err();
    assert!(error.to_string().contains("rolled back"), "{error:#}");
    assert_eq!(fs::read(&app)?, b"old content");
    assert_eq!(fs::read(root.join("custom.txt"))?, b"mine");
    assert_eq!(State::read(&root)?, state);
    drop(locked);
    setup::restore_files(&root, &state, &bytes)?;
    state.current.checked_app(&root)?;
    Ok(())
}
#[test]
fn setup_reverts_new_queue_and_existing_launcher_on_late_failure() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    write_new(&root.join(APP), b"previous")?;
    let mut changes = replacement::Batch::new(root)?;
    changes.add(root, APP, b"new")?;
    changes.add(root, engine::QUEUE, b"new queue")?;
    changes.apply()?;
    assert_eq!(fs::read(root.join(APP))?, b"new");
    assert!(
        changes
            .finish(Err(anyhow::anyhow!("simulated policy write error")))
            .is_err()
    );
    assert_eq!(fs::read(root.join(APP))?, b"previous");
    assert!(!root.join(engine::QUEUE).exists());
    Ok(())
}
#[test]
fn setup_blocked_while_launcher_owns_lock() -> Result<()> {
    let (_temp, root, _) = fresh()?;
    let state = State::read(&root)?;
    let lock = fs::File::create_new(root.join("engine.lock"))?;
    lock.try_lock()?;
    assert!(diagnostics::busy(&root, &state));
    drop(lock);
    assert!(!diagnostics::busy(&root, &state));
    Ok(())
}
#[test]
fn setup_anonymous_diagnostics_exclude_user_data() -> Result<()> {
    let report = diagnostics::Report {
        model: "sensitive-adapter-name".into(),
        measured: true,
        features: [true, true, true, true, false, true, true],
        rates: [[31, 7]; 4],
        ..Default::default()
    };
    let scan = diagnostics::Scan {
        issues: vec![("sensitive-filename", true)],
        ..Default::default()
    };
    let raw = String::from_utf8(report.export(Some(&scan))?)?;
    assert!(!raw.contains("sensitive"));
    let json: serde_json::Value = serde_json::from_str(&raw)?;
    assert_eq!(json["av1"][3]["encode_max"], "60 FPS");
    assert_eq!(json["av1"][3]["decode_max"], "30 FPS");
    assert_eq!(json["mismatches"], 1);
    assert!(report.advice(false).contains("SDR"));
    assert_eq!(diagnostics::fps(0), "—");
    Ok(())
}
