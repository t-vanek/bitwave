//! Rename on the authenticated, ordered control stream. Each participant
//! reserves the candidate before anyone changes their displayed name.
use super::*;
use archive::names::{BATCH, Record};
use std::collections::VecDeque;

pub(super) struct Request {
    token: u64,
    name: String,
    waiting: BTreeSet<Id>,
    deadline: Instant,
}

#[derive(Default)]
pub(super) struct PeerName {
    avatars: VecDeque<Hash>,
    image_window: Option<(Instant, usize)>,
    supported: bool,
    queue: VecDeque<Hash>,
    received: Option<(Instant, usize)>,
    reservation: Option<(u64, String, Instant)>,
}

impl Mesh {
    pub(super) fn roster(&self, addresses: Vec<EndpointAddr>) {
        let name = &self.room.members[&self.me].name;
        let hybrid = self
            .peers
            .iter()
            .filter(|(who, _)| self.room.members[who].hybrid)
            .map(|(_, p)| p.address.id)
            .collect::<Vec<_>>();
        for peer in self.peers.values() {
            peer.link.control_with(
                Wire::Roster(addresses.clone()),
                Some(Extension::Name(name.clone())),
            );
            if self.peers.len() > 1 {
                peer.link.control_with(
                    Wire::Roster(Vec::new()),
                    Some(Extension::Hybrid(hybrid.clone())),
                );
            }
        }
    }

    pub(super) fn roster_name(&mut self, who: Id, name: String) {
        // Refresh after a simultaneous handshake, route replacement or late commit.
        // This is the sender's own name only. Never accept names for other members.
        self.peers.get_mut(&who).unwrap().nick.supported = true;
        if self.room.members[&who].name != name && self.available_name(who, &name).is_ok() {
            self.room.members.get_mut(&who).unwrap().name = name;
            self.state();
        }
    }

    pub(super) fn available_name(&self, who: Id, name: &str) -> Result<String, &'static str> {
        let name = self.room.checked_name(who, name)?;
        let folded = name.to_lowercase();
        if self
            .rename
            .as_ref()
            .is_some_and(|p| p.name.to_lowercase() == folded)
            || self.peers.values().any(|p| {
                p.nick
                    .reservation
                    .as_ref()
                    .is_some_and(|(_, other, _)| other.to_lowercase() == folded)
            })
        {
            return Err("Tuto přezdívku právě vybírá jiný člen. Zkus jinou.");
        }
        Ok(name)
    }

    pub(super) fn rename(&mut self, name: String) {
        if self.rename.is_some() {
            return self.chat_error("Předchozí změna přezdívky ještě probíhá.");
        }
        let name = match self.available_name(self.me, &name) {
            Ok(n) => n,
            Err(e) => return self.chat_error(e),
        };
        if name == self.room.members[&self.me].name {
            return;
        }
        if !self.complete() || self.peers.values().any(|p| !p.joined) {
            return self.chat_error("Ještě se navazují spojení. Zkus změnu přezdívky za chvíli.");
        }
        if self.peers.values().any(|p| !p.nick.supported) {
            return self.chat_error(
                "Počkej na dokončení spojení se všemi členy a zkus změnu přezdívky znovu.",
            );
        }
        let token = rand::random();
        self.rename = Some(Request {
            token,
            name: name.clone(),
            waiting: self.peers.keys().copied().collect(),
            deadline: Instant::now() + Duration::from_secs(5),
        });
        self.all(Wire::ReserveName(token, name));
        self.commit_name();
    }

    pub(super) fn reserve_name(&mut self, who: Id, token: u64, name: String) {
        if !self.peers[&who].nick.supported {
            return;
        }
        let accepted = if let Ok(candidate) = self.available_name(who, &name)
            && self.peers[&who].nick.reservation.is_none()
        {
            self.peers.get_mut(&who).unwrap().nick.reservation =
                Some((token, candidate, Instant::now() + Duration::from_secs(15)));
            true
        } else {
            false
        };
        self.tell(who, Wire::NameVote(token, accepted));
    }

    pub(super) fn name_vote(&mut self, who: Id, token: u64, ok: bool) {
        if let Some(req) = &mut self.rename
            && req.token == token
            && req.waiting.remove(&who)
        {
            if ok {
                self.commit_name();
            } else {
                self.abort_rename("Přezdívka je u některého člena obsazená. Zkus jinou.");
            }
        }
    }

    fn commit_name(&mut self) {
        if !self.rename.as_ref().is_some_and(|r| r.waiting.is_empty()) {
            return;
        }
        let req = self.rename.take().unwrap();
        let keys = match self.archive.set_name(&req.name) {
            Ok(keys) => keys,
            Err(e) => {
                self.all(Wire::FinishName(req.token, false));
                self.chat_error(&format!("Změnu přezdívky nelze podepsat. {e}"));
                return;
            }
        };
        self.net.name.send_replace(req.name.clone());
        self.room.members.get_mut(&self.me).unwrap().name = req.name;
        self.all(Wire::FinishName(req.token, true));
        self.queue_names(&keys, None);
        self.flush_names();
        self.state();
    }

    pub(super) fn finish_name(&mut self, who: Id, token: u64, commit: bool) {
        let slot = &mut self.peers.get_mut(&who).unwrap().nick.reservation;
        if slot.as_ref().is_some_and(|(t, _, _)| *t == token) {
            let (_, name, _) = slot.take().unwrap();
            if commit && self.room.checked_name(who, &name).is_ok() {
                self.room.members.get_mut(&who).unwrap().name = name;
                self.state();
            }
        }
    }

    pub(super) fn abort_rename(&mut self, reason: &str) {
        if let Some(req) = self.rename.take() {
            self.all(Wire::FinishName(req.token, false));
            self.chat_error(reason);
        }
    }

    pub(super) fn expire_names(&mut self) {
        let now = Instant::now();
        if self.rename.as_ref().is_some_and(|r| r.deadline <= now) {
            self.abort_rename("Nepodařilo se potvrdit přezdívku u všech členů. Zkus to znovu.");
        }
        for p in self.peers.values_mut() {
            if p.nick
                .reservation
                .as_ref()
                .is_some_and(|(_, _, until)| *until <= now)
            {
                p.nick.reservation = None;
            }
        }
    }
}

