//! Personal contacts are local to the authenticated profile. A paired chat has
//! its own archive scope, independent of every room where the two users met.
use super::{
    social::{Presence, Profile, Signal},
    *,
};
use std::path::Path;
use zeroize::{Zeroize, Zeroizing};
const FORMAT: &[u8] = b"BitWave/contacts/store/1\0";

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Relation {
    Incoming,
    Sent,
    Friend,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Contact {
    pub name: String,
    pub secret: [u8; 24],
    pub relation: Relation,
}

impl Drop for Contact {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Book {
    pub owner: Option<Profile>,
    pub status: Presence,
    pub note: String,
    pub people: BTreeMap<Profile, Contact>,
}

impl Book {
    fn path(owner: Profile) -> Result<std::path::PathBuf> {
        Ok(identity::location()?
            .with_file_name("friends")
            .join(format!(
                "{}.dpapi",
                identity::fingerprint(&archive::digest(&owner))
            )))
    }
    fn validate(&self, owner: Profile) -> Result<()> {
        ensure!(
            self.owner == Some(owner)
                && Signal::Presence(Presence::Online, self.note.clone()).valid()
        );
        for (peer, entry) in &self.people {
            ensure!(*peer != owner && entry.secret != [0; 24] && valid_name(&entry.name));
        }
        Ok(())
    }
    pub fn load() -> Result<Self> {
        if cfg!(test) {
            return Ok(Self::default());
        }
        let Some(owner) = identity::view()?.public else {
            return Ok(Self::default());
        };
        Self::read(&Self::path(owner)?, owner)
    }
    fn read(path: &Path, owner: Profile) -> Result<Self> {
        if !path.try_exists()? {
            return Ok(Self {
                owner: Some(owner),
                ..Self::default()
            });
        }
        ensure!(path.metadata()?.len() <= 4 * 1024 * 1024);
        let bytes = Zeroizing::new(history::protect(&std::fs::read(path)?, false)?);
        let data = bytes
            .strip_prefix(FORMAT)
            .context("Neznámý formát adresáře.")?;
        let (book, tail) = postcard::take_from_bytes::<Self>(data)?;
        ensure!(tail.is_empty());
        book.validate(owner)?;
        Ok(book)
    }
    pub fn save(&self) -> Result<()> {
        let owner = self
            .owner
            .context("Nejdřív se připoj k místnosti a vytvoř si identitu.")?;
        self.validate(owner)?;
        if cfg!(test) {
            return Ok(());
        }
        self.write(&Self::path(owner)?)
    }
    fn write(&self, path: &Path) -> Result<()> {
        std::fs::create_dir_all(path.parent().unwrap())?;
        let mut bytes = Zeroizing::new(FORMAT.to_vec());
        bytes.extend_from_slice(&Zeroizing::new(postcard::to_allocvec(self)?));
        let stored = history::protect(&bytes, true)?;
        ensure!(stored.len() <= 4 * 1024 * 1024, "Adresář je příliš velký.");
        durable::atomic(path, &stored)
    }
}

#[derive(Default)]
pub struct Connections(dht::Directory);

impl Connections {
    pub fn start(
        &self,
        owner: Profile,
        peer: Profile,
        secret: [u8; 24],
        fallback: volunteer::Fallback,
    ) -> Session {
        Session::launch(
            format!("Kontakt {}", identity::short(&owner)),
            None,
            None,
            fallback,
            self.0.clone(),
            true,
            RoomOptions::Pair {
                owner,
                peer,
                secret,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conversation_is_symmetric_separate_and_has_no_invite() -> Result<()> {
        let make = |owner, peer| {
            RoomOptions::Pair {
                owner: [owner; 32],
                peer: [peer; 32],
                secret: [1; 24],
            }
            .ticket()
        };
        let a = make(2, 3)?;
        let b = make(3, 2)?;
        assert_eq!(a.0, b.0);
        assert!(a.code().is_err());
        assert_ne!(a.0, make(4, 3)?.0);
        assert_ne!(archive::scope(&a), archive::scope(&Ticket(a.0, Route::Dht)));
        assert!(make(2, 2).is_err());
        Ok(())
    }
    #[test]
    fn contact_book_roundtrip_binds_owner() -> Result<()> {
        let mut book = Book {
            owner: Some([2; 32]),
            status: Presence::Away,
            note: "Pauza".into(),
            ..Default::default()
        };
        book.people.insert(
            [1; 32],
            Contact {
                name: "Eva".into(),
                secret: [3; 24],
                relation: Relation::Friend,
            },
        );
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("friends").join("local.dpapi");
        book.write(&path)?;
        let mut disk = std::fs::read(&path)?;
        assert!(!disk.windows(24).any(|w| w == [3; 24]));
        let restored = Book::read(&path, [2; 32])?;
        assert_eq!(restored.note, book.note);
        assert!(Book::read(&path, [1; 32]).is_err());
        disk.truncate(disk.len() / 2);
        std::fs::write(&path, &disk)?;
        assert!(Book::read(&path, [2; 32]).is_err());
        assert_eq!(std::fs::read(&path)?, disk);
        restored.validate([2; 32])?;
        assert!(restored.validate([1; 32]).is_err());
        assert!(restored.people[&[1; 32]].relation == Relation::Friend);
        Ok(())
    }
}
