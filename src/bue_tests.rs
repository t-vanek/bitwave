use super::*;
use aws_lc_rs::signature::{KeyPair, ML_DSA_65_SIGNING, PqdsaKeyPair};
use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use guard::Trust;
use ring::signature::Ed25519KeyPair;
struct Pair(Ed25519KeyPair, PqdsaKeyPair);
impl Pair {
    fn new() -> Self {
        Self(
            Ed25519KeyPair::from_seed_unchecked(&rand::random::<[u8; 32]>()).unwrap(),
            PqdsaKeyPair::from_seed(&ML_DSA_65_SIGNING, &rand::random::<[u8; 32]>()).unwrap(),
        )
    }
    fn public(&self) -> Public {
        use ring::signature::KeyPair as _;
        Public {
            ed: B64.encode(self.0.public_key()),
            ml: B64.encode(self.1.public_key()),
        }
    }
    fn sign(&self, body: &[u8]) -> Vec<u8> {
        let mut sig = vec![0; SIG];
        sig[..64].copy_from_slice(self.0.sign(body).as_ref());
        assert_eq!(self.1.sign(body, &mut sig[64..]).unwrap(), SIG - 64);
        sig
    }
}
fn start() -> (Chain, [Pair; 3], Pair) {
    let roots = std::array::from_fn(|_| Pair::new());
    let owner = Pair::new();
    let initial = Keys {
        generation: 1,
        previous: String::new(),
        roots: roots.each_ref().map(Pair::public),
        publisher: Some(owner.public()),
    };
    (
        Chain {
            initial,
            changes: vec![],
        },
        roots,
        owner,
    )
}
fn next(chain: &Chain, publisher: Option<&Pair>, roots: [Public; 3], signers: &[&Pair]) -> Chain {
    let keys = Keys {
        generation: chain.head().generation + 1,
        previous: chain.head().id(),
        roots,
        publisher: publisher.map(Pair::public),
    };
    let votes = signers
        .iter()
        .map(|k| Vote {
            root: k.public().id(),
            signature: B64.encode(k.sign(&keys.body().unwrap())),
        })
        .collect();
    let mut c = chain.clone();
    c.changes.push(Transition { keys, votes });
    c
}
fn package(c: &Chain, pair: &Pair, version: &str, content: u8) -> Vec<u8> {
    let bytes = [80, 75, 3, 4, content];
    let h = Header {
        format: "BitWave/2".into(),
        version: version.into(),
        platform: "win-x64".into(),
        profile: PROFILE,
        chain: c.clone(),
        payload_sha384: hash(&bytes),
    };
    let head = serde_json::to_vec(&h).unwrap();
    [
        MAGIC.as_slice(),
        &(head.len() as u32).to_le_bytes(),
        &head,
        &pair.sign(&message(&head)),
        &bytes,
    ]
    .concat()
}
#[test]
fn both_signatures_are_mandatory_and_bound_to_the_same_release() -> Result<()> {
    let (chain, _, owner) = start();
    let data = package(&chain, &owner, "0.69.0", 1);
    verify_with(&data, &chain.initial)?;
    assert!(verify(&data).is_err());
    let sig = 12 + u32::from_le_bytes(data[8..12].try_into()?) as usize;
    for at in [0, 8, 15, sig, sig + 64, sig + SIG - 1, data.len() - 1] {
        let mut altered = data.clone();
        altered[at] ^= 1;
        assert!(verify_with(&altered, &chain.initial).is_err());
    }
    let second = package(&chain, &owner, "0.70.0", 1);
    let mut mixed = data.clone();
    mixed[sig + 64..sig + SIG].copy_from_slice(&second[sig + 64..sig + SIG]);
    assert!(verify_with(&mixed, &chain.initial).is_err());
    for end in [0, 8, 11, sig + 64, data.len() - 1] {
        assert!(verify_with(&data[..end], &chain.initial).is_err())
    }
    Ok(())
}
#[test]
fn rotation_requires_distinct_majorities_from_both_root_sets() -> Result<()> {
    let (chain, roots, owner) = start();
    let replacements: [Pair; 3] = std::array::from_fn(|_| Pair::new());
    let keys = replacements.each_ref().map(Pair::public);
    let change = |votes: &[&Pair]| next(&chain, Some(&owner), keys.clone(), votes);
    for votes in [
        &[&roots[0], &roots[1]][..],
        &[&replacements[0], &replacements[1]],
        &[&roots[0], &roots[0], &replacements[0], &replacements[1]],
    ] {
        assert!(change(votes).validate(&chain.initial).is_err());
    }
    let mut ok = change(&[&roots[0], &roots[1], &replacements[0], &replacements[1]]);
    ok.validate(&chain.initial)?;
    ok.changes[0].votes[0].signature.clear();
    assert!(ok.validate(&chain.initial).is_err());
    Ok(())
}
#[test]
fn revocation_blocks_cached_and_future_releases_and_key_reuse() -> Result<()> {
    let (original, r, owner) = start();
    let quorum = [&r[0], &r[2]];
    let revoke = next(&original, None, original.initial.roots.clone(), &quorum);
    revoke.validate(&original.initial)?;
    assert!(verify_with(&package(&revoke, &owner, "0.69.0", 0), &original.initial).is_err());
    let restore = next(
        &revoke,
        Some(&owner),
        original.initial.roots.clone(),
        &quorum,
    );
    assert!(restore.validate(&original.initial).is_err());
    let replacement = Pair::new();
    let fresh = next(
        &revoke,
        Some(&replacement),
        original.initial.roots.clone(),
        &quorum,
    );
    fresh.validate(&original.initial)?;
    let dir = tempfile::tempdir()?;
    let tx = |c: &Chain| {
        guard::transaction_at(dir.path(), &original.initial, |t| Ok(((), t.advance(c)?)))
    };
    tx(&revoke)?;
    assert!(tx(&original).is_err());
    let release = package(&original, &owner, "99.0.0", 1);
    let signed = verify_with(&release, &original.initial)?;
    assert!(
        guard::transaction_at(dir.path(), &original.initial, |t| Ok((
            (),
            t.admit(&signed, false)?
        )))
        .is_err()
    );
    let fork = next(
        &original,
        Some(&replacement),
        original.initial.roots.clone(),
        &quorum,
    );
    fork.validate(&original.initial)?;
    assert!(tx(&fork).is_err());
    tx(&fresh)?;
    assert!(verify_with(&package(&fresh, &owner, "0.70.0", 1), &original.initial).is_err());
    verify_with(
        &package(&fresh, &replacement, "0.70.0", 1),
        &original.initial,
    )?;
    Ok(())
}
#[test]
fn same_version_substitution_and_downgrade_fail_after_restart() -> Result<()> {
    let (c, _, owner) = start();
    let dir = tempfile::tempdir()?;
    let accept = |version: &str, contents: u8, stage: bool| {
        let bytes = package(&c, &owner, version, contents);
        let release = verify_with(&bytes, &c.initial)?;
        guard::transaction_at(dir.path(), &c.initial, |t| {
            let mut changed = t.admit(&release, stage)?;
            if stage {
                changed |= t.record_install(&release.release.version)?;
            }
            Ok(((), changed))
        })
    };
    let build = env!("CARGO_PKG_VERSION");
    let mut next = stable(build)?;
    next.patch += 1;
    let next = next.to_string();
    accept(build, 1, false)?;
    accept(build, 1, true)?;
    accept(build, 1, false)?;
    assert!(accept(build, 1, true).is_err());
    assert!(accept(build, 2, false).is_err());
    assert!(accept("0.69.0", 1, true).is_err());
    let path = dir.path().join("policy.dpapi");
    std::fs::write(&path, b"broken")?;
    assert!(accept(&next, 1, true).is_err());
    std::fs::remove_file(path)?;
    assert!(accept(&next, 1, true).is_err());
    Ok(())
}
#[test]
fn signed_full_release_can_skip_intermediate_versions_and_key_rotations() -> Result<()> {
    let (first, roots, _) = start();
    let quorum = [&roots[0], &roots[1]];
    let owner = Pair::new();
    let second = next(
        &first,
        Some(&Pair::new()),
        first.initial.roots.clone(),
        &quorum,
    );
    let third = next(&second, Some(&owner), first.initial.roots.clone(), &quorum);
    let mut trust = Trust::fresh(&first.initial);
    trust.record_install(&stable("1.0.0")?)?;
    let data = package(&third, &owner, "3.0.0", 3);
    let verified = verify_with(&data, &first.initial)?;
    trust.admit(&verified, true)?;
    trust.record_install(&verified.release.version)?;
    assert_eq!(trust.installed, "3.0.0");
    assert_eq!(trust.chain.head().generation, 3);
    let older = package(&third, &owner, "2.0.0", 2);
    assert!(
        trust
            .admit(&verify_with(&older, &first.initial)?, true)
            .is_err()
    );
    Ok(())
}

#[test]
fn invalid_components_or_noncontiguous_steps_are_rejected() {
    let (c, r, _) = start();
    let mut trust = Trust::fresh(&c.initial);
    assert!(trust.record_install(&stable("0.70.0").unwrap()).unwrap());
    assert!(trust.record_install(&stable("0.69.0").unwrap()).is_err());
    let mut overlap = c.initial.roots.clone();
    overlap[1].ml = overlap[0].ml.clone();
    assert!(
        next(&c, None, overlap, &[&r[0], &r[1], &r[2]])
            .validate(&c.initial)
            .is_err()
    );
    let mut changed = next(&c, None, c.initial.roots.clone(), &[&r[0], &r[1]]);
    changed.changes[0].keys.generation = 3;
    assert!(changed.validate(&c.initial).is_err());
}