// Profile records have independent versions and never rewrite the chat DAG.
impl Mesh {
    pub(super) fn open_names(&mut self) {
        if !self.archive.writable() {
            return;
        }
        if self.archive.has_name_history()
            && let Err(e) = self.archive.set_name(&self.room.members[&self.me].name)
        {
            self.chat_error(&format!("Přezdívku historie nelze podepsat. {e}"));
        }
        if let Some(record) = self.archive.names().avatar(&self.archive.public())
            && !record.hybrid()
            && let Err(e) = self.archive.set_avatar(record.pixels().to_vec())
        {
            self.chat_error(&format!("Profilový obrázek nelze znovu podepsat. {e}"));
        }
        self.flush_names();
    }
    pub(super) fn offer_names(&mut self, who: Id) {
        let peer = self.peers.get_mut(&who).unwrap();
        if !peer.chat.enabled || self.archive.repairing() {
            return;
        }
        let own = self.archive.public();
        peer.nick.queue = self
            .archive
            .names()
            .records()
            .filter(|r| r.hybrid() && (!self.net.ticket.live_only() || r.author == own))
            .map(|r| r.author)
            .collect();
        peer.nick.avatars = self
            .archive
            .names()
            .avatars()
            .filter(|r| r.hybrid() && !self.net.ticket.live_only() && r.author != own)
            .map(|r| r.author)
            .collect();
        if self
            .archive
            .names()
            .avatar(&own)
            .is_some_and(|r| r.hybrid())
        {
            peer.nick.avatars.push_front(own);
        }
        self.send_names(who);
        self.send_avatar(who);
    }
    fn queue_names(&mut self, keys: &[Hash], source: Option<Id>) {
        let own = self.archive.public();
        for (&id, p) in &mut self.peers {
            if Some(id) == source || !p.chat.enabled {
                continue;
            }
            for &key in keys {
                if self.net.ticket.live_only() && key != own {
                    continue;
                }
                p.nick.queue.retain(|k| *k != key);
                p.nick.queue.push_front(key);
            }
        }
    }
    fn send_names(&mut self, who: Id) {
        let queue = &mut self.peers.get_mut(&who).unwrap().nick.queue;
        if queue.is_empty() {
            return;
        }
        let records = queue
            .drain(..queue.len().min(BATCH))
            .filter_map(|key| self.archive.names().record(&key).cloned())
            .collect::<Vec<_>>();
        if !records.is_empty() {
            self.peers[&who].link.control_with(
                Wire::Roster(self.addresses()),
                Some(Extension::Names(records)),
            );
        }
    }
    pub(super) fn flush_names(&mut self) {
        if self.membership.book.is_some() && self.published.is_none() {
            return;
        }
        let current = self.archive.names();
        if self
            .sent_names
            .as_ref()
            .is_none_or(|old| !old.same(current))
            && self
                .ui
                .events
                .try_send(Output::Names(current.clone()))
                .is_ok()
        {
            self.sent_names = Some(current.clone());
            crate::wake_background();
        }
        let targets = self
            .peers
            .iter()
            .filter(|(_, p)| !p.nick.queue.is_empty())
            .map(|(&id, _)| id)
            .collect::<Vec<_>>();
        for who in targets {
            self.send_names(who);
        }
    }
    pub(super) fn receive_names(&mut self, who: Id, mut records: Vec<Record>) {
        let peer = self.peers.get_mut(&who).unwrap();
        if !peer.chat.enabled || records.len() > BATCH {
            return;
        }
        let window = peer.nick.received.get_or_insert((Instant::now(), 0));
        if window.0.elapsed() >= Duration::from_secs(5) {
            *window = (Instant::now(), 0);
        }
        window.1 += records.len();
        if window.1 > 16 * BATCH {
            return;
        }
        if self.net.ticket.live_only() {
            records.retain(|r| r.author == peer.chat.key);
        }
        let changed = self.archive.merge_names(records);
        if !changed.is_empty() {
            self.queue_names(&changed, Some(who));
            self.flush_names();
        }
    }
}

