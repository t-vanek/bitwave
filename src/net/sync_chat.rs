use super::*;
use crate::net::archive::{self, Origin, Post};
use crate::net::receipts::{Event as Notice, Revision};
use archive::dag::groups;
use std::collections::VecDeque;
#[path = "archive_sync.rs"]
mod archive_sync;
#[path = "paging.rs"]
mod paging;

#[derive(Default)]
pub(super) struct Exchange {
    pub(super) wait_for_trust: bool,
    pub enabled: bool,
    paged: bool,
    catchup: Option<paging::Catchup>,
    frontier_seen: bool,
    query_at: Option<(Instant, u16)>,
    sync: archive_sync::Sync,
    pub(super) key: Hash,
    pub(super) device: Hash,
    tips: Vec<Hash>,
    remote: Vec<Hash>,
    requested: Option<(Instant, Vec<Hash>)>,
    asked_groups: Option<(Instant, Vec<Hash>)>,
    group_offset: usize,
    served_groups: Option<Instant>,
    group_retry: Option<Instant>,
    pub(super) published: VecDeque<(Hash, Hash)>,
    pub(super) files: file_transfer::Serving,
    serving: Option<(Instant, u16)>,
    indexed: Option<Instant>,
    advertised: Option<(Instant, Vec<Hash>)>,
    receive_window: Option<Instant>,
    waiting: VecDeque<(Wire, Revision)>,
    pending: VecDeque<(Hash, Option<String>)>,
    busy: bool,
    received: usize,
    sent: usize,
    requests: usize,
    window: Option<Instant>,
    start: Option<Instant>,
    live: usize,
    pictures: usize,
}
impl Exchange {
    pub(super) fn synchronizing(&self) -> bool {
        self.catchup.is_some() || self.busy || !self.pending.is_empty()
    }
    fn publish(&mut self, id: Hash, hash: Hash) {
        self.published.retain(|(old, _)| *old != id);
        if self.published.len() >= archive::COUNT {
            self.published.pop_front();
        }
        self.published.push_back((id, hash));
    }
    fn offered(&self, hash: Hash) -> bool {
        self.published.iter().any(|(_, h)| *h == hash)
    }
    fn allow(&mut self, photo: bool) -> bool {
        if !self.enabled {
            return false;
        }
        if self
            .start
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(10))
        {
            self.live = 0;
            self.pictures = 0;
            self.start = Some(Instant::now());
        }
        if self.live >= 48 || (photo && self.pictures >= 5) {
            return false;
        }
        self.live += 1;
        self.pictures += usize::from(photo);
        true
    }
}
#[derive(Default)]
pub(super) struct Transfers {
    browse: Option<paging::Request>,
    busy: BTreeSet<Hash>,
    status: Option<identity::Status>,
    traffic: Arc<std::sync::Mutex<archive::storage::Traffic>>,
}
impl Exchange {
    pub(super) fn verified(key: Hash, device: Hash) -> Self {
        Self {
            key,
            device,
            ..Default::default()
        }
    }
}
impl Peer {
    fn dispatch_chat(&mut self, wire: Wire, revision: Revision) -> bool {
        if self.joined {
            if self.link.ctrl.try_send((wire, None)).is_ok() {
                return true;
            }
            self.link.conn.close(1u32.into(), b"slow peer");
        } else {
            if self.chat.waiting.len() == 32 {
                self.chat.waiting.pop_front();
            }
            self.chat.waiting.push_back((wire, revision));
        }
        false
    }
}
impl Mesh {
    pub(super) fn open_batch(
        &mut self,
        who: Id,
        batch: archive::dag::Batch,
    ) -> Option<Vec<archive::dag::Node>> {
        let from = self.peers[&who].chat.key;
        let needs_trust = !self.archive.repairing() && batch.needs_trust(&self.archive.graph, from);
        let nodes = batch.open(self.archive.scope, from).ok()?;
        if needs_trust && !identity::trusted(self.archive.scope, from) {
            let peer = self.peers.get_mut(&who)?;
            if !peer.chat.wait_for_trust {
                peer.chat.wait_for_trust = true;
                let name = &self.room.members[&who].name;
                self.chat_error(&format!("Starší archiv od {name} čeká na porovnání otisků v Nastavení → Identita → Kontakty a zařízení."));
            }
            return None;
        }
        Some(nodes)
    }
    pub(super) fn start_chat(&mut self, who: Id) {
        let peer = self.peers.get_mut(&who).unwrap();
        peer.joined = true;
        // Unknown optional tails on an empty roster are ignored by legacy peers.
        peer.link
            .control_with(Wire::Roster(Vec::new()), Some(Extension::Opus));
        peer.link
            .control_with(Wire::Roster(Vec::new()), Some(Extension::TimedMedia));
        peer.chat.enabled = true;
        peer.chat.paged = true;
        peer.chat.sync.ranges = true;
        let ids = self.archive.select_visible(archive::Direction::Latest,&self.custom.view).ids();
        if self.ui.persistent && !self.net.ticket.live_only() && !ids.is_empty() {
            peer.chat.catchup = Some(paging::Catchup::new(self.archive.begin_catchup()));
        }
        for (wire, revision) in std::mem::take(&mut peer.chat.waiting) {
            if peer.dispatch_chat(wire, revision) {
                let _ = self
                    .ui
                    .events
                    .try_send(Output::Receipt(Notice::History(vec![revision])));
            }
        }
        peer.chat.advertised = Some((Instant::now(), ids.clone()));
        peer.offer_graph(&self.archive.graph);
        // Use the authenticated signing identity, never a nickname or a relayed roster.
        self.ui.mixer.bind(who, &peer.chat.key);
        self.room.members.get_mut(&who).unwrap().profile = Some(peer.chat.key);
        if !self.net.ticket.live_only() {
            self.tell(who, Wire::History(ids));
        }
        self.state();
        self.offer_names(who);
    }
    pub(super) fn graph_heads(&mut self, who: Id, ids: Vec<Hash>, count: Option<u64>) {
        let p = self.peers.get_mut(&who).unwrap();
        if !p.chat.enabled || ids.len() > archive::dag::MAX_HEADS {
            return;
        }
        if p.chat.sync.ranges != count.is_some() {
            return;
        }
        if let Some(n) = count {
            if (n == 0) != ids.is_empty() || n < ids.len() as u64 {
                return;
            }
            p.chat.sync.total = n;
        }
        p.chat.frontier_seen = true;
        p.chat.remote = ids;
        self.ask_graph(who);
    }
    fn ask_graph(&mut self, who: Id) {
        let p = self.peers.get_mut(&who).unwrap();
        if p.chat.wait_for_trust {
            if !identity::trusted(self.archive.scope, p.chat.key) {
                return;
            }
            p.chat.wait_for_trust = false;
            p.chat.requested = None;
        }
        if !p.chat.enabled
            || p.chat
                .requested
                .as_ref()
                .is_some_and(|(t, _)| t.elapsed() < Duration::from_secs(3))
        {
            return;
        }
        if self.archive.repairing() {
            if !p.chat.sync.allow_request() {
                return;
            }
            let ids = self.archive.repair_request();
            if !ids.is_empty() {
                p.chat.requested = Some((Instant::now(), ids.clone()));
                p.link.control(Wire::Need(ids));
            }
            return;
        }
        if !self.archive.writable() {
            return;
        }
        if p.chat.sync.ranges {
            let g = &self.archive.graph;
            if p.chat.remote.iter().all(|h| g.known(h)) {
                p.chat.sync.done();
                if let Some(ids) = p.chat.sync.deferred.take() {
                    self.inventory(who, ids);
                }
                return;
            }
            if p.chat.sync.pull(&p.link, g) {
                return;
            }
        }
        let ids = self.archive.graph.request(&p.chat.remote);
        if !ids.is_empty() {
            p.chat.requested = Some((Instant::now(), ids.clone()));
            p.link.control(Wire::Need(ids));
        }
    }
    pub(super) fn graph_request(&mut self, who: Id, ids: Vec<Hash>) {
        let p = self.peers.get_mut(&who).unwrap();
        if !p.chat.enabled || ids.is_empty() || ids.len() > archive::dag::PAGE {
            return;
        }
        let rate = p.chat.serving.get_or_insert((Instant::now(), 0));
        if rate.0.elapsed() >= Duration::from_secs(1) {
            *rate = (Instant::now(), 0);
        }
        if rate.1 >= 32 {
            return;
        }
        rate.1 += 1;
        let page = self.archive.graph.page(ids);
        if let Ok(batch) = self.archive.seal_page(page) {
            p.link.control(Wire::Nodes(batch));
        }
    }
    pub(super) fn graph_nodes(&mut self, who: Id, nodes: Vec<archive::dag::Node>) {
        let p = self.peers.get_mut(&who).unwrap();
        let Some((_, requested)) = p.chat.requested.take() else {
            return;
        };
        if !p.chat.enabled || nodes.is_empty() || nodes.len() > archive::dag::PAGE {
            return;
        }
        if self.archive.repairing() {
            if let Err(e) = self.archive.repair_accept(&requested, nodes) {
                self.chat_error(&e.to_string());
            }
            self.ask_graph(who);
            return;
        }
        p.chat.sync.tried_page = true;
        let before = self.archive.graph.len();
        let conflicts = self.archive.graph.conflicts();
        let mut allowed: BTreeSet<_> = requested.into_iter().collect();
        for n in nodes {
            if !allowed.remove(&n.id()) {
                break;
            }
            allowed.extend(n.dependencies());
            if let Err(e) = self.archive.graph.receive(&self.archive.scope, n) {
                self.chat_error(&format!("Záznam grafu byl odmítnut. {e}"));
                break;
            }
        }
        if before != self.archive.graph.len() || conflicts != self.archive.graph.conflicts() {
            for post in self.archive.purge_deleted() {
                self.show_post(post);
            }
            self.archive.checkpoint();
        }
        self.ask_graph(who);
    }
    pub(super) fn send_groups(&mut self, who: Id, ids: Vec<Hash>) {
        let Some(p) = self.peers.get_mut(&who) else {
            return;
        };
        if !p.joined
            || !p.chat.enabled
            || self.net.ticket.live_only()
            || self.archive.repairing()
            || self.archive.is_blocked(p.chat.key, p.chat.device)
            || ids.is_empty()
            || ids.len() > groups::PAGE_SIZE
            || p.chat
                .served_groups
                .is_some_and(|t| t.elapsed() < Duration::from_millis(150))
        {
            return;
        }
        p.chat.served_groups = Some(Instant::now());
        let certs = ids
            .iter()
            .filter_map(|id| self.archive.graph.groups.get(id).cloned())
            .collect();
        p.link.control(Wire::Groups(certs));
    }
    pub(super) fn receive_groups(&mut self, who: Id, certs: Vec<groups::Certificate>) {
        let Some(p) = self.peers.get_mut(&who) else {
            return;
        };
        if !p.joined
            || !p.chat.enabled
            || self.net.ticket.live_only()
            || !self.archive.writable()
            || self.archive.is_blocked(p.chat.key, p.chat.device)
        {
            return;
        }
        let Some((_, mut ids)) = p.chat.asked_groups.take() else {
            return;
        };
        if certs.len() > ids.len() {
            return;
        }
        let mut changed = false;
        for cert in certs {
            if let Some(index) = ids.iter().position(|id| *id == cert.last) {
                ids.swap_remove(index);
                changed |= self.archive.graph.accept_group(cert).unwrap_or(false);
            }
        }
        if changed {
            p.chat.group_offset = 0;
            self.archive.checkpoint();
        } else {
            p.chat.group_retry = Some(Instant::now() + Duration::from_secs(10));
        }
    }
    pub(super) fn sync_history(&mut self) {
        match self.archive.compact_groups(4) {
            Ok(0) => {}
            Ok(_) => self.archive.checkpoint(),
            Err(_) => self
                .chat_error("Skupinu podpisů nelze ověřit. Původní podpisy zůstávají v archivu."),
        }
        self.flush_browse();
        let (evicted, failed) = self.archive.maintain();
        if failed {
            self.chat_error("Přílohu nelze ověřit. Úklid byl zastaven.");
        }
        if !evicted.is_empty() {
            let _ = self.ui.events.try_send(Output::Evicted(evicted));
            crate::wake_background();
        }
        match self.archive.repair_poll() {
            Ok(Some(posts)) => {
                for post in posts {
                    self.show_post(post);
                }
                self.open_names();
                for id in self.peers.keys().copied().collect::<Vec<_>>() {
                    self.offer_names(id);
                }
                self.chat_error("Archiv byl obnoven a podpisy ověřeny.");
                for p in self.peers.values_mut() {
                    p.chat.advertised = None;
                    p.chat.requested = None;
                }
            }
            Ok(None) => {}
            Err(e) => self.chat_error(&format!("Ověření archivu selhalo. {e}")),
        }
        let tips = self.archive.graph.heads();
        let mut members = vec![];
        for (&who, p) in self
            .peers
            .iter_mut()
            .filter(|(_, p)| p.joined && p.chat.enabled)
        {
            if self.archive.is_blocked(p.chat.key, p.chat.device) {
                p.link.conn.close(0u32.into(), b"revoked");
                continue;
            }
            if !self.net.ticket.live_only()
                && self.archive.writable()
                && self.archive.graph.groups.waiting() > 0
                && p.chat
                    .asked_groups
                    .as_ref()
                    .is_none_or(|(t, _)| t.elapsed() >= Duration::from_secs(5))
                && p.chat.group_retry.is_none_or(|t| Instant::now() >= t)
            {
                let ids = self.archive.graph.request_groups(p.chat.group_offset);
                if !ids.is_empty() {
                    p.chat.group_offset = p.chat.group_offset.wrapping_add(ids.len());
                    p.chat.asked_groups = Some((Instant::now(), ids.clone()));
                    p.chat.group_retry = Some(Instant::now() + Duration::from_millis(250));
                    p.link.control(Wire::GroupNeed(ids));
                }
            }
            members.push((
                self.room.members[&who].name.clone(),
                p.chat.key,
                p.chat.device,
            ));
            if p.chat.tips != tips {
                p.offer_graph(&self.archive.graph);
            }
        }
        self.resume_pages();
        let mut status = self.archive.status(members);
        status.storage.traffic = *self.transfers.traffic.lock().unwrap();
        status.wait_for_trust = self.peers.values().any(|p| p.chat.wait_for_trust);
        status.syncing = self
            .peers
            .values()
            .any(|p| p.chat.catchup.is_some() || p.chat.busy || !p.chat.pending.is_empty());
        status.older = self
            .peers
            .values()
            .any(|p| p.joined && p.chat.enabled && !p.chat.sync.ranges);
        status.remaining = self
            .peers
            .values()
            .map(|p| p.chat.sync.remaining())
            .max()
            .unwrap_or_default();
        let missing: BTreeSet<_> = self
            .peers
            .values()
            .flat_map(|p| self.archive.graph.request(&p.chat.remote))
            .collect();
        status.missing = status.missing.max(missing.len());
        if self.transfers.status.as_ref() != Some(&status)
            && self
                .ui
                .events
                .try_send(Output::Ledger(Box::new(status.clone())))
                .is_ok()
        {
            self.transfers.status = Some(status);
            crate::wake_background();
        }
        for who in self.peers.keys().copied().collect::<Vec<_>>() {
            self.ask_graph(who);
        }

        if self.net.ticket.live_only() {
            return;
        }
        let ids = self.archive.select_visible(archive::Direction::Latest,&self.custom.view).ids();
        let now = Instant::now();
        for p in self
            .peers
            .values_mut()
            .filter(|p| p.joined && p.chat.enabled)
        {
            if p.chat.advertised.as_ref().is_none_or(|(time, list)| {
                time.elapsed() >= Duration::from_secs(if list == &ids { 60 } else { 2 })
            }) {
                p.link.control(Wire::History(ids.clone()));
                p.chat.advertised = Some((now, ids.clone()));
            }
        }
    }
    pub(super) fn show_post(&self, mut post: Post) {
        if self.custom.view.hidden(post.key,post.details.id){return;}
        if !post.historical {
            post.details.sender = if post.mine {
                Some(self.me)
            } else {
                self.peers
                    .iter()
                    .find(|(_, p)| {
                        p.chat.key == post.key
                            && self.room.members[&id(p.address.id)].name == post.name
                    })
                    .map(|(&id, _)| id)
            };
        }
        let _ = self.ui.events.try_send(Output::Post(post));
        crate::wake_background();
    }
    pub(super) fn chat_error(&self, text: &str) {
        let _ = self.ui.events.try_send(Output::ChatError(text.to_owned()));
        crate::wake_background();
    }
    pub(super) fn post(&mut self, name: String, text: String, image: &[u8], reply: Option<Hash>) {
        if let Err(e) = self.publish_post(&name, &text, image, reply, false) {
            self.chat_error(&format!("Zprávu nelze odeslat. {e}"));
        }
    }
    pub(super) fn publish_post(
        &mut self,
        name: &str,
        text: &str,
        image: &[u8],
        reply: Option<Hash>,
        file: bool,
    ) -> Result<()> {
        ensure!(
            !self.archive.repairing(),
            "Dokonči obnovu historie před odesláním zprávy."
        );
        ensure!(!self.custom.view.blocked(self.archive.public(),md::CHAT),"Psaní je v místnosti omezené.");
        ensure!(!(file||!image.is_empty()) || !self.custom.view.blocked(self.archive.public(),md::FILES),"Přílohy jsou v místnosti omezené.");
        let raw = if file {
            self.archive.create_post(name, text, image, reply, true)?
        } else {
            self.archive.create(name, text, image, reply)?
        };
        let post = self
            .archive
            .insert(raw.clone(), Origin::Local)?
            .context("Zprávu nelze uložit.")?;
        self.dispatch_document(Revision::of(&post), &raw, !image.is_empty());
        self.sync_history();
        self.show_post(post);
        Ok(())
    }
    pub(super) fn dispatch_document(&mut self, revision: Revision, raw: &Frame, image: bool) {
        let hash = archive::digest(raw);
        let mut targets = Vec::new();
        let mut queued = false;
        let mut failed = false;
        for (id, peer) in &mut self.peers {
            if self.archive.is_blocked(peer.chat.key, peer.chat.device) {
                continue;
            }
            let wire = if image || archive::bulk_text(raw) {
                Wire::Photo(hash)
            } else {
                Wire::Signed((**raw).clone())
            };
            if self.net.ticket.live_only() {
                peer.chat.publish(revision.id, hash);
            }
            targets.push((peer.chat.key, self.room.members[id].name.clone()));
            let posted = peer.dispatch_chat(wire, revision);
            queued |= posted;
            failed |= peer.joined && !posted;
        }
        let _ = self.ui.events.try_send(Output::Receipt(Notice::Dispatch {
            revision,
            targets,
            queued,
            failed,
        }));
    }
    pub(super) fn change(&mut self, change: archive::Change) -> Result<()> {
        use archive::Change::*;
        let me=self.archive.public();
        ensure!(!matches!(change,React(..))||!self.custom.view.blocked(me,md::REACT),"Reakce jsou v místnosti omezené.");
        ensure!(!matches!(change,Edit(..))||!self.custom.view.blocked(me,md::CHAT),"Psaní je v místnosti omezené.");
        let (post, wire) = match change {
            Reply(id, text, image) => {
                self.post(
                    self.room.members[&self.me].name.clone(),
                    text,
                    image.as_deref().map_or(&[], Vec::as_slice),
                    Some(id),
                );
                return Ok(());
            }
            React(id, emoji) => {
                let data = self.archive.toggle(id, &emoji)?;
                (
                    self.archive.react(&data, self.archive.public())?,
                    Some(Wire::Reaction(data)),
                )
            }
            Edit(id, _) | Delete(id) | StopSharing(id) => {
                let raw = match change {
                    StopSharing(_) => self.archive.stop_sharing(id)?,
                    Edit(_, ref body) => self.archive.revise(id, Some(body))?,
                    Delete(_) => self.archive.revise(id, None)?,
                    _ => unreachable!(),
                };
                let post = self.archive.insert(raw.clone(), Origin::Local)?;
                if matches!(change, StopSharing(_))
                    || post.as_ref().is_some_and(|p| p.details.deleted)
                {
                    self.clear_file_sources();
                }
                // Use bounded history transfer for images and large UTF-8 documents.
                let wire = post.as_ref().map(|p| {
                    if p.image.is_some() || archive::bulk_text(&raw) {
                        Wire::Photo(archive::digest(&raw))
                    } else {
                        Wire::Signed((*raw).clone())
                    }
                });
                (post, wire)
            }
        };
        let post = post.context("Změnu zprávy nelze uložit.")?;
        if let Some(wire) = wire {
            let announce = !post.details.deleted && !matches!(wire, Wire::Reaction(_));
            let revision = Revision::of(&post);
            let mut targets = Vec::new();
            let (mut queued, mut failed) = (false, false);
            for (who, p) in self
                .peers
                .iter_mut()
                .filter(|(_, p)| p.joined && p.chat.enabled)
            {
                if self.net.ticket.live_only() {
                    if !post.details.deleted
                        && !p
                            .chat
                            .published
                            .iter()
                            .any(|(id, _)| *id == post.details.id)
                        && !matches!(wire, Wire::Reaction(_))
                    {
                        continue;
                    }
                    if let Wire::Photo(hash) = wire {
                        p.chat.publish(post.details.id, hash);
                    }
                }
                if announce {
                    targets.push((p.chat.key, self.room.members[who].name.clone()));
                    let ok = p.dispatch_chat(wire.clone(), revision);
                    queued |= ok;
                    failed |= !ok;
                } else {
                    p.link.control(wire.clone());
                }
            }
            if announce {
                let _ = self.ui.events.try_send(Output::Receipt(Notice::Dispatch {
                    revision,
                    targets,
                    queued,
                    failed,
                }));
            }
        }
        self.sync_history();
        self.show_post(post);
        Ok(())
    }
    pub(super) fn direct_reaction(&mut self, who: Id, bytes: Vec<u8>) {
        if self.custom.view.blocked(self.peers[&who].chat.key,md::REACT){return;}
        let chat = &mut self.peers.get_mut(&who).unwrap().chat;
        if chat.allow(false)
            && let Ok(Some(post)) = self.archive.apply_reaction(&bytes, chat.key, false)
        {
            self.show_post(post);
        }
    }
    pub(super) fn direct_text(&mut self, who: Id, raw: Vec<u8>) {
        let peer = self.peers.get_mut(&who).unwrap();
        if !peer.chat.allow(false) {
            return;
        }
        let origin = Origin::Direct(peer.chat.key, &self.room.members[&who].name, false);
        if let Ok(Some(post)) = self.archive.insert_checked(Arc::new(raw), origin,Some(&self.custom.view)) {
            self.show_post(post);
        }
    }
    pub(super) fn inventory(&mut self, who: Id, ids: Vec<Hash>) {
        let chat = &mut self.peers.get_mut(&who).unwrap().chat;
        if self.net.ticket.live_only()
            || !chat.enabled
            || chat
                .indexed
                .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
            || ids.len() > archive::COUNT
        {
            return;
        }
        if self.archive.repairing()
            || chat.sync.ranges && chat.remote.iter().any(|h| !self.archive.graph.known(h))
        {
            chat.sync.deferred = Some(ids);
            return;
        }
        chat.indexed = Some(Instant::now());
        if chat
            .receive_window
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(60))
        {
            chat.receive_window = Some(Instant::now());
            chat.received = 0;
        }
        if chat.catchup.is_none() {
            chat.pending
                .retain(|(id, name)| name.is_some() || ids.contains(id));
        }
        for hash in ids {
            if chat.pending.len() < archive::COUNT
                && !self.archive.has(&hash)
                && !chat.pending.iter().any(|(h, _)| h == &hash)
            {
                chat.pending.push_back((hash, None));
            }
        }
        self.download();
    }
    pub(super) fn photo_offer(&mut self, who: Id, hash: Hash) {
        let chat = &mut self.peers.get_mut(&who).unwrap().chat;
        if chat.allow(true) && chat.pending.len() < archive::COUNT + 5 && !self.archive.has(&hash) {
            // The signed image can finish downloading after the sender has renamed.
            chat.pending
                .push_front((hash, Some(self.room.members[&who].name.clone())));
            self.download();
        }
    }
    pub(super) fn serve_history(
        &mut self,
        who: Id,
        serial: u64,
        ids: Vec<Hash>,
        reply: oneshot::Sender<Option<Frame>>,
    ) {
        let Some(peer) = self.peers.get_mut(&who) else {
            return;
        };
        if peer.serial != serial || !peer.joined || !peer.chat.enabled {
            return;
        }
        if ids.first() == Some(&file_transfer::MARKER) {
            self.serve_file(who, &ids, reply);
            return;
        }
        let chat = &mut peer.chat;
        if self.archive.is_blocked(chat.key, chat.device)
            || (self.net.ticket.live_only() && (ids.len() != 1 || !chat.offered(ids[0])))
        {
            return;
        }
        if chat
            .window
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(60))
        {
            chat.sent = 0;
            chat.requests = 0;
            chat.window = Some(Instant::now());
        }
        if chat.requests + ids.len() > 1200 {
            return;
        }
        chat.requests += ids.len();
        let Ok(response) = self.archive.room_response(ids,&self.custom.view) else {
            return;
        };
        if chat.sent + response.size > 8 * archive::BUDGET {
            return;
        }
        chat.sent += response.size;
        let events = self.ui.events.clone();
        tokio::task::spawn_blocking(move || {
            if let Ok((packet, sent)) = response.encode_report() {
                if reply.send(Some(packet)).is_ok() && !sent.is_empty() {
                    let _ = events.try_send(Output::Receipt(Notice::History(sent)));
                    crate::wake_background();
                }
            } else {
                let _ = reply.send(None);
            }
        });
    }
    pub(super) fn download(&mut self) {
        let mut active = self.peers.values().filter(|p| p.chat.busy).count();
        for (&who, peer) in &mut self.peers {
            if active >= 2 {
                break;
            }
            let chat = &mut peer.chat;
            if chat.busy || !peer.joined || !chat.enabled {
                continue;
            }
            if chat
                .receive_window
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(60))
            {
                chat.receive_window = Some(Instant::now());
                chat.received = 0;
            }
            chat.pending.retain(|(hash, _)| !self.archive.has(hash));
            let Some(i) = chat.pending.iter().position(|(hash, name)| {
                (name.is_some() || chat.received < archive::BUDGET)
                    && !self.transfers.busy.contains(hash)
            }) else {
                continue;
            };
            let (hash, name) = chat.pending.remove(i).unwrap();
            chat.busy = true;
            active += 1;
            self.transfers.busy.insert(hash);
            let mut ids = vec![hash];
            if name.is_none() {
                chat.pending.retain(|(id, name)| {
                    if name.is_none()
                        && ids.len() < archive::PAGE
                        && self.transfers.busy.insert(*id)
                    {
                        ids.push(*id);
                        false
                    } else {
                        true
                    }
                });
            }
            let serial = peer.serial;
            let bus = self.net.bus.clone();
            let conn = peer.link.conn.clone();
            let history = peer.link.history.clone();
            let scope = self.archive.scope;
            let witness = peer.chat.key;
            let traffic = self.transfers.traffic.clone();
            tokio::spawn(async move {
                let rows = timeout(
                    Duration::from_secs(24),
                    fetch(&conn, &history, &ids, scope, witness, &traffic),
                )
                .await
                .ok()
                .and_then(Result::ok);
                let _ = bus
                    .send(Incoming::Fetched(who, serial, ids, name, rows))
                    .await;
            });
        }
    }
    pub(super) fn receive_history(
        &mut self,
        who: Id,
        serial: u64,
        ids: Vec<Hash>,
        name: Option<String>,
        rows: Option<archive::transfer::Rows>,
    ) {
        for hash in &ids {
            self.transfers.busy.remove(hash);
        }
        if let Some(peer) = self.peers.get_mut(&who)
            && peer.serial == serial
            && peer.joined
            && peer.chat.enabled
        {
            let chat = &mut peer.chat;
            chat.busy = false;
            if self.archive.is_blocked(chat.key, chat.device) {
                return;
            }
            let mut posts = Vec::new();
            let mut photo_failed = false;
            let mut retry = vec![];
            let rows = rows.unwrap_or_else(|| vec![None; ids.len()]);
            // Unserved suffixes exceed the page byte budget; retry separately.
            for id in ids[rows.len()..].iter().rev() {
                chat.pending.push_front((*id, None));
            }
            for (hash, row) in ids.into_iter().zip(rows) {
                if let Some(raw) = row {
                    let origin = if let Some(name) = &name {
                        Origin::Direct(chat.key, name, true)
                    } else {
                        chat.received += raw.len();
                        Origin::History
                    };
                    if let Ok(Some(post)) = self.archive.insert_checked(raw, origin,Some(&self.custom.view)) {
                        posts.push(post);
                    }
                } else if name.is_some() {
                    photo_failed = true;
                } else {
                    chat.received = archive::BUDGET;
                    retry.push(hash);
                }
            }
            if !retry.is_empty()
                && let Some(sync) = &mut chat.catchup
            {
                sync.retry(retry);
            }
            if photo_failed {
                self.chat_error("Stažení obrázku selhalo.");
            }
            for post in posts {
                self.show_post(post);
            }
        }
        self.download();
    }
}
async fn fetch(
    conn: &Connection,
    history: &content::History,
    expected: &[Hash],
    scope: Hash,
    witness: Hash,
    traffic: &std::sync::Mutex<archive::storage::Traffic>,
) -> Result<archive::transfer::Rows> {
    let started = Instant::now();
    let (mut tx, mut rx) = conn.open_bi().await?;
    let index = tx.id().index();
    tx.write_all(&history.request(index, expected)?).await?;
    tx.finish()?;
    let bytes = rx
        .read_to_end(archive::transfer::MAX_REPLY + content::TAG)
        .await?;
    let payload = history.read_reply(index, bytes)?;
    let ids = expected.to_vec();
    let rows =
        tokio::task::spawn_blocking(move || archive::transfer::open(scope, witness, &ids, payload))
            .await??;
    traffic.lock().unwrap().record(&rows, started.elapsed());
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offers_are_per_connection_and_superseded_by_edits() {
        let mut chat = Exchange::default();
        chat.publish([1; 32], [2; 32]);
        assert!(chat.offered([2; 32]));
        assert!(!Exchange::default().offered([2; 32]));
        chat.publish([1; 32], [3; 32]);
        assert!(!chat.offered([2; 32]));
        assert!(chat.offered([3; 32]));
    }
}
