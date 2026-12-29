use super::*;

#[test]
fn bitwave_profile_migrates_all_files_once_and_keeps_encrypted_bytes() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let old = temp.path().join(LEGACY_PROFILE);
    let new = temp.path().join("BitWave");
    fs::create_dir_all(old.join("chat/segments"))?;
    let sealed = protect(b"test identity", true)?;
    let files = [
        "wallet.dpapi",
        "rooms.dpapi",
        "rooms.tabs",
        "rooms.ambience",
        "endpoint.dpapi",
        "chat/segments/first",
        "start.log",
        "media.json",
        "other",
    ];
    for name in files {
        fs::write(old.join(name), &sealed)?;
    }
    drop(lock_file(&old.join("profile.lock"))?);
    let guard = claim_at(&new)?;
    assert!(!old.try_exists()?);
    assert!(claim_at(&new).is_err());
    drop(guard);
    let _guard = claim_at(&new)?;
    for name in files {
        assert_eq!(fs::read(new.join(name))?, sealed);
    }
    assert_eq!(
        protect(&fs::read(new.join("wallet.dpapi"))?, false)?,
        b"test identity"
    );
    Ok(())
}

#[test]
fn bitwave_profile_never_merges_or_replaces_two_profiles() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let old = temp.path().join(LEGACY_PROFILE);
    let new = temp.path().join("BitWave");
    drop(claim_at(&new)?);
    fs::write(new.join("wallet.dpapi"), b"new")?;
    fs::create_dir(&old)?;
    fs::write(old.join("wallet.dpapi"), b"old")?;
    assert!(claim_at(&new).is_err());
    assert_eq!(fs::read(old.join("wallet.dpapi"))?, b"old");
    assert_eq!(fs::read(new.join("wallet.dpapi"))?, b"new");
    Ok(())
}

#[test]
fn bitwave_profile_does_not_move_busy_or_invalid_profiles() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let old = temp.path().join(LEGACY_PROFILE);
    let new = temp.path().join("BitWave");
    fs::create_dir(&old)?;
    let guard = lock_file(&old.join("profile.lock"))?;
    assert!(claim_at(&new).is_err());
    assert!(old.is_dir() && !new.try_exists()?);
    drop(guard);
    fs::write(&new, b"occupied")?;
    assert!(claim_at(&new).is_err());
    assert!(old.is_dir());
    assert_eq!(fs::read(&new)?, b"occupied");
    Ok(())
}

#[test]
fn device_envelope_preserves_dpapi_commitments_and_rejects_plain_downgrades() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("wallet.dpapi");
    let plain = b"temporary identity data";
    let original = protect(plain, true)?;
    let digest = checkpoint_digest(&original)?;
    fs::write(&path, &original)?;
    test_migrate(dir.path())?;
    let current = fs::read(&path)?;
    assert_eq!(current.len(), original.len() + OVERHEAD);
    assert_eq!(digest, checkpoint_digest(&current)?);
    assert_eq!(protect(&current, false)?, plain);
    assert!(dpapi(&current, false).is_err());
    assert!(protect(&original, false).is_err());
    assert!(checkpoint_digest(&original).is_err());
    let other = protect(plain, true)?;
    assert_ne!(other, current);
    lock();
    assert!(protect(&current, false).is_err());
    assert!(protect(plain, true).is_err());
    assert!(checkpoint_digest(&current).is_err());
    activate(Zeroizing::new([1u8; 32]));
    assert!(protect(&current, false).is_err());
    test_unlock();
    for at in [0, 8, 24, 36, current.len() - 1] {
        let mut damaged = current.clone();
        damaged[at] ^= 1;
        assert!(protect(&damaged, false).is_err());
    }
    assert!(protect(&current[..current.len() - 1], false).is_err());
    assert_eq!(protect(&other, false)?, plain);
    Ok(())
}

#[test]
fn interrupt_and_resume_partial_conversion_with_disk_failure() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("rooms.dpapi");
    let a = dpapi(b"rooms", true)?;
    fs::write(&path, &a)?;
    test_migrate(dir.path())?;
    let converted = fs::read(&path)?;
    let second = dir.path().join("rooms.read");
    let b = dpapi(b"reads", true)?;
    fs::write(&second, &b)?;
    let progress = Progress::default();
    progress.canceled.store(true, Ordering::Release);
    assert!(convert(dir.path(), &Zeroizing::new([67; 32]), &progress).is_err());
    durable::FAIL_RENAME.set(Some("read"));
    assert!(test_migrate(dir.path()).is_err());
    assert_eq!(fs::read(&second)?, b);
    test_migrate(dir.path())?;
    assert_eq!(fs::read(&path)?, converted);
    assert_eq!(protect(&fs::read(&second)?, false)?, b"reads");
    let mut broken = converted;
    broken[9] ^= 1;
    fs::write(&path, &broken)?;
    assert!(test_migrate(dir.path()).is_err());
    assert_eq!(fs::read(&path)?, broken);
    Ok(())
}

#[test]
fn bootstrap_is_separate_and_missing_or_invalid_header_stops_startup() -> Result<()> {
    let dir = tempfile::tempdir()?;
    set(Mode::Locked);
    assert_eq!(inspect(dir.path())?, Status::Off);
    save_bootstrap(&dir.path().join(REQUEST), REQUEST_DATA)?;
    assert_eq!(inspect(dir.path())?, Status::Requested);
    save_bootstrap(&dir.path().join(MARKER), ENABLED)?;
    assert!(inspect(dir.path()).is_err());
    save_bootstrap(&dir.path().join(HEADER), b"invalid")?;
    assert!(inspect(dir.path()).is_err());
    assert!(protect(b"must not save", true).is_err());
    Ok(())
}

#[test]
fn another_session_cannot_open_an_active_profile() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("profile.lock");
    let guard = lock_file(&file)?;
    assert!(lock_file(&file).is_err());
    drop(guard);
    drop(lock_file(&file)?);
    Ok(())
}