impl Mesh {
    // One bounded, signed thumbnail per control frame. An empty roster
    // prefix is ignored by older clients and never changes the topology.
    pub(super) fn flush_avatars(&mut self) {
        let peers = self
            .peers
            .iter()
            .filter_map(|(&id, p)| (!p.nick.avatars.is_empty()).then_some(id))
            .collect::<Vec<_>>();
        for who in peers {
            self.send_avatar(who);
        }
    }
    fn send_avatar(&mut self, who: Id) {
        let peer = self.peers.get_mut(&who).unwrap();
        if let Some(key) = peer.nick.avatars.pop_front()
            && let Some(record) = self.archive.names().avatar(&key)
        {
            peer.link.control_with(
                Wire::Roster(Vec::new()),
                Some(Extension::Avatar(record.clone())),
            );
        }
    }

    fn share_avatar(&mut self, key: Hash, source: Option<Id>) {
        if self.net.ticket.live_only() && key != self.archive.public() {
            return;
        }
        for (&who, peer) in &mut self.peers {
            if !peer.chat.enabled || Some(who) == source {
                continue;
            }
            peer.nick.avatars.retain(|k| *k != key);
            peer.nick.avatars.push_front(key);
        }
    }
    pub(super) fn set_avatar(&mut self, pixels: Vec<u8>) {
        match self.archive.set_avatar(pixels) {
            Ok(keys) => {
                for key in keys.into_iter().rev() {
                    self.share_avatar(key, None);
                }
                self.flush_avatars();
                self.flush_names();
            }
            Err(e) => self.chat_error(&format!("Profilový obrázek nelze uložit. {e}")),
        }
    }
    pub(super) fn receive_avatar(&mut self, who: Id, r: archive::names::Avatar) {
        let peer = self.peers.get_mut(&who).unwrap();
        if !peer.chat.enabled || (self.net.ticket.live_only() && peer.chat.key != r.author) {
            return;
        }
        let window = peer.nick.image_window.get_or_insert((Instant::now(), 0));
        if window.0.elapsed() >= Duration::from_secs(5) {
            *window = (Instant::now(), 0);
        }
        if window.1 >= 32 {
            return;
        }
        window.1 += 1;
        let key = r.author;
        if self.archive.merge_avatar(r) {
            self.share_avatar(key, Some(who));
            self.flush_names();
        }
    }
}
