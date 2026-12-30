use super::*;
fn setup() -> Result<(Ticket, archive::Archive, Book)> {
    let mut t = create(false, false)?;
    let mut a = archive::Archive::new(&t);
    a.use_profile()?;
    let seed = take_seed(&mut t);
    let b = Book::open(&t, &a, seed, false)?.unwrap();
    Ok((t, a, b))
}
fn change(b: &Book, p: Hash, action: Action) -> Command {
    let g = b.current().unwrap();
    Command {
        scope: g.state.scope,
        base: g.id(),
        profile: p,
        action,
    }
}
#[test]
fn membership_request_ticket_is_not_a_credential() -> Result<()> {
    let (t, _, book) = setup()?;
    let shared = t.share()?;
    let mut unconsumed = create(false, true)?;
    let mut copy = parse_ticket(&unconsumed.share()?)?;
    assert!(take_seed(&mut unconsumed).is_some());
    assert!(take_seed(&mut copy).is_none());
    let mut request = parse_ticket(&shared)?;
    assert_ne!(request.0, book.current()?.key);
    assert_eq!(request.anchor().unwrap().owner, book.owner);
    let ordinary = Ticket(request.0, Route::Dht);
    assert_ne!(archive::scope(&request), archive::scope(&ordinary));
    assert_ne!(nearby::tag(&request), nearby::tag(&ordinary));
    request.0[0] ^= 1;
    assert!(parse_ticket(&request.code()?).is_err());
    Ok(())
}
#[test]
fn membership_device_changes_and_ban_survive_stale_snapshots() -> Result<()> {
    let (t, a, mut b) = setup()?;
    let client = archive::Archive::new(&t);
    let profile = client.public();
    let device = client.device();
    let mut replica = Book::open(&t, &client, None, false)?.unwrap();
    let approve = change(
        &b,
        profile,
        Action::Approve {
            request: rand::random(),
            device,
        },
    );
    assert!(b.edit(&t, &client, &approve).is_err());
    b.edit(&t, &a, &approve)?;
    assert!(b.edit(&t, &a, &approve).is_err());
    let first = b.current()?.clone();
    assert!(replica.install(&t, first.clone(), profile, device)?);
    let extra = rand::random();
    let obsolete_revoke = change(&b, profile, Action::Revoke);
    b.edit(
        &t,
        &a,
        &change(
            &b,
            profile,
            Action::Approve {
                request: rand::random(),
                device: extra,
            },
        ),
    )?;
    assert_eq!(
        first.state.entries[&profile].id,
        b.current()?.state.entries[&profile].id
    );
    assert!(b.edit(&t, &a, &obsolete_revoke).is_err());
    b.edit(&t, &a, &change(&b, profile, Action::RemoveDevice(extra)))?;
    let rotated = b.current()?.clone();
    assert_ne!(rotated.key, first.key);
    assert!(!rotated.state.allows(profile, extra));
    assert!(replica.install(&t, rotated.clone(), profile, device)?);
    assert!(replica.install(&t, first, profile, device).is_err());
    b.edit(&t, &a, &change(&b, profile, Action::Revoke))?;
    assert!(b.current()?.state.revoked(profile));
    let mut restored = archive::Archive::new(&t);
    restored.set_test_profile(client.custom_signer().clone());
    assert_eq!(profile, restored.public());
    assert_ne!(device, restored.device());
    let fresh = Action::Approve {
        request: rand::random(),
        device: restored.device(),
    };
    assert!(b.edit(&t, &a, &change(&b, profile, fresh)).is_err());
    let mut recovered = Book::open(&t, &restored, None, false)?.unwrap();
    assert!(
        recovered
            .install(&t, rotated.clone(), profile, restored.device())
            .is_err()
    );
    assert!(
        replica
            .install(&t, b.current()?.clone(), profile, device)
            .unwrap_err()
            .is::<StopAccess>()
    );
    assert!(!b.current()?.state.allows(profile, device));
    assert!(
        b.edit(&t, &a, &change(&b, profile, approve.action))
            .is_err()
    );
    assert!(
        b.edit(&t, &a, &change(&b, a.public(), Action::Revoke))
            .is_err()
    );
    let mut forged = b.current()?.clone();
    forged.state.entries.get_mut(&profile).unwrap().revoked = false;
    forged
        .state
        .entries
        .get_mut(&profile)
        .unwrap()
        .devices
        .insert(device);
    assert!(replica.install(&t, forged, profile, device).is_err());
    b.edit(&t, &a, &change(&b, profile, Action::Reopen))?;
    assert!(!b.current()?.state.allows(profile, device));
    b.edit(&t, &a, &change(&b, profile, approve.action))?;
    assert_ne!(
        rotated.state.entries[&profile].id,
        b.current()?.state.entries[&profile].id
    );
    Ok(())
}

#[test]
fn membership_issuer_survives_counter_reset_but_not_profile_restore() -> Result<()> {
    let (t, a, mut book) = setup()?;
    let old = book.current()?.clone();
    let mut restarted = archive::Archive::new(&t);
    restarted.use_profile()?;
    assert_eq!(a.public(), restarted.public());
    assert_ne!(a.device(), restarted.device());
    assert!(Book::open(&t, &restarted, None, false).is_err());
    book.refresh_writer(&t, &restarted)?;
    let new = book.current()?;
    assert_ne!(new.key, old.key);
    assert_eq!(new.state.previous, old.id());
    assert!(new.state.allows(a.public(), restarted.device()));
    assert!(!new.state.allows(a.public(), a.device()));
    let mut tampered = new.clone();
    tampered.endorsement = old.endorsement.clone();
    assert!(tampered.verify(&t).is_err());
    Ok(())
}
#[test]
fn membership_verified_updates_stop_on_storage_failure() -> Result<()> {
    let (t, a, mut b) = setup()?;
    let client = archive::Archive::new(&t);
    let p = client.public();
    let d = client.device();
    let mut copy = Book::open(&t, &client, None, false)?.unwrap();
    b.edit(
        &t,
        &a,
        &change(
            &b,
            p,
            Action::Approve {
                request: rand::random(),
                device: d,
            },
        ),
    )?;
    let temp = tempfile::tempdir()?;
    let file = temp.path().join("unavailable");
    std::fs::write(&file, [])?;
    copy.path = Some(file.join("register"));
    let grant = b.current()?.clone();
    let mut invalid = grant.clone();
    invalid.signature[0] ^= 1;
    assert!(
        !copy
            .install(&t, invalid, p, d)
            .unwrap_err()
            .is::<StopAccess>()
    );
    assert!(
        copy.install(&t, grant, p, d)
            .unwrap_err()
            .is::<StopAccess>()
    );
    Ok(())
}
