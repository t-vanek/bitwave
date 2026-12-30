//! Password protection wraps the random room secret before sharing it.
//! Local credentials live inside the existing DPAPI index or encrypted
//! room backup. Never serialize the local Ticket onto the clipboard.
use super::*;
use ring::aead;
use zeroize::Zeroizing;

const DOMAIN: &[u8] = b"BitWave/locked-invite/1\0";
pub(super) const PREFIX: &str = "bw1-";
pub(super) const LOCAL: &str = "oz5-!";
const SIZE: usize = 1 + 16 + 12 + 24 + 16;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Envelope {
    pub live_only: bool,
    salt: [u8; 16],
    nonce: [u8; 12],
    encrypted: Key,
    auth: [u8; 16],
}
impl Envelope {
    fn aad(&self) -> Vec<u8> {
        [DOMAIN, &[self.live_only as u8], &self.salt, &self.nonce].concat()
    }
    fn cipher(&self, password: &str, managed: bool) -> Result<aead::LessSafeKey> {
        let domain = if managed {
            b"BitWave/locked-invite/2\0".as_slice()
        } else {
            DOMAIN
        };
        identity::key(password, &[domain, &self.salt].concat())
    }
    pub(super) fn decrypt(&self, password: &str, managed: bool) -> Result<Key> {
        let mut bytes = Zeroizing::new([self.encrypted.as_slice(), &self.auth].concat());
        let plain = self
            .cipher(password, managed)?
            .open_in_place(
                aead::Nonce::assume_unique_for_key(self.nonce),
                aead::Aad::from(self.aad()),
                &mut bytes,
            )
            .map_err(|_| anyhow::anyhow!("Nesprávné heslo nebo poškozená pozvánka."))?;
        Ok(plain.try_into()?)
    }
}

#[cfg(test)]
pub(super) fn create(password: &str, live_only: bool) -> Result<Ticket> {
    wrap(password, live_only, false)
}
pub(super) fn wrap(password: &str, live_only: bool, managed: bool) -> Result<Ticket> {
    ensure!(
        password.trim().chars().count() >= 12,
        "Použij alespoň 12 znaků bez okrajových mezer."
    );
    let key: Key = rand::random();
    let mut envelope = Envelope {
        live_only,
        salt: rand::random(),
        nonce: rand::random(),
        encrypted: [0; 24],
        auth: [0; 16],
    };
    let mut secret = Zeroizing::new(key.to_vec());
    envelope
        .cipher(password, managed)?
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(envelope.nonce),
            aead::Aad::from(envelope.aad()),
            &mut *secret,
        )
        .map_err(|_| anyhow::anyhow!("Nepodařilo se ochránit pozvánku."))?;
    envelope.encrypted = secret[..24].try_into()?;
    envelope.auth = secret[24..].try_into()?;
    Ok(Ticket(key, Route::Protected(envelope)))
}

fn read(code: &str) -> Result<(Envelope, Vec<u8>)> {
    ensure!(code.len() <= 8192);
    let raw = B64.decode(
        code.trim()
            .strip_prefix(PREFIX)
            .context("Chybí chráněná pozvánka.")?,
    )?;
    ensure!((SIZE..=SIZE + 256).contains(&raw.len()));
    let (envelope, rest) = postcard::take_from_bytes::<Envelope>(&raw[..SIZE])?;
    ensure!(rest.is_empty());
    Ok((envelope, raw))
}
pub(super) fn mode(code: &str) -> Option<bool> {
    epoch::preview(code)
        .map(|e| e.live_only)
        .or_else(|| read(code).ok().map(|(env, _)| env.live_only))
}
pub(super) fn unlock(code: &str, options: RoomOptions) -> Result<(Ticket, volunteer::Catalog)> {
    if code.trim().starts_with(epoch::PREFIX) {
        return epoch::unlock(code, options);
    }
    let (envelope, raw) = read(code).context("Poškozená chráněná pozvánka.")?;
    let key = match options {
        RoomOptions::Password { password, .. } => envelope.decrypt(&password, false)?,
        RoomOptions::Remembered(local) => {
            let t = parse_ticket(&local)?;
            ensure!(
                t.access().is_none() && t.envelope() == Some(&envelope),
                "Uložený přístup nepatří k této pozvánce."
            );
            t.0
        }
        _ => bail!("K pozvánce je potřeba heslo."),
    };
    let ticket = Ticket(key, Route::Protected(envelope));
    let hints = bootstrap::hints(&ticket, &raw, &raw[SIZE..])?;
    Ok((ticket, hints))
}

pub fn needs_password(code: &str) -> bool {
    code.trim().starts_with(PREFIX) || code.trim().starts_with(epoch::PREFIX)
}
pub fn protected(code: &str) -> bool {
    code.starts_with(LOCAL)
}
pub fn matches_locked_invite(local: &str, code: &str) -> bool {
    if !protected(local) || !needs_password(code) {
        return false;
    }
    let Some(envelope) = epoch::preview(code).or_else(|| read(code).ok().map(|r| r.0)) else {
        return false;
    };
    parse_ticket(local).is_ok_and(|t| t.envelope() == Some(&envelope))
}
pub fn remembered<'a>(code: &str, entries: &'a [history::Saved]) -> Option<&'a history::Saved> {
    let envelope = epoch::preview(code).or_else(|| read(code).ok().map(|r| r.0))?;
    entries.iter().find(|entry| {
        protected(&entry.code)
            && parse_ticket(&entry.code).is_ok_and(|t| t.envelope() == Some(&envelope))
    })
}

