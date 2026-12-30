//! Targeted receipts use the established encrypted control channel, including
//! over a relay. Old clients ignore the optional tag on an empty roster.
use super::*;
use crate::net::receipts::{Event as Notice, MAX, Receipt, Revision};

impl Mesh {
    pub(super) fn receive_receipts(&mut self, who: Id, mut items: Vec<Receipt>) {
        let Some(p) = self.peers.get_mut(&who) else {
            return;
        };
        if !p.joined
            || !p.chat.enabled
            || items.len() > MAX
            || self.archive.is_blocked(p.chat.key, p.chat.device)
        {
            return;
        }
        let rate = p.receipt_rate.get_or_insert((Instant::now(), 0));
        if rate.0.elapsed() >= Duration::from_secs(1) {
            *rate = (Instant::now(), 0)
        }
        if rate.1 >= 16 {
            return;
        }
        rate.1 += 1;
        let key = p.chat.key;
        let author = self.archive.public();
        if key == author {
            return;
        }
        items.retain(|a| self.archive.receipt_for(a.revision, author));
        if items.is_empty() {
            return;
        }
        let name = self.room.members[&who].name.clone();
        let _ = self
            .ui
            .events
            .try_send(Output::Receipt(Notice::Confirmed((key, name), items)));
        crate::wake_background();
    }
    pub(super) fn send_receipts(&self, target: Hash, mut items: Vec<Receipt>, allow_public: bool) {
        if items.is_empty()
            || items.len() > MAX
            || target == self.archive.public()
            || (self.net.ticket.listing().is_some() && !allow_public)
        {
            return;
        }
        items.retain(|r| self.archive.receipt_for(r.revision, target));
        if items.is_empty() {
            return;
        }
        for p in self.peers.values().filter(|p| {
            p.joined
                && p.chat.enabled
                && p.chat.key == target
                && !self.archive.is_blocked(target, p.chat.device)
        }) {
            let _ = p.link.ctrl.try_send((
                Wire::Roster(vec![]),
                Some(Extension::Receipts(items.clone())),
            ));
        }
    }
    pub(super) fn retry_post(&mut self, r: Revision) {
        // Retry the same signed document. Never create a second post or offer
        // live-only history to a newly joined connection.
        if self.net.ticket.live_only() {
            self.chat_error("Původní přenos byl jen pro tehdy připojené členy.");
            return;
        }
        match self.archive.retry_post(r) {
            Ok((_,image)) if self.custom.view.hidden(self.archive.public(),r.id)
                || self.custom.view.blocked(self.archive.public(),md::CHAT | if image{md::FILES}else{0}) =>
                    self.chat_error("Přenos zprávy je v místnosti omezený."),
            Ok((raw, image)) => self.dispatch_document(r, &raw, image),
            Err(_) => self.chat_error("Tuto verzi zprávy už nelze znovu odeslat."),
        }
    }
}
