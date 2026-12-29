//! Public trust metadata. The first generation is pinned in the client and the launcher.
//! Each transition needs a majority of both the outgoing and the incoming root sets.
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use ring::{digest, signature};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const SIG: usize = 64 + 3309;
pub const MAX_POLICY: usize = 2 * 1024 * 1024;
pub const MAGIC: &[u8; 8] = b"BUE2HYB\0";
pub const RELEASE: &[u8] = b"BitWave/release/win-x64/2\0";
pub const ROTATION: &[u8] = b"BitWave/root-transition/2\0";

pub fn hash(data: &[u8]) -> String {
    B64.encode(digest::digest(&digest::SHA384, data))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Public {
    pub ed: String,
    pub ml: String,
}
impl Public {
    pub fn id(&self) -> String {
        hash(&serde_json::to_vec(self).expect("strings"))
    }
    fn check(&self) -> Result<()> {
        for (s, n) in [(&self.ed, 32), (&self.ml, 1952)] {
            let bytes = B64.decode(s)?;
            ensure!(
                bytes.len() == n && B64.encode(&bytes) == *s && bytes.iter().any(|b| *b != 0),
                "Neplatný veřejný klíč."
            );
        }
        Ok(())
    }
    pub fn verify(&self, body: &[u8], sig: &[u8]) -> Result<()> {
        ensure!(sig.len() == SIG, "Chybí jeden z podpisů aktualizace.");
        signature::UnparsedPublicKey::new(&signature::ED25519, B64.decode(&self.ed)?)
            .verify(body, &sig[..64])
            .map_err(|_| anyhow::anyhow!("Neplatný podpis Ed25519."))?;
        use aws_lc_rs::signature::{ML_DSA_65, UnparsedPublicKey};
        UnparsedPublicKey::new(&ML_DSA_65, B64.decode(&self.ml)?)
            .verify(body, &sig[64..])
            .map_err(|_| anyhow::anyhow!("Neplatný podpis ML-DSA-65."))?;
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Keys {
    pub generation: u64,
    pub previous: String,
    pub roots: [Public; 3],
    pub publisher: Option<Public>,
}
impl Keys {
    pub fn id(&self) -> String {
        hash(&serde_json::to_vec(self).expect("keys"))
    }
    pub fn body(&self) -> Result<Vec<u8>> {
        Ok([ROTATION, &serde_json::to_vec(self)?].concat())
    }
    fn members(&self) -> impl Iterator<Item = &Public> {
        self.roots.iter().chain(self.publisher.iter())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vote {
    pub root: String,
    pub signature: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    pub keys: Keys,
    pub votes: Vec<Vote>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chain {
    pub initial: Keys,
    pub changes: Vec<Transition>,
}
impl Chain {
    pub fn head(&self) -> &Keys {
        self.changes
            .last()
            .map(|t| &t.keys)
            .unwrap_or(&self.initial)
    }
    pub fn extends(&self, old: &Chain) -> bool {
        self.initial == old.initial
            && self.changes.len() >= old.changes.len()
            && old
                .changes
                .iter()
                .zip(&self.changes)
                .all(|(a, b)| a.keys == b.keys)
    }
    pub fn validate(&self, anchor: &Keys) -> Result<()> {
        ensure!(
            self.initial == *anchor && anchor.generation == 1 && anchor.previous.is_empty(),
            "Neznámá kořenová autorita."
        );
        ensure!(self.changes.len() <= 64, "Příliš dlouhý řetězec změn.");
        let mut used = BTreeSet::new();
        let mut prior = None::<&Keys>;
        for keys in std::iter::once(anchor).chain(self.changes.iter().map(|t| &t.keys)) {
            let mut active = BTreeSet::new();
            for key in keys.members() {
                key.check()?;
                ensure!(
                    active.insert(&key.ed) && active.insert(&key.ml),
                    "Opakovaný klíč."
                );
                let retained = prior.is_some_and(|p| {
                    (keys.roots.contains(key) && p.roots.contains(key))
                        || (keys.publisher.as_ref() == Some(key)
                            && p.publisher.as_ref() == Some(key))
                });
                if !retained {
                    ensure!(
                        used.insert(&key.ed) && used.insert(&key.ml),
                        "Odvolaný klíč nelze znovu použít."
                    );
                }
            }
            if let Some(old) = prior {
                ensure!(
                    keys.generation == old.generation + 1 && keys.previous == old.id(),
                    "Chybí návaznost generací."
                );
                ensure!(
                    keys.roots != old.roots || keys.publisher != old.publisher,
                    "Prázdná změna klíčů."
                );
                let votes = &self.changes[keys.generation as usize - 2].votes;
                ensure!(
                    (2..=6).contains(&votes.len()),
                    "Změnu musí potvrdit dva kořenové klíče."
                );
                let mut signed = BTreeSet::new();
                let body = keys.body()?;
                for vote in votes {
                    ensure!(signed.insert(vote.root.clone()), "Opakovaný hlas.");
                    let root = old
                        .roots
                        .iter()
                        .chain(&keys.roots)
                        .find(|k| k.id() == vote.root)
                        .context("Neznámý schvalovatel.")?;
                    root.verify(&body, &B64.decode(&vote.signature)?)?;
                }
                for set in [&old.roots, &keys.roots] {
                    ensure!(
                        set.iter().filter(|r| signed.contains(&r.id())).count() >= 2,
                        "Chybí souhlas dvou ze tří kořenových klíčů."
                    );
                }
            }
            prior = Some(keys);
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub format: String,
    pub platform: String,
    pub version: String,
    pub profile: u32,
    pub payload_sha384: String,
    pub chain: Chain,
}
pub fn message(header: &[u8]) -> Vec<u8> {
    [
        RELEASE,
        MAGIC,
        &(header.len() as u32).to_le_bytes()[..],
        header,
    ]
    .concat()
}
