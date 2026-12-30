//! An authenticated link is quarantined outside Mesh::peers. Only the
//! moderation handshake is dispatched until both replicas agree on state.
use super::*;
use md::{Action as Rule, Signed};

#[derive(Serialize, Deserialize)]
enum Control {
    Policy(Vec<u8>),
    Orders(Vec<Signed>),
    End,
    Ready(Hash),
    Heartbeat(Hash),
    Version(Hash),
    Reason(Hash, String),
}
fn send(link: &Link<Wire>, msg: &Control) {
    if let Ok(data) = postcard::to_allocvec(msg) {
        link.control_with(Wire::Roster(vec![]), Some(Extension::Moderation(data)));
    }
}
fn decode(data: &[u8]) -> Option<Control> {
    let (msg, rest) = postcard::take_from_bytes(data).ok()?;
    rest.is_empty().then_some(msg)
}
pub(super) struct Waiting {
    arrival: Arrival,
    author: Hash,
    device: Hash,
    start: Instant,
    seen: bool,
    ended: bool,
    orders: Vec<Signed>,
    confirmed: Option<Hash>,
    sent: Option<Hash>,
    joined: Option<(Wire, ControlExtra)>,
}
#[derive(Default)]
pub(super) struct Admission {
    pub(super) pending: BTreeMap<(Id, u64), Waiting>,
    heartbeat: Option<Instant>,
    authorities: BTreeMap<Id, (u64, Hash, Instant)>,
}
fn offer(link: &Link<Wire>, board: &custom::Board) {
    let orders: Vec<_> = board.signed_orders().map(|s| s.as_ref().clone()).collect();
    for batch in orders.chunks(8) {
        send(link, &Control::Orders(batch.to_vec()));
    }
}
impl Mesh {
    pub(super) fn sync_admission(&self, who: Id) {
        let peer = &self.peers[&who];
        if peer.moderated && peer.admitted_version != self.custom.view.moderation_version() {
            if let Some(policy) = self.custom.view.records().find(|r| r.policy()) {
                peer.link.control_with(
                    Wire::Roster(vec![]),
                    Some(Extension::Settings(policy.clone())),
                );
            }
            offer(&peer.link, &self.custom.view);
        }
    }
    pub(super) fn check_entry(&mut self, a: Arrival, author: Hash, device: Hash) {
        let who = id(a.profile.address.id);
        self.dialing.insert(who);
        if self.admission.pending.len() >= CAPACITY
            || self.custom.view.blocked(author, md::BAN | md::KICK)
        {
            self.dialing.remove(&who);
            self.expected.remove(&who);
            a.link
                .control(Wire::Refused("Přístup do místnosti je omezen.".into()));
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(1)).await;
                drop(a.link);
            });
            return;
        }
        let board = &self.custom.view;
        if let Some(policy) = board.records().find(|r| r.policy())
            && let Ok(data) = postcard::to_allocvec(policy.as_ref())
        {
            send(&a.link, &Control::Policy(data));
        }
        offer(&a.link, board);
        send(&a.link, &Control::End);
        self.admission.pending.insert(
            (who, a.serial),
            Waiting {
                arrival: a,
                author,
                device,
                start: Instant::now(),
                seen: false,
                ended: false,
                orders: vec![],
                confirmed: None,
                sent: None,
                joined: None,
            },
        );
    }

    pub(super) fn allowed_entry(&self, author: Hash, device: Hash) -> bool {
        self.member_allowed(author,device) && !self.custom.view.blocked(author, md::BAN | md::KICK)
            && !self
                .custom
                .view
                .blocked(self.archive.public(), md::BAN | md::KICK)
            && !self.archive.is_blocked(author, device)
    }
    pub(super) fn authorized_entry(&self, author: Hash) -> bool {
        let board = &self.custom.view;
        if !board.options().strict {
            return true;
        }
        if self.custom.unsaved() || board.journal_failed {
            return false;
        }
        if board.authority(self.archive.public()) || board.authority(author) {
            return true;
        }
        let version = board.moderation_version();
        self.admission
            .authorities
            .iter()
            .any(|(id, (serial, v, time))| {
                time.elapsed() < Duration::from_secs(8)
                    && *v == version
                    && self.peers.get(id).is_some_and(|peer| {
                        peer.joined && peer.serial == *serial && board.authority(peer.chat.key)
                    })
            })
    }

    fn finish_entry(&mut self, mut p: Waiting) -> Result<()> {
        let version = self.custom.view.moderation_version();
        if !self.allowed_entry(p.author, p.device)
            || p.confirmed.is_some_and(|v| v != version)
            || p.sent.is_some_and(|v| v != version)
        {
            self.dialing.remove(&id(p.arrival.profile.address.id));
            p.arrival.link.control(Wire::Refused(
                "Oprávnění nebo stav místnosti se změnily.".into(),
            ));
            return Ok(());
        }
        let ok = self.authorized_entry(p.author);
        if ok && p.sent.is_none() {
            send(&p.arrival.link, &Control::Ready(version));
            p.sent = Some(version);
        }
        if !ok || p.confirmed.is_none() {
            self.admission
                .pending
                .insert((id(p.arrival.profile.address.id), p.arrival.serial), p);
            return Ok(());
        }
        let who = id(p.arrival.profile.address.id);
        let serial = p.arrival.serial;
        self.admit(p.arrival, p.author, p.device, true)?;
        if let Some((wire, extra)) = p.joined
            && self
                .peers
                .get(&who)
                .is_some_and(|peer| peer.serial == serial)
        {
            self.control(who, wire, extra)?;
        }
        Ok(())
    }

    pub(super) fn entry_packet(&mut self, who: Id, serial: u64, packet: Packet) -> Result<()> {
        let Packet::Control(wire, extra) = packet else {
            return Ok(());
        };
        let mut p = self.admission.pending.remove(&(who, serial)).unwrap();
        match (wire, extra) {
            (Wire::Roster(list), Some(Extension::Moderation(data))) if list.is_empty() => {
                let first = !p.seen;
                p.seen = true;
                match decode(&data) {
                    Some(Control::Policy(bytes)) if first => {
                        let Some(r) = custom::Record::decode(&bytes).filter(|r| r.policy()) else {
                            return Ok(());
                        };
                        let r = Arc::new(r);
                        match self.custom.receive(&self.net.ticket, r.clone()) {
                            Ok(true) => {
                                self.send_custom(&r, None, None);
                                self.enforce_moderation();
                            }
                            Ok(false) => {}
                            Err(_) => return Ok(()),
                        }
                    }
                    Some(Control::Orders(batch))
                        if !p.ended
                            && batch.len() <= 8
                            && p.orders.len() + batch.len() <= md::MAX * 2 =>
                    {
                        p.orders.extend(batch);
                    }
                    Some(Control::End) if !p.ended => {
                        p.ended = true;
                        p.orders.retain(|s| s.for_policy(&self.custom.view));
                        let Ok(added) = self.custom.receive_orders(std::mem::take(&mut p.orders))
                        else {
                            return Ok(());
                        };
                        self.forward_orders(&added, None);
                        return self.finish_entry(p);
                    }
                    Some(Control::Ready(version)) if p.ended => {
                        p.confirmed = Some(version);
                        return self.finish_entry(p);
                    }
                    _ => return Ok(()),
                }
            }
            // The other side may have joined just as our authority became
            // unavailable. Do not lose the acknowledgement while waiting.
            (wire @ Wire::Joined(_), extra)
                if p.sent.is_some() && p.confirmed.is_some() && p.joined.is_none() =>
            {
                p.joined = Some((wire, extra));
            }
            (wire @ Wire::Joined(_), extra) if self.membership.book.is_none() && !p.seen && !self.custom.view.options().strict => {
                if !self.allowed_entry(p.author, p.device) {
                    return Ok(());
                }
                self.admit(p.arrival, p.author, p.device, false)?;
                if self
                    .peers
                    .get(&who)
                    .is_some_and(|peer| peer.serial == serial)
                {
                    self.control(who, wire, extra)?;
                }
                return Ok(());
            }
            (Wire::Refused(reason), _) => {
                self.dialing.remove(&who);
                if self.published.is_none() {
                    bail!("{reason}");
                }
                self.report(Event::Notice(reason));
                self.expected.remove(&who);
                return Ok(());
            }
            _ => {}
        }
        self.admission.pending.insert((who, serial), p);
        Ok(())
    }

    pub(super) fn moderation_tick(&mut self) -> Result<()> {
        if self.ui.pair.is_some() {
            return Ok(());
        }
        self.custom.expire_audit();
        let board = &self.custom.view;
        if self.published.is_some() && board.blocked(self.archive.public(), md::BAN | md::KICK) {
            bail!("Přístup do místnosti byl omezen správou místnosti.");
        }
        let authority = board.options().strict
            && board.authority(self.archive.public())
            && !self.custom.unsaved()
            && !board.journal_failed;
        let interval = if authority { 2 } else { 8 };
        if self
            .admission
            .heartbeat
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(interval))
        {
            let version = board.moderation_version();
            let beat = if authority {
                Control::Heartbeat(version)
            } else {
                Control::Version(version)
            };
            for peer in self.peers.values().filter(|p| p.joined && p.moderated) {
                send(&peer.link, &beat);
            }
            self.admission.heartbeat = Some(Instant::now());
        }
        let mut ready = vec![];
        for (&key, p) in &self.admission.pending {
            if p.start.elapsed() > Duration::from_secs(15)
                || p.ended
                    && (p.sent.is_none() || p.confirmed.is_some())
                    && self.authorized_entry(p.author)
            {
                ready.push(key);
            }
        }
        for key in ready {
            let p = self.admission.pending.remove(&key).unwrap();
            if p.start.elapsed() > Duration::from_secs(15) {
                self.dialing.remove(&key.0);
                self.expected.remove(&key.0);
                self.report(Event::Notice(
                    "Vstup čeká na kompatibilní verzi nebo potvrzení správy místnosti.".into(),
                ));
            } else {
                self.finish_entry(p)?;
            }
        }
        Ok(())
    }

    fn forward_orders(&mut self, added: &[Arc<Signed>], except: Option<Id>) {
        if added.is_empty() {
            return;
        }
        for batch in added.chunks(8) {
            let msg = Control::Orders(batch.iter().map(|s| s.as_ref().clone()).collect());
            for (&id, peer) in &self.peers {
                if Some(id) != except && peer.joined && peer.moderated {
                    send(&peer.link, &msg);
                }
            }
        }
        for s in added {
            if s.order.target == self.archive.public() && s.order.live(archive::now()) {
                self.report(Event::Notice(format!(
                    "Moderování místnosti · {}",
                    s.order.action.label()
                )));
            }
        }
        self.enforce_moderation();
        self.flush_custom();
        for signed in added {
            if let Rule::Lift(id) = signed.order.action
                && let Some(original) = self.custom.view.order(id)
                && let Rule::Hide(message) = original.action
                && let Some(post) = self.archive.visible_post(original.target, message)
            {
                self.show_post(post);
            }
        }
    }

    pub(super) fn receive_moderation(&mut self, who: Id, data: &[u8]) {
        let peer = self.peers.get_mut(&who).unwrap();
        if self.ui.pair.is_some()
            || !peer.moderated
            || !peer.moderation_rate.allow()
            || self.archive.is_blocked(peer.chat.key, peer.chat.device)
        {
            return;
        }
        let actor = peer.chat.key;
        match decode(data) {
            Some(Control::Orders(batch)) if batch.len() <= 8 => {
                if let Ok(added) = self.custom.receive_orders(batch) {
                    self.forward_orders(&added, Some(who));
                }
            }
            Some(ref notice @ (Control::Heartbeat(v) | Control::Version(v))) => {
                if matches!(notice, Control::Heartbeat(_)) && self.custom.view.authority(actor) {
                    self.admission
                        .authorities
                        .insert(who, (peer.serial, v, Instant::now()));
                } else {
                    self.admission.authorities.remove(&who);
                }
                // Both peers advertise independently. A missed settings update
                // or an over-budget batch is retried on the next comparison.
                if v != self.custom.view.moderation_version()
                    && peer
                        .last_repair
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(8))
                {
                    peer.last_repair = Some(Instant::now());
                    if let Some(policy) = self.custom.view.records().find(|r| r.policy()) {
                        peer.link.control_with(
                            Wire::Roster(vec![]),
                            Some(Extension::Settings(policy.clone())),
                        );
                    }
                    offer(&peer.link, &self.custom.view);
                }
            }
            Some(Control::Reason(id, text)) if md::valid_reason(&text) => {
                if let Some(o) = self.custom.view.order(id)
                    && o.actor == actor
                    && o.target == self.archive.public()
                {
                    self.report(Event::Notice(format!("Moderování · {text}")));
                }
            }
            _ => {}
        }
    }

    pub(super) fn moderate(&mut self, cmd: md::Command) {
        if self.ui.pair.is_some() || !self.archive.writable() || self.ui.media.borrow().locked {
            self.chat_error("Moderování není dostupné.");
            return;
        }
        if matches!(
            cmd.action,
            Rule::Kick | Rule::Disconnect | Rule::Stop | Rule::Warn
        ) && !self
            .peers
            .values()
            .any(|p| p.joined && p.chat.key == cmd.target)
        {
            self.chat_error("Člen už není v místnosti.");
            return;
        }
        match self.custom.issue_order(self.archive.custom_signer(), &cmd) {
            Ok(order) => {
                let id = order.order.id;
                // Queue private feedback after the signed order but before a kick closes the link.
                if !cmd.reason.is_empty() {
                    for peer in self
                        .peers
                        .values()
                        .filter(|p| p.joined && p.chat.key == cmd.target)
                    {
                        send(&peer.link, &Control::Orders(vec![order.as_ref().clone()]));
                        send(&peer.link, &Control::Reason(id, cmd.reason.clone()));
                    }
                }
                self.forward_orders(&[order], None);
            }
            Err(e) => self.chat_error(&e.to_string()),
        }
    }

    pub(super) fn enforce_moderation(&mut self) {
        self.queue_changed();
        self.enforce_roles();
        let board = &self.custom.view;
        let mut gone = vec![];
        let mut mute = vec![];
        for (&id, m) in &self.room.members {
            let Some(key) = m.profile else { continue };
            if id != self.me
                && (board.blocked(key, md::BAN | md::KICK)
                    || board.options().strict && self.peers.get(&id).is_some_and(|p| !p.moderated))
            {
                gone.push(id);
            } else if m.listening
                && (board.blocked(key, md::DROP_CALL) || m.mic && board.blocked(key, md::MUTE))
            {
                mute.push((id, !board.blocked(key, md::DROP_CALL)));
            }
        }
        for (id, listening) in mute {
            self.ui.mixer.stop_speaker(id);
            self.apply(
                id,
                Action::Call {
                    listening,
                    mic: false,
                },
            );
            if id == self.me {
                self.all(Wire::Call(listening, false));
            }
        }
        for id in gone {
            self.expected.remove(&id);
            self.admission.authorities.remove(&id);
            if let Some(p) = self.peers.remove(&id) {
                p.link.control(Wire::Refused("Přístup byl omezen.".into()));
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(450)).await;
                    p.link.conn.close(35u32.into(), b"room restriction");
                });
            }
            if let Err(e) = self.lost(id) {
                self.chat_error(&e.to_string());
            }
        }
    }
}
