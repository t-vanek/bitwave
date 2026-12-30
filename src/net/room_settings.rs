use super::*;
use custom::Record;
#[derive(Default)]
pub(super) struct Rate {
    window: Option<Instant>,
    used: usize,
}
impl Rate {
    pub(super) fn allow(&mut self) -> bool {
        if self
            .window
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(8))
        {
            self.window = Some(Instant::now());
            self.used = 0;
        }
        self.used += 1;
        self.used <= 40
    }
}
impl Mesh {
    pub(super) fn may_present(&self, id: Id) -> bool {
        self.room
            .members
            .get(&id)
            .and_then(|m| m.profile)
            .is_some_and(|key| self.custom.view.rights(&key) & custom::SHARE != 0 &&
                !self.custom.view.blocked(key,md::BLOCK_SHARE|md::STOP))
    }
    pub(super) fn enforce_roles(&mut self) {
        if !self.may_present(self.me) {
            self.cancel("Role nepovoluje sdílení obrazovky.");
        }
        let blocked = self
            .pending
            .keys()
            .copied()
            .filter(|id| !self.may_present(*id))
            .collect::<Vec<_>>();
        for who in blocked {
            self.pending.remove(&who);
        }
        if let Some((id, _)) = self.vote
            && !self.may_present(id)
        {
            self.vote = None;
        }
        if let Some(id) = self.room.sharing
            && !self.may_present(id)
        {
            let stream = self.distribution.stream;
            if id == self.me {
                self.all(Wire::Release(stream));
            }
            self.release_share(id, stream);
        }
        self.grant_next();
    }
    pub(super) fn flush_custom(&mut self) {
        self.custom.retry_write();
        let capacity = self.custom.view.capacity();
        if self.room.capacity != capacity {
            self.room.capacity = capacity;
            if let Some(tx) = &self.published {
                tx.send_modify(|roster| roster.capacity = capacity);
            }
            self.state();
        }
        if self.custom.dirty && self.ui.pair.is_none() && self.published.is_some() {
            self.custom.dirty = self
                .ui
                .events
                .try_send(Output::Settings(Arc::new(self.custom.view.clone())))
                .is_err();
            crate::wake_background();
        }
    }
    pub(super) fn send_custom(&self, record: &Arc<Record>, target: Option<Id>, except: Option<Id>) {
        if self.ui.pair.is_some()
            || (self.net.ticket.live_only()
                && record
                    .personal()
                    .is_some_and(|id| id != self.archive.public()))
        {
            return;
        }
        for (&who, peer) in &self.peers {
            if peer.joined
                && Some(who) != except
                && target.is_none_or(|t| who == t)
                && !self.archive.is_blocked(peer.chat.key, peer.chat.device)
            {
                peer.link.control_with(
                    Wire::Roster(Vec::new()),
                    Some(Extension::Settings(record.clone())),
                );
            }
        }
    }
    pub(super) fn offer_custom(&self, who: Id) {
        for r in self.custom.view.records() {
            self.send_custom(r, Some(who), None);
        }
    }
    pub(super) fn receive_custom(&mut self, who: Id, r: Arc<Record>) {
        if self.ui.pair.is_some() || !self.peers.get_mut(&who).unwrap().custom.allow() {
            return;
        }
        if self.net.ticket.live_only()
            && r.personal()
                .is_some_and(|id| id != self.peers[&who].chat.key)
        {
            return;
        }
        let chat = &self.peers[&who].chat;
        if !chat.enabled || self.archive.is_blocked(chat.key, chat.device) {
            return;
        }
        let pending = self.custom.unsaved();
        if let Ok(true) = self.custom.receive(&self.net.ticket, r.clone()) {
            if !pending && self.custom.unsaved() {
                self.report(Event::Notice("Nová pravidla platí, ale nastavení se neuložilo. Zkontroluj místo na disku. Zápis zopakuji.".into()));
            }
            if r.policy() {
                self.enforce_moderation();
            }
            self.send_custom(&r, None, Some(who));
            self.flush_custom();
        }
    }
    pub(super) fn edit_custom(&mut self, edit: custom::Edit) {
        if self.ui.pair.is_some() || !self.archive.writable() {
            self.chat_error("Změny teď nelze podepsat.");
            return;
        }
        match self
            .custom
            .edit(&self.net.ticket, self.archive.custom_signer(), edit)
        {
            Ok(changed) => {
                for record in changed {
                    self.send_custom(&record, None, None);
                }
                self.enforce_moderation();
                self.flush_custom();
            }
            Err(e) => self.chat_error(&format!("Nastavení se nepodařilo uložit. {e}")),
        }
    }
}
