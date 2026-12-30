use super::*;

pub enum RoomOptions {
    Pair {
        secret: [u8; 24],
        owner: social::Profile,
        peer: social::Profile,
    },
    Private(bool, RoomCapacity),
    Members { live:bool, maximum:bool, capacity: RoomCapacity },
    Public {
        title: String,
        live_only: bool,
        capacity: RoomCapacity,
    },
    Saved,
    Password {
        password: zeroize::Zeroizing<String>,
        live_only: bool,
        capacity: RoomCapacity,
    },
    Remembered(String),
}
impl From<bool> for RoomOptions {
    fn from(live_only: bool) -> Self {
        Self::Private(live_only, RoomCapacity::default())
    }
}
impl RoomOptions {
    pub(super) fn capacity(&self) -> RoomCapacity {
        match self {
            Self::Private(_, n)
            | Self::Members { capacity:n, .. }
            | Self::Public { capacity: n, .. }
            | Self::Password { capacity: n, .. } => *n,
            _ => RoomCapacity::default(),
        }
    }
    pub(super) fn ticket(self) -> Result<Ticket> {
        match self {
            Self::Pair {
                secret,
                owner,
                peer,
            } => {
                ensure!(owner != peer && secret != [0; 24]);
                let context = [
                    b"BitWave/contacts/1".as_slice(),
                    &owner.min(peer),
                    &owner.max(peer),
                ]
                .concat();
                Ok(Ticket(
                    continuity::tag(&secret, &context)[..24].try_into()?,
                    Route::Pair,
                ))
            }
            Self::Public {
                title, live_only, ..
            } => PublicRoom {
                id: rand::random(),
                title: title.trim().to_owned(),
                live_only,
            }
            .ticket(),
            Self::Members{live,maximum,..} => membership::create(live,maximum),
            Self::Private(live_only, _) => Ok(Ticket(
                rand::random(),
                if live_only { Route::Live } else { Route::Dht },
            )),
            Self::Password {
                password,
                live_only,
                ..
            } => epoch::create(&password, live_only),
            Self::Saved | Self::Remembered(_) => bail!("Chybí uložená pozvánka."),
        }
    }
}

pub fn public_title(code: &str) -> Option<String> {
    parse_ticket(code)
        .ok()?
        .listing()
        .map(|room| room.title.clone())
}
pub fn valid_title(title: &str) -> bool {
    valid_name(title)
        && title.trim() == title
        && !title.chars().any(
            |c| matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200e}'|'\u{200f}'),
        )
}

// Public descriptors are sufficient to join. They cannot specify an arbitrary
// session key, private invitation, relay address or local display alias.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct PublicRoom {
    pub id: Key,
    pub title: String,
    pub live_only: bool,
}
impl PublicRoom {
    pub(super) fn ticket(&self) -> Result<Ticket> {
        ensure!(
            self.id != [0; 24] && valid_title(&self.title),
            "Zadej veřejný název o délce 1 až 24 znaků."
        );
        let context = [
            b"BitWave/public-room/1\0".as_slice(),
            &[self.live_only as u8],
            self.title.as_bytes(),
        ]
        .concat();
        let key = continuity::tag(&self.id, &context)[..24].try_into()?;
        Ok(Ticket(key, Route::Public(self.clone())))
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Listing {
    pub room: PublicRoom,
    pub count: u8,
    pub capacity: RoomCapacity,
}
impl Listing {
    pub(super) fn validated(&self) -> Result<Ticket> {
        ensure!(self.capacity.valid() && (1..=CAPACITY).contains(&(self.count as usize)));
        self.room.ticket()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_mode_is_bound_to_title_history_and_scope() -> Result<()> {
        for live_only in [false, true] {
            let original = RoomOptions::Public {
                capacity: Default::default(),
                live_only,
                title: "Klub".into(),
            }
            .ticket()?;
            let code = original.code()?;
            assert_eq!(public_title(&code).as_deref(), Some("Klub"));
            assert_eq!(super::super::live_only(&code), live_only);
            let private = Ticket(original.0, if live_only { Route::Live } else { Route::Dht });
            assert!(public_title(&private.code()?).is_none());
            assert_ne!(archive::scope(&private), archive::scope(&original));
            assert_ne!(nearby::tag(&private), nearby::tag(&original));
            let mut changed = original.listing().unwrap().clone();
            changed.live_only = !live_only;
            assert!(
                parse_ticket(&Ticket(original.0, Route::Public(changed.clone())).code()?).is_err()
            );
            changed.live_only = live_only;
            changed.title.push('!');
            assert!(parse_ticket(&Ticket(original.0, Route::Public(changed)).code()?).is_err());
        }
        Ok(())
    }
}
