//! Device-local lock policy. Neither the verifier nor these preferences belong
//! in a transferable room/identity backup. This is an application access gate.
use super::Policy;
use crate::net::history;
use anyhow::{Context, Result, ensure};
use ring::pbkdf2;
use serde::{Deserialize, Serialize};
use std::{
    num::NonZeroU32,
    path::{Path, PathBuf},
};
use zeroize::{Zeroize, Zeroizing};

const FORMAT: &[u8] = b"BitWave/endpoint/1\0";
const WORK: NonZeroU32 = NonZeroU32::new(600_000).unwrap();

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Verifier {
    salt: [u8; 16],
    hash: [u8; 32],
}
impl Drop for Verifier {
    fn drop(&mut self) {
        self.hash.zeroize();
    }
}
impl Verifier {
    pub fn new(password: &str) -> Result<Self> {
        ensure!(
            password.trim().chars().count() >= 12 && password.chars().count() <= 256,
            "Zvol heslo o 12 až 256 znacích."
        );
        let mut v = Self {
            salt: rand::random(),
            hash: [0; 32],
        };
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            WORK,
            &v.salt,
            password.as_bytes(),
            &mut v.hash,
        );
        Ok(v)
    }
    pub fn matches(&self, password: &str) -> bool {
        pbkdf2::verify(
            pbkdf2::PBKDF2_HMAC_SHA256,
            WORK,
            &self.salt,
            password.as_bytes(),
            &self.hash,
        )
        .is_ok()
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub(super) struct Record {
    pub policy: Policy,
    pub verifier: Option<Verifier>,
}
impl Record {
    pub fn path() -> Result<PathBuf> {
        Ok(PathBuf::from(
            std::env::var_os("LOCALAPPDATA")
                .filter(|p| !p.is_empty())
                .context("Chybí cesta k profilu Windows.")?,
        )
        .join("OzvenaP2P")
        .join("endpoint.dpapi"))
    }
    fn check(&self) -> Result<()> {
        ensure!(
            self.policy.valid() && self.policy.enabled == self.verifier.is_some(),
            "Neplatné nastavení zámku."
        );
        Ok(())
    }
    pub fn load(path: &Path) -> Result<Self> {
        if !path.try_exists()? {
            ensure!(
                !path.with_extension("configured").try_exists()?,
                "Chybí uložený profil zabezpečení."
            );
            return Ok(Self::default());
        }
        ensure!(path.metadata()?.len() <= 16_384, "Neplatná délka profilu.");
        let plain = Zeroizing::new(history::dpapi(&std::fs::read(path)?, false)?);
        let payload = plain
            .strip_prefix(FORMAT)
            .context("Neznámý formát ochrany.")?;
        let (record, rest) = postcard::take_from_bytes::<Self>(payload)?;
        ensure!(rest.is_empty());
        record.check()?;
        Ok(record)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        self.check()?;
        let mut bytes = Zeroizing::new(FORMAT.to_vec());
        bytes.extend_from_slice(&Zeroizing::new(postcard::to_allocvec(self)?));
        // A separate presence marker distinguishes accidental file loss from
        // a new installation. Never silently replace unreadable settings.
        let marker = path.with_extension("configured");
        if !marker.try_exists()? {
            if !path.try_exists()? {
                Self::default().write_initial(path)?;
            }
            history::save_bootstrap(&marker, FORMAT)?;
        }
        history::save_bootstrap(path, &bytes)
    }
    fn write_initial(&self, path: &Path) -> Result<()> {
        let mut bytes = FORMAT.to_vec();
        bytes.extend(postcard::to_allocvec(self)?);
        history::save_bootstrap(path, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::endpoint_settings::Profile;
    #[test]
    fn protected_profile_round_trip_wrong_pass_and_damage() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("endpoint.dpapi");
        assert!(!Record::load(&path)?.policy.enabled);
        assert!(Verifier::new("x").is_err());
        let password = "test-only místní heslo";
        let record = Record {
            policy: Policy::for_profile(Profile::Enhanced),
            verifier: Some(Verifier::new(password)?),
        };
        record.save(&path)?;
        let read = Record::load(&path)?;
        assert_eq!(read.policy, record.policy);
        let v = read.verifier.unwrap();
        assert!(!v.matches("wrong test value"));
        assert!(v.matches(password));
        let mut bytes = std::fs::read(&path)?;
        assert!(
            !bytes
                .windows(password.len())
                .any(|s| s == password.as_bytes())
        );
        bytes[0] ^= 1;
        std::fs::write(&path, bytes)?;
        assert!(Record::load(&path).is_err());
        std::fs::remove_file(&path)?;
        assert!(Record::load(&path).is_err());
        Ok(())
    }
    #[test]
    fn enabled_settings_require_a_verifier() {
        let r = Record {
            policy: Policy::for_profile(Profile::Maximum),
            verifier: None,
        };
        assert!(r.check().is_err());
    }
}
