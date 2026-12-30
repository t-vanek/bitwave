use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type Id = u32;
// PQ01 and QOS1 encode at most 127 other peers with a one-byte length.
pub const CAPACITY: usize = 128;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomCapacity(pub usize);
impl Default for RoomCapacity {
    fn default() -> Self {
        Self(CAPACITY)
    }
}
impl RoomCapacity {
    pub fn valid(self) -> bool {
        (2..=CAPACITY).contains(&self.0)
    }
}
pub const CHAT_LIMIT: usize = 16_384;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RecordingInfo {
    pub stream: u64,
    pub revision: u64,
    pub allowed: bool,
    // A turn is consumed on release. Delayed requests cannot start the next recording.
    pub turn: u64,
    pub recorder: Option<Id>,
    pub waiting: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum RecordingAction {
    Request,
    Release,
    Waiting(bool),
}

impl RecordingInfo {
    pub fn apply(&mut self, who: Id, turn: u64, action: RecordingAction) -> bool {
        if !self.allowed || turn != self.turn {
            return false;
        }
        match action {
            RecordingAction::Request if self.recorder.is_none() => {
                self.recorder = Some(who);
                self.waiting = true;
            }
            RecordingAction::Release if self.recorder == Some(who) => {
                self.recorder = None;
                self.waiting = false;
                self.turn += 1;
            }
            RecordingAction::Waiting(value) if self.recorder == Some(who) && self.waiting != value => {
                self.waiting = value;
            }
            _ => return false,
        }
        true
    }
}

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
    // Local admission follows the verified owner's settings, never a peer roster.
    #[serde(skip)]
    pub capacity: RoomCapacity,
    // Counts only other pairs where both parties independently reported hybrid TLS.
    #[serde(skip)]
    pub reported_pairs: usize,
    #[serde(skip)]
    pub reconnecting: bool,
    pub members: BTreeMap<Id, Member>,
    pub forwarded_bytes: u64,
    pub sharing: Option<Id>,
    pub sound: bool,
    // Local handle for exactly one authenticated broadcast. Never serialized.
    #[serde(skip)]
    pub recording: Option<crate::av1::recording::Grant>,
    #[serde(skip)]
    pub recording_info: RecordingInfo,
    // Local to the presenter. Block new media until all recipients have
    // detached their writers for the revoked stream/revision.
    #[serde(skip)]
    pub recording_pending: BTreeSet<Id>,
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
        if self.members.len() >= self.capacity.0 {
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

    pub fn update_recording(&mut self, info: RecordingInfo, sound: bool) {
        // A new permission revision never restarts a previously stopped writer.
        if self.recording_info.stream != info.stream
            || self.recording_info.revision != info.revision
            || self.recording.is_some() != info.allowed
        {
            self.recording_pending.clear();
            if let Some(grant) = self.recording.take() {
                grant.0.revoke();
            }
            self.recording = info.allowed.then(|| crate::av1::recording::Grant::new(sound));
        }
        self.recording_info = info;
    }

    pub fn leave_share(&mut self) {
        self.update_recording(RecordingInfo::default(), false);
        self.sharing = None;
        self.sound = false;
    }

    pub fn leave(&mut self, id: Id) {
        self.members.remove(&id);
        if self.sharing == Some(id) {
            self.leave_share();
        }
    }

    // Every peer validates actions against the authenticated sender on its own link.
    pub fn apply(&mut self, id: Id, action: Action) -> Result<Event, &'static str> {
        let member = self.members.get_mut(&id).ok_or("Neznámý uživatel.")?;
        match action {
            Action::Chat(text) => {
                if text.trim().is_empty() || text.chars().count() > CHAT_LIMIT {
                    return Err("Zpráva je prázdná nebo příliš dlouhá.");
                }
                return Ok(Event::Message(id, member.name.clone(), text));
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
                self.leave_share();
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
    fn lowering_capacity_keeps_current_members_and_blocks_new_joins() {
        let mut r = Room::default();
        for n in 1..=CAPACITY as Id {
            r.join(n, format!("Člen {n}")).unwrap();
        }
        assert!(r.join(0, "Nový".into()).is_err());
        r.capacity = RoomCapacity(2);
        assert_eq!(r.members.len(), CAPACITY);
        for n in 2..=CAPACITY as Id {
            assert!(r.join(0, "Nový".into()).is_err());
            r.leave(n);
        }
        r.join(0, "Nový".into()).unwrap();
    }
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
