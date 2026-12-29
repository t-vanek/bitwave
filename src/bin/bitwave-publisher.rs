//! Offline tooling only. This executable and the private key files are never packaged.
#[path = "../bue_policy.rs"]
mod policy;
#[path = "../dpapi.rs"]
mod protection;
use anyhow::{Context, Result, bail, ensure};
use aws_lc_rs::signature::{KeyPair, ML_DSA_65_SIGNING, PqdsaKeyPair};
use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use policy::*;
use ring::signature::Ed25519KeyPair;
use serde::{Serialize, de::DeserializeOwned};
use std::{fs, io::Write, path::Path};
use zeroize::Zeroizing;

struct Pair {
    ed: Ed25519KeyPair,
    ml: PqdsaKeyPair,
}
impl Pair {
    fn new(raw: &[u8]) -> Result<Self> {
        ensure!(raw.len() == 64);
        let ed = Ed25519KeyPair::from_seed_unchecked(&raw[..32])
            .map_err(|_| anyhow::anyhow!("Ed25519"))?;
        let ml = PqdsaKeyPair::from_seed(&ML_DSA_65_SIGNING, &raw[32..])
            .map_err(|_| anyhow::anyhow!("ML-DSA-65"))?;
        Ok(Self { ed, ml })
    }
    fn read(path: &str) -> Result<Self> {
        let bytes = Zeroizing::new(protection::dpapi(&fs::read(path)?, false)?);
        Self::new(&bytes)
    }
    fn public(&self) -> Public {
        use ring::signature::KeyPair as _;
        Public {
            ed: B64.encode(self.ed.public_key()),
            ml: B64.encode(self.ml.public_key()),
        }
    }
    fn sign(&self, data: &[u8]) -> Result<Vec<u8>> {
        let mut sig = vec![0; SIG];
        sig[..64].copy_from_slice(self.ed.sign(data).as_ref());
        let n = self
            .ml
            .sign(data, &mut sig[64..])
            .map_err(|_| anyhow::anyhow!("ML-DSA-65"))?;
        ensure!(n == SIG - 64);
        self.public().verify(data, &sig)?;
        Ok(sig)
    }
}
fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(path)?;
    Ok(())
}
fn json<T: Serialize>(path: &Path, data: &T) -> Result<()> {
    write(path, &serde_json::to_vec(data)?)
}
fn read<T: DeserializeOwned>(path: &str) -> Result<T> {
    ensure!(fs::metadata(path)?.len() <= MAX_POLICY as u64);
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn keygen(base: &Path) -> Result<Public> {
    let bytes = Zeroizing::new(rand::random::<[u8; 64]>());
    let public = Pair::new(bytes.as_ref())?.public();
    write(
        &base.with_extension("dpapi"),
        &protection::dpapi(bytes.as_ref(), true)?,
    )?;
    json(&base.with_extension("pub"), &public)?;
    Ok(public)
}
fn initial(dir: &Path, roots: [Public; 3], publisher: Public) -> Result<()> {
    let initial = Keys {
        generation: 1,
        previous: String::new(),
        roots,
        publisher: Some(publisher),
    };
    let chain = Chain {
        initial,
        changes: vec![],
    };
    chain.validate(&chain.initial)?;
    json(&dir.join("bue_roots.json"), &chain.initial)?;
    json(&dir.join("1.bwkeys"), &chain)?;
    println!("Root set {}", chain.initial.id());
    Ok(())
}
fn verified(path: &str, root: &str) -> Result<Chain> {
    let p: Chain = read(path)?;
    p.validate(&read(root)?)?;
    Ok(p)
}
fn run(a: &[String]) -> Result<()> {
    let args: Vec<_> = a.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["init-local", dir] => {
            let dir = Path::new(dir);
            fs::create_dir(dir)?;
            let roots = [
                keygen(&dir.join("root1"))?,
                keygen(&dir.join("root2"))?,
                keygen(&dir.join("root3"))?,
            ];
            initial(dir, roots, keygen(&dir.join("publisher"))?)?;
        }
        ["keygen", name] => println!("{}", keygen(Path::new(name))?.id()),
        ["init", dir, a, b, c, p] => {
            initial(Path::new(dir), [read(a)?, read(b)?, read(c)?], read(p)?)?
        }
        ["successor", root, old, next] => {
            let old = verified(old, root)?;
            let next = verified(next, root)?;
            ensure!(
                next.extends(&old) && next.changes.len() > old.changes.len(),
                "Nesouvisející nebo starší generace."
            );
            println!("Verified successor {}", next.head().id());
        }
        ["inspect", root, file] => {
            let chain = verified(file, root)?;
            println!(
                "Generation {}, state {}, publisher {:?}",
                chain.head().generation,
                chain.head().id(),
                chain.head().publisher.as_ref().map(Public::id)
            );
        }
        ["propose", root, old, publisher, out, roots @ ..] => {
            let mut chain = verified(old, root)?;
            let mut keys = chain.head().clone();
            keys.previous = keys.id();
            keys.generation += 1;
            if *publisher != "=" {
                keys.publisher = if *publisher == "-" {
                    None
                } else {
                    Some(read(publisher)?)
                };
            }
            if let [a, b, c] = roots {
                keys.roots = [read(a)?, read(b)?, read(c)?]
            } else {
                ensure!(roots.is_empty())
            }
            println!("Proposed generation {} {}", keys.generation, keys.id());
            chain.changes.push(Transition {
                keys,
                votes: vec![],
            });
            json(Path::new(out), &chain)?;
        }
        ["review", root, proposal] => {
            let mut chain: Chain = read(proposal)?;
            let step = chain.changes.pop().context("Chybí změna.")?;
            chain.validate(&read(root)?)?;
            let old = chain.head();
            ensure!(step.keys.previous == old.id() && step.keys.generation == old.generation + 1);
            println!(
                "Previous {}\nGeneration {}\nPublisher {:?}",
                old.id(),
                step.keys.generation,
                step.keys.publisher.as_ref().map(Public::id)
            );
            for k in &step.keys.roots {
                println!("Root {}", k.id());
            }
            println!("Proposal {}", step.keys.id());
        }
        ["approve", root, proposal, expected, secret, out] => {
            let mut chain: Chain = read(proposal)?;
            let mut step = chain.changes.pop().context("Chybí změna.")?;
            chain.validate(&read(root)?)?;
            let old = chain.head();
            ensure!(
                step.keys.id() == *expected
                    && step.keys.previous == old.id()
                    && step.keys.generation == old.generation + 1,
                "Nesouhlasí schvalovaná změna."
            );
            let signer = Pair::read(secret)?;
            let public = signer.public();
            ensure!(old.roots.contains(&public) || step.keys.roots.contains(&public));
            ensure!(step.votes.iter().all(|v| v.root != public.id()) && step.votes.len() < 6);
            let signature = B64.encode(signer.sign(&step.keys.body()?)?);
            step.votes.push(Vote {
                root: public.id(),
                signature,
            });
            chain.changes.push(step);
            if chain.validate(&chain.initial).is_ok() {
                println!("Quorum verified")
            } else {
                println!("Not publishable yet. Run inspect after approval.")
            }
            json(Path::new(out), &chain)?;
        }
        ["sign", root, policy, secret, version, payload, out] => {
            let v = semver::Version::parse(version)?;
            ensure!(v.pre.is_empty() && v.build.is_empty() && v.to_string() == *version);
            let chain = verified(policy, root)?;
            let signer = Pair::read(secret)?;
            ensure!(
                chain.head().publisher.as_ref() == Some(&signer.public()),
                "Podpisový klíč není aktivní."
            );
            let bytes = fs::read(payload)?;
            ensure!(bytes.starts_with(b"PK\x03\x04"));
            let head = serde_json::to_vec(&Header {
                format: "BitWave/2".into(),
                platform: "win-x64".into(),
                profile: 1,
                version: v.to_string(),
                payload_sha384: hash(&bytes),
                chain,
            })?;
            ensure!(head.len() <= MAX_POLICY && bytes.len() + head.len() + SIG + 12 <= 160 << 20);
            let sig = signer.sign(&message(&head))?;
            let data = [
                MAGIC.as_slice(),
                &(head.len() as u32).to_le_bytes(),
                &head,
                &sig,
                &bytes,
            ]
            .concat();
            write(Path::new(out), &data)?;
        }
        _ => bail!(
            "Commands: init-local, keygen, init, inspect, propose, review, approve, successor, sign. See docs/BUE.md."
        ),
    }
    Ok(())
}
fn main() -> Result<()> {
    run(&std::env::args().skip(1).collect::<Vec<_>>())
}