impl Ticket {
    pub(super) fn envelope(&self) -> Option<&Envelope> {
        if let Some(a) = self.access() {
            Some(&a.invite.envelope)
        } else if let Route::Protected(env) = &self.1 {
            Some(env)
        } else {
            None
        }
    }
    pub(super) fn share_bytes(&self) -> Result<Vec<u8>> {
        if let Some(a) = self.access() {
            return a.invite.packet(&self.0);
        }
        match self.envelope() {
            Some(env) => Ok(postcard::to_allocvec(env)?),
            None => Ok(postcard::to_allocvec(self)?),
        }
    }
    pub(super) fn share_prefix(&self) -> &'static str {
        if self.access().is_some() {
            epoch::PREFIX
        } else if self.envelope().is_some() {
            PREFIX
        } else if self.direct() {
            "oz5-"
        } else {
            "oz4-"
        }
    }
    pub(super) fn share(&self) -> Result<String> {
        Ok(format!(
            "{}{}",
            self.share_prefix(),
            B64.encode(self.share_bytes()?)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const TEST: &str = "Náhodná fráze pouze pro test 53";
    fn with_password(p: &str) -> RoomOptions {
        RoomOptions::Password {
            capacity: Default::default(),
            password: Zeroizing::new(p.into()),
            live_only: false,
        }
    }
    #[test]
    fn protected_invite_with_relay_and_both_history_modes() -> Result<()> {
        assert!(create("krátké", false).is_err());
        let hints = volunteer::Catalog([
            Some(volunteer::Node {
                addr: "1.2.3.4:42541".parse()?,
                pin: [3; 32],
            }),
            None,
            None,
        ]);
        for live in [true, false] {
            let ticket = create(TEST, live)?;
            let local = ticket.code()?;
            assert!(protected(&local));
            assert!(parse_invite(&local).is_err());
            assert!(ticket.listing().is_none());
            let code = bootstrap::extend(&ticket, hints)?;
            assert!(needs_password(&code));
            assert_eq!(live_only(&code), live);
            let (_, raw) = read(&code)?;
            assert!(!raw.windows(ticket.0.len()).any(|w| w == ticket.0));
            assert!(!raw.windows(TEST.len()).any(|w| w == TEST.as_bytes()));
            assert!(unlock(&code, RoomOptions::Saved).is_err());
            let (guest, received) = unlock(&code, with_password(TEST))?;
            assert!(received == hints);
            assert_eq!(guest.code()?, local);
            assert_eq!(guest.share()?, ticket.share()?);
            assert_eq!(archive::scope(&guest), archive::scope(&ticket));
            assert_ne!(
                archive::scope(&guest),
                archive::scope(&Ticket(
                    ticket.0,
                    if live { Route::Live } else { Route::Dht }
                ))
            );
            let fresh = unlock(&guest.share()?, RoomOptions::Remembered(local.clone()))?.0;
            assert_eq!(fresh.0, ticket.0);
            let mut corrupted = raw.clone();
            *corrupted.last_mut().unwrap() ^= 1;
            assert!(
                unlock(
                    &format!("{PREFIX}{}", B64.encode(corrupted)),
                    RoomOptions::Remembered(local)
                )
                .is_err()
            );
        }
        Ok(())
    }
    #[test]
    fn reject_invalid_password_or_modified_header() -> Result<()> {
        let t = create(TEST, false)?;
        let shared = t.share()?;
        assert!(unlock(&shared, with_password("Nesprávné heslo pro test")).is_err());
        let (_, mut bytes) = read(&shared)?;
        bytes[0] ^= 1;
        assert!(
            unlock(
                &format!("{PREFIX}{}", B64.encode(bytes)),
                with_password(TEST)
            )
            .is_err()
        );
        assert!(unlock("bw1-x", with_password(TEST)).is_err());
        Ok(())
    }
    #[test]
    fn protected_access_survives_windows_restart_and_forget() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("rooms.dpapi");
        let t = create(TEST, false)?;
        let local = t.code()?;
        let code = t.share()?;
        let other = create(TEST, false)?.share()?;
        assert_ne!(code, other);
        let mut h = history::History::open(path.clone());
        h.remember(local.clone(), Some("Klub".into()), Some("Eva"));
        h.resume.connected(identity::room_id(&local).unwrap(), true);
        drop(h);
        let bytes = std::fs::read(&path)?;
        assert!(!bytes.windows(local.len()).any(|w| w == local.as_bytes()));
        assert!(
            !history::protect(&bytes, false)?
                .windows(TEST.len())
                .any(|w| w == TEST.as_bytes())
        );
        let mut h = history::History::open(path.clone());
        let entry = remembered(&code, &h.entries).unwrap();
        assert_eq!(entry.nickname.as_deref(), Some("Eva"));
        assert_eq!(h.startup().rooms[0].code, entry.code);
        assert_eq!(
            unlock(&code, RoomOptions::Remembered(entry.code.clone()))?
                .0
                .0,
            t.0
        );
        assert!(remembered(&other, &h.entries).is_none());
        assert!(unlock(&other, RoomOptions::Remembered(local)).is_err());
        h.forget(nearby::tag(&t));
        assert!(history::History::open(path).entries.is_empty());
        Ok(())
    }
}
