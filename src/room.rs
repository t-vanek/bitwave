use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Id = u32;
pub const CAPACITY: usize = 10;
pub const CHAT_LIMIT: usize = 2000;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Member {
    // Only the local, authenticated handshake may bind a connection to a profile.
    #[serde(skip)]
    pub profile: Option<[u8; 32]>,
    // Local observation only. A peer can never assert this in its roster.
    #[serde(skip)]
    pub hybrid: bool,
    pub id: Id,
    pub name: String,
    pub listening: bool,
    pub mic: bool,
    pub av1: bool,
    pub links: usize,
    pub via: Option<Id>,
    pub volunteer: bool,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq)]
pub struct Room {
    // Counts only other pairs where both parties independently reported hybrid TLS.
    #[serde(skip)]
    pub reported_pairs: usize,
    #[serde(skip)]
    pub reconnecting: bool,
    pub members: BTreeMap<Id, Member>,
    pub forwarded_bytes: u64,
    pub sharing: Option<Id>,
    pub sound: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Action {
    Chat(String),
    Call { listening: bool, mic: bool },
    Share(bool),
    ShareWithSound,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Event {
    Welcome(Id),
    State(Room),
    Message(Id, String, String),
    Notice(String),
}

pub fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 24 && !name.chars().any(char::is_control)
}

impl Room {
    pub fn listener_count(&self) -> usize {
        self.members.values().filter(|m| m.listening).count()
    }
    pub fn other_pairs(&self) -> usize {
        let n = self.members.len().saturating_sub(1);
        n * n.saturating_sub(1) / 2
    }
    pub fn hybrid_links(&self, me: Id) -> (usize, usize) {
        let peers = self.members.values().filter(|m| m.id != me);
        (peers.clone().filter(|m| m.hybrid).count(), peers.count())
    }
    pub fn join(&mut self, id: Id, name: String) -> Result<(), &'static str> {
        if self.members.len() >= CAPACITY {
            return Err("Místnost je plná.");
        }
        let name = self.checked_name(id, &name)?;
        self.members.insert(
            id,
            Member {
                profile: None,
                hybrid: false,
                id,
                name,
                listening: false,
                mic: false,
                av1: crate::av1::available(),
                links: 0,
                via: None,
                volunteer: false,
            },
        );
        Ok(())
    }

    pub fn checked_name(&self, id: Id, name: &str) -> Result<String, &'static str> {
        if !valid_name(name) {
            return Err("Zadej jméno o délce 1 až 24 znaků.");
        }
        let name = name.trim().to_owned();
        if self
            .members
            .values()
            .any(|m| m.id != id && m.name.to_lowercase() == name.to_lowercase())
        {
            return Err("Tohle jméno už někdo používá. Zkus jiné.");
        }
        Ok(name)
    }

    pub fn leave_share(&mut self) {
        self.sharing = None;
        self.sound = false;
    }

    pub fn leave(&mut self, id: Id) {
        self.members.remove(&id);
        if self.sharing == Some(id) {
            self.sharing = None;
            self.sound = false;
        }
    }

    // Every peer validates actions against the authenticated sender on its own link.
    pub fn apply(&mut self, id: Id, action: Action) -> Result<Event, &'static str> {
        let member = self.members.get_mut(&id).ok_or("Neznámý uživatel.")?;
        match action {
            Action::Chat(text) => {
                let text = text.trim();
                if text.is_empty() || text.chars().count() > CHAT_LIMIT {
                    return Err("Zpráva je prázdná nebo příliš dlouhá.");
                }
                return Ok(Event::Message(id, member.name.clone(), text.to_owned()));
            }
            Action::Call { listening, mic } => {
                member.listening = listening;
                member.mic = listening && mic;
            }
            Action::Share(true) | Action::ShareWithSound
                if self.sharing.is_some_and(|other| other != id) =>
            {
                return Err("Obrazovku už sdílí někdo jiný.");
            }
            Action::Share(true) | Action::ShareWithSound => {
                self.sharing = Some(id);
                self.sound = matches!(action, Action::ShareWithSound);
            }
            Action::Share(false) if self.sharing == Some(id) => {
                self.sharing = None;
                self.sound = false;
            }
            Action::Share(false) => return Err("Sdílení může ukončit jen vysílající."),
        }
        Ok(Event::State(self.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusive_share_and_disconnect() {
        let mut r = Room::default();
        r.join(0, "Eva".into()).unwrap();
        r.join(1, "Adam".into()).unwrap();
        assert!(r.join(2, " eva ".into()).is_err());
        r.apply(1, Action::Share(true)).unwrap();
        for start in [true, false] {
            assert!(r.apply(0, Action::Share(start)).is_err());
        }
        assert_eq!(r.sharing, Some(1));
        r.leave(1);
        assert!(r.apply(0, Action::Share(true)).is_ok());
        assert!(r.apply(1, Action::Share(true)).is_err());
    }
    #[test]
    fn validate_speech_and_chat() {
        let mut r = Room::default();
        r.join(0, "A".into()).unwrap();
        r.apply(
            0,
            Action::Call {
                listening: false,
                mic: true,
            },
        )
        .unwrap();
        assert!(!r.members[&0].mic);
        for text in [" ".into(), "č".repeat(CHAT_LIMIT + 1)] {
            assert!(r.apply(0, Action::Chat(text)).is_err());
        }
    }
}
