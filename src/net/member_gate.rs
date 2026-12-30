//! Member rooms run this exchange on the authenticated transport before
//! the normal profile, archive, roster and moderation protocols.
use super::*;
use membership::{Action as Change, Book, Grant, Request, View};

const WAIT: Duration = Duration::from_secs(120);
const LEASE: Duration = Duration::from_secs(15);
pub(super) fn deadline(ticket: &Ticket, normal: u64) -> Duration {
    if ticket.anchor().is_some() {
        WAIT + Duration::from_secs(10)
    } else {
        Duration::from_secs(normal)
    }
}
type Answer = oneshot::Sender<Option<(Hash, Hash, Grant)>>;
pub(super) struct Check {
    endpoint: EndpointId,
    channel: Hash,
    proof: Vec<u8>,
    name: String,
    grant: Option<Grant>,
    answer: Answer,
}
#[derive(Serialize, Deserialize)]
struct Hello {
    proof: Vec<u8>,
    name: String,
}
#[derive(Serialize, Deserialize)]
enum Responder {
    Owner(Vec<u8>),
    Member(Hash),
    Update(String),
}
#[derive(Serialize, Deserialize)]
enum Reply {
    Denied,
    Accepted(Vec<u8>, Grant),
}
#[derive(Serialize, Deserialize)]
enum Message {
    Register(Grant),
    Renew {
        revision: Hash,
        profile: Hash,
        device: Hash,
        channel: Hash,
        expires: u64,
    },
    Queue(Vec<Request>),
    Recommend(Hash, Hash),
    Removed,
}
fn send(link: &Link<Wire>, m: &Message) {
    if let Ok(bytes) = postcard::to_allocvec(m)
        && bytes.len() < CONTROL_MAX - 16
    {
        link.control_with(Wire::Roster(vec![]), Some(Extension::Membership(bytes)));
    }
}
fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    let (msg, rest) = postcard::take_from_bytes(bytes)?;
    ensure!(rest.is_empty());
    Ok(msg)
}
pub(super) struct Verified {
    pub profile: Hash,
    pub device: Hash,
    pub generation: u64,
}
impl Network {
    pub(super) async fn membership_handshake(
        &self,
        conn: &Connection,
        outgoing: bool,
        channel: Hash,
        reader: &mut RecvStream,
        writer: &mut SendStream,
        tx: &mut content::Ordered,
        rx: &mut content::Ordered,
    ) -> Result<(Verified, Grant)> {
        let endpoint = conn.remote_id();
        // Discovery contacts only know the public invitation. Authenticate the
        // responder on this transport before revealing a name or identifiers.
        let challenge = postcard::to_allocvec(&(b"BitWave/admission/1", channel))?;
        let owner = if outgoing {
            // A bidirectional QUIC stream only becomes visible to accept_bi
            // once its opener writes. The preamble carries no identity.
            let hello = if self.council.is_some() {
                [b"MBR4".as_slice(), self.ticket.code()?.as_bytes()].concat()
            } else if self.ticket.era().is_some() {
                [b"MBR2".as_slice(), self.ticket.code()?.as_bytes()].concat()
            } else {
                b"MBR1".to_vec()
            };
            tx.write(writer, hello, succession::MAX_CODE + 128).await?;
            let bytes = timeout(
                Duration::from_secs(6),
                rx.read(reader, succession::MAX_CODE + 128),
            )
            .await??;
            match decode(&bytes)? {
                Responder::Owner(sig) => {
                    let (_, _, issuer) = self.ticket.ruler().context("Chybí klíč vlastníka.")?;
                    iroh::EndpointId::from_bytes(&issuer)?.verify(
                        &challenge,
                        &iroh::Signature::from_bytes(sig.as_slice().try_into()?),
                    )?;
                    true
                }
                Responder::Update(code) => {
                    self.bus.send(Incoming::Authority(code)).await?;
                    bail!("Ověřuji změnu správy.");
                }
                Responder::Member(tag) => {
                    let key = (*self.member_key.borrow()).context("Nejprve ověř vlastníka.")?;
                    continuity::verify(&key, &challenge, &tag)?;
                    false
                }
            }
        } else {
            let msg = timeout(
                Duration::from_secs(6),
                rx.read(reader, succession::MAX_CODE + 128),
            )
            .await??;
            ensure!(
                self.council.is_some() == msg.starts_with(b"MBR4"),
                "Distribuovaná ochrana vyžaduje aktuální protokol."
            );
            let era = if let Some(code) = msg
                .strip_prefix(b"MBR2")
                .or_else(|| msg.strip_prefix(b"MBR4"))
            {
                let code = std::str::from_utf8(code)?;
                let peer = parse_ticket(code)?;
                ensure!(
                    peer.0 == self.ticket.0
                        && peer.era().is_some()
                        && peer.witnesses().is_some() == self.council.is_some()
                );
                if peer.era() != self.ticket.era() {
                    self.bus.send(Incoming::Authority(code.into())).await?;
                }
                peer.era()
            } else {
                ensure!(msg == b"MBR1");
                None
            };
            if era != self.ticket.era() {
                if self.ticket.era().is_some() {
                    tx.write(
                        writer,
                        postcard::to_allocvec(&Responder::Update(self.ticket.code()?))?,
                        succession::MAX_CODE + 128,
                    )
                    .await?;
                    writer.finish()?;
                    let _ = writer.stopped().await;
                }
                bail!("Jiná generace správy.");
            }
            let proof = if let Some(key) = &self.issuer {
                Responder::Owner(key.sign(&challenge).to_bytes().to_vec())
            } else {
                let key = (*self.member_key.borrow()).context("Členství není aktivní.")?;
                Responder::Member(continuity::tag(&key, &challenge))
            };
            tx.write(writer, postcard::to_allocvec(&proof)?, 256)
                .await?;
            false
        };
        let local = self.chat_key.bind(self.ep.id(), channel)?;
        let (proof, name, grant) = if outgoing {
            let hello = Hello {
                proof: local.clone(),
                name: self.name.borrow().clone(),
            };
            tx.write(writer, postcard::to_allocvec(&hello)?, 8192)
                .await?;
            match decode(&rx.read(reader, CONTROL_MAX).await?)? {
                Reply::Denied => {
                    if owner {
                        let _ = self.bus.try_send(Incoming::Denied);
                    }
                    bail!("Žádost nebyla přijata.");
                }
                Reply::Accepted(proof, g) => (proof, String::new(), Some(g)),
            }
        } else {
            let h: Hello = decode(&timeout(Duration::from_secs(6), rx.read(reader, 8192)).await??)?;
            ensure!(valid_name(&h.name));
            (h.proof, h.name, None)
        };
        let (answer, result) = oneshot::channel();
        self.bus
            .send(Incoming::Check(Box::new(Check {
                endpoint,
                channel,
                proof,
                name,
                grant,
                answer,
            })))
            .await?;
        let answer = tokio::select! {
            _ = conn.closed() => bail!("Žadatel se odpojil."),
            answer = result => answer?,
        };
        let Some((profile, device, g)) = answer else {
            if !outgoing {
                tx.write(writer, postcard::to_allocvec(&Reply::Denied)?, CONTROL_MAX)
                    .await?;
                writer.finish()?;
                let _ = writer.stopped().await;
            }
            bail!("Přístup odepřen.");
        };
        if !outgoing {
            tx.write(
                writer,
                postcard::to_allocvec(&Reply::Accepted(local, g.clone()))?,
                CONTROL_MAX,
            )
            .await?;
        }
        Ok((
            Verified {
                profile,
                device,
                generation: g.state.generation,
            },
            g,
        ))
    }
}
struct Waiting {
    request: Request,
    at: Instant,
    answer: Answer,
}
#[derive(Default)]
pub(super) struct Gate {
    pub book: Option<Book>,
    queue: BTreeMap<Hash, Waiting>,
    suggestions: Vec<Request>,
    denied: BTreeMap<(Hash, Hash), Instant>,
    latest: Option<Instant>,
    renewed: Option<Instant>,
    dirty: bool,
    owner_addr: Option<EndpointAddr>,
    retry: Option<Instant>,
    rate: room_settings::Rate,
}
impl Gate {
    pub(super) fn new(book: Option<Book>) -> Self {
        Self {
            book,
            ..Default::default()
        }
    }
}
impl Mesh {
    pub(super) fn update_member_key(&self) {
        if let Some(b) = &self.membership.book
            && self.published.is_some()
        {
            self.net
                .member_key
                .send_replace(b.grant.as_ref().map(|g| g.key));
        }
    }
    fn owner_device(&self) -> bool {
        self.membership
            .book
            .as_ref()
            .is_some_and(|b| b.owner == self.archive.public())
    }
    pub(super) fn member_allowed(&self, profile: Hash, device: Hash) -> bool {
        self.membership.book.as_ref().is_none_or(|b| {
            b.grant.as_ref().is_some_and(|g| {
                g.state.allows(profile, device)
                    && g.state.allows(self.archive.public(), self.archive.device())
                    && (!b.maximum || self.owner_device() || profile == b.owner || self.has_lease())
            })
        })
    }
    fn has_lease(&self) -> bool {
        self.membership.latest.is_some_and(|t| t > Instant::now())
    }
    pub(super) fn current_link(&self, auth: Option<&Verified>, author: Hash, device: Hash) -> bool {
        match (&self.membership.book, auth) {
            (None, None) => true,
            (Some(b), Some(v)) => {
                v.profile == author
                    && v.device == device
                    && self.member_allowed(author, device)
                    && b.grant
                        .as_ref()
                        .is_some_and(|g| g.state.generation == v.generation)
            }
            _ => false,
        }
    }
    pub(super) fn member_result(&self, result: Result<bool>) -> Result<bool> {
        match result {
            Err(e) if e.is::<membership::StopAccess>() => {
                for p in self.peers.values() {
                    p.link.conn.close(35u32.into(), b"membership unavailable");
                }
                Err(e)
            }
            Err(_) => Ok(false),
            ok => ok,
        }
    }
    pub(super) fn check_member(&mut self, c: Check) -> Result<()> {
        let Check {
            endpoint,
            channel,
            proof,
            name,
            grant,
            answer,
        } = c;
        let (profile, device) = self.archive.check_binding(endpoint, channel, &proof)?;
        let me = self.archive.public();
        let local = self.archive.device();
        let Some(book) = self.membership.book.as_ref() else {
            return Ok(());
        };
        if self.published.is_none() && (grant.is_none() || profile != book.owner) {
            return Ok(());
        }
        if self.custom.view.blocked(profile, md::BAN | md::KICK)
            || self.archive.is_blocked(profile, device)
        {
            let _ = answer.send(None);
            return Ok(());
        }
        if let Some(g) = grant {
            // A newcomer can only bootstrap from the invitation's pinned owner.
            if profile != book.owner {
                ensure!(self.published.is_some() && self.member_allowed(profile, device));
            }
            ensure!(g.state.allows(profile, device));
            let old = book.grant.as_ref().map(|g| g.state.generation);
            let changed =
                self.membership
                    .book
                    .as_mut()
                    .unwrap()
                    .install(&self.net.ticket, g, me, local)?;
            if changed {
                self.new_register(old)?;
            } else if self.net.council.is_some() {
                let grant = self.membership.book.as_ref().unwrap().current()?;
                if self.custom.reconcile(&self.net.ticket, grant)? {
                    self.enforce_moderation();
                }
            }
        } else if me == book.owner && !book.current()?.state.allows(profile, device) {
            if profile == me
                || book.current()?.state.revoked(profile)
                || self.membership.queue.len() >= 24
                || self.membership.denied.contains_key(&(profile, device))
                || !self.membership.rate.allow()
            {
                let _ = answer.send(None);
                return Ok(());
            }
            if self.membership.queue.values().any(|q| {
                q.request.profile == profile && q.request.device == device && !q.answer.is_closed()
            }) {
                return Ok(());
            }
            let request = Request {
                id: rand::random(),
                profile,
                device,
                name,
                recommendation: None,
            };
            self.membership.queue.insert(
                request.id,
                Waiting {
                    request,
                    answer,
                    at: Instant::now(),
                },
            );
            self.report(Event::Notice(
                "Nová žádost o vstup · Nastavení místnosti → Členství a zařízení".into(),
            ));
            self.queue_changed();
            return Ok(());
        }
        if self.member_allowed(profile, device) {
            let g = self.membership.book.as_ref().unwrap().current()?.clone();
            let _ = answer.send(Some((profile, device, g)));
        } else {
            let _ = answer.send(None);
        }
        Ok(())
    }
    fn can_recommend(&self, key: Hash) -> bool {
        self.custom.view.privileges(key) & md::RECOMMEND != 0
            && !self.custom.view.blocked(key, md::BAN | md::KICK)
    }
    pub(super) fn queue_changed(&mut self) {
        if self.membership.book.is_none() {
            return;
        }
        self.membership.dirty = true;
        if self.owner_device() {
            let book = self.membership.book.as_ref().and_then(|b| b.grant.as_ref());
            for waiting in self.membership.queue.values_mut() {
                waiting.request.recommendation = waiting.request.recommendation.filter(|key| {
                    self.custom.view.privileges(*key) & md::RECOMMEND != 0
                        && !self.custom.view.blocked(*key, md::BAN | md::KICK)
                        && book.is_some_and(|g| {
                            g.state
                                .entries
                                .get(key)
                                .is_some_and(|m| !m.revoked && !m.devices.is_empty())
                        })
                });
            }
            let q = Message::Queue(
                self.membership
                    .queue
                    .values()
                    .map(|v| v.request.clone())
                    .collect(),
            );
            for p in self
                .peers
                .values()
                .filter(|p| p.joined && self.can_recommend(p.chat.key))
            {
                send(&p.link, &q);
            }
        } else if !self.can_recommend(self.archive.public()) {
            self.membership.suggestions.clear();
        }
        self.member_view();
    }
    fn member_view(&mut self) {
        if self.published.is_none() {
            return;
        }
        let Some(b) = &self.membership.book else {
            return;
        };
        let Ok(g) = b.current() else { return };
        let requests = if self.owner_device() {
            self.membership
                .queue
                .values()
                .map(|q| q.request.clone())
                .collect()
        } else if self.can_recommend(self.archive.public()) {
            self.membership.suggestions.clone()
        } else {
            vec![]
        };
        let view = View {
            council: self.net.council.as_ref().map(witnesses::Guard::info),
            decisions: self
                .net
                .council
                .as_ref()
                .map(witnesses::Guard::recent)
                .unwrap_or_default(),
            scope: g.state.scope,
            base: g.id(),
            owner: b.owner,
            maximum: b.maximum,
            revision: g.state.revision,
            generation: g.state.generation,
            members: g.state.entries.clone(),
            requests,
        };
        self.membership.dirty = self
            .ui
            .events
            .try_send(Output::Membership(Arc::new(view)))
            .is_err();
        crate::wake_background();
    }
    pub(super) fn member_command(&mut self, cmd: membership::Command) -> Result<()> {
        ensure!(
            !self.ui.media.borrow().locked && self.archive.writable(),
            "Správa členství není dostupná."
        );
        let b = self.membership.book.as_ref().context("Chybí registr.")?;
        let current = b.current()?;
        ensure!(
            cmd.base == current.id() && cmd.scope == current.state.scope,
            "Členství se změnilo. Otevři akci znovu."
        );
        let old = current.state.generation;
        if let Change::Recommend(id) = cmd.action {
            ensure!(
                self.can_recommend(self.archive.public())
                    && self
                        .membership
                        .suggestions
                        .iter()
                        .any(|q| q.id == id && q.profile == cmd.profile)
            );
            let owner = self
                .peers
                .values()
                .find(|p| p.joined && p.chat.key == b.owner)
                .context("Vlastník není online.")?;
            send(&owner.link, &Message::Recommend(cmd.base, id));
            return Ok(());
        }
        ensure!(self.owner_device(), "Členství mění jen vlastník.");
        if let Change::Deny(id) = cmd.action {
            ensure!(
                self.membership
                    .queue
                    .get(&id)
                    .is_some_and(|q| q.request.profile == cmd.profile)
            );
            let q = self.membership.queue.remove(&id).unwrap();
            self.membership
                .denied
                .insert((cmd.profile, q.request.device), Instant::now());
            let _ = q.answer.send(None);
            self.queue_changed();
            return Ok(());
        }
        if let Change::Approve { request, device } = cmd.action {
            let q = self
                .membership
                .queue
                .get(&request)
                .context("Žádost již není aktivní.")?;
            ensure!(
                q.at.elapsed() < WAIT
                    && !q.answer.is_closed()
                    && q.request.device == device
                    && q.request.profile == cmd.profile,
                "Žádost již není aktivní."
            );
            ensure!(
                !self.custom.view.blocked(cmd.profile, md::BAN | md::KICK)
                    && !self.archive.is_blocked(cmd.profile, device),
                "Člen má zakázaný přístup."
            );
        }
        if cmd.action == Change::Revoke
            && current
                .state
                .entries
                .get(&cmd.profile)
                .is_some_and(|m| !m.revoked)
            && cmd.profile != b.owner
            && let Some(mut policy) = self.custom.view.policy().cloned()
            && policy.members.remove(&cmd.profile).is_some()
        {
            let edit = self
                .custom
                .view
                .edit(self.archive.public(), custom::Value::Policy(policy));
            let changed = self
                .custom
                .edit(&self.net.ticket, self.archive.custom_signer(), edit)?;
            self.enforce_moderation();
            for record in changed {
                self.send_custom(&record, None, None);
            }
            self.flush_custom();
        }
        let book = self.membership.book.as_mut().unwrap();
        if let Err(e) = book.edit(&self.net.ticket, &self.archive, &cmd) {
            if e.is::<membership::StopAccess>()
                && let Some(q) = &self.net.council
            {
                q.stop();
            }
            return Err(e);
        }
        let answer = if let Change::Approve { request, device } = cmd.action {
            self.membership
                .queue
                .remove(&request)
                .map(|q| (q.answer, device))
        } else {
            None
        };
        if cmd.action == Change::Revoke {
            self.membership
                .queue
                .retain(|_, q| q.request.profile != cmd.profile);
        }
        self.new_register(Some(old))?;
        if let Some((tx, device)) = answer {
            let grant = self.membership.book.as_ref().unwrap().current()?.clone();
            let _ = tx.send(Some((cmd.profile, device, grant)));
        }
        self.queue_changed();
        Ok(())
    }
    fn new_register(&mut self, old: Option<u64>) -> Result<()> {
        let result = self.install_register(old);
        if result.is_err()
            && let Some(q) = &self.net.council
        {
            q.stop();
            for p in self.peers.values() {
                p.link.conn.close(35u32.into(), b"register changed");
            }
            self.admission.pending.clear();
        }
        result
    }
    fn install_register(&mut self, old: Option<u64>) -> Result<()> {
        let g = self.membership.book.as_ref().unwrap().current()?.clone();
        if self.custom.reconcile(&self.net.ticket, &g)? {
            self.enforce_moderation();
        }
        self.update_member_key();
        let rotate = old.is_some_and(|v| v != g.state.generation);
        self.membership.renewed = None;
        self.member_view();
        let update = Message::Register(g.clone());
        let mut reset = vec![];
        for (&who, peer) in &self.peers {
            let allowed = g.state.allows(peer.chat.key, peer.chat.device);
            if allowed && peer.joined {
                send(&peer.link, &update);
            }
            if rotate || !allowed {
                reset.push((who, allowed));
            }
        }
        if rotate {
            self.admission.pending.clear();
            self.dialing.clear();
        }
        for (who, allowed) in reset {
            if let Some(peer) = self.peers.remove(&who) {
                if !allowed {
                    send(&peer.link, &Message::Removed);
                }
                let address = peer.address.clone();
                let conn = peer.link.conn.clone();
                self.lost(who)?;
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(350)).await;
                    conn.close(35u32.into(), b"membership changed");
                    drop(peer);
                });
                if allowed && self.owner_device() {
                    self.learn(vec![address]);
                }
            }
        }
        if rotate {
            self.report(Event::Notice(
                "Členství bylo aktualizováno. Místní klíč byl změněn, spojení se obnovují.".into(),
            ));
        }
        Ok(())
    }
    pub(super) fn member_joined(&mut self, who: Id) {
        let Some(book) = &self.membership.book else {
            return;
        };
        let peer = &self.peers[&who];
        if peer.chat.key == book.owner {
            self.membership.owner_addr = Some(peer.address.clone());
            self.membership.latest = Some(Instant::now() + LEASE);
        }
        if self.owner_device() {
            if let Ok(g) = book.current() {
                send(&peer.link, &Message::Register(g.clone()));
            }
            self.membership.renewed = None;
        }
        self.queue_changed();
    }
    pub(super) fn member_message(&mut self, who: Id, bytes: &[u8]) -> Result<()> {
        let Some(b) = &self.membership.book else {
            return Ok(());
        };
        let Some(p) = self.peers.get_mut(&who) else {
            return Ok(());
        };
        if !p.joined || (p.chat.key != b.owner && !p.membership_rate.allow()) {
            return Ok(());
        }
        let source = p.chat.key;
        let Ok(msg) = decode::<Message>(bytes) else {
            return Ok(());
        };
        match msg {
            Message::Register(g) => {
                let old = b.current()?;
                if self.owner_device() || g.state.revision <= old.state.revision {
                    return Ok(());
                }
                let generation = old.state.generation;
                let result = self.membership.book.as_mut().unwrap().install(
                    &self.net.ticket,
                    g,
                    self.archive.public(),
                    self.archive.device(),
                );
                if self.member_result(result)? {
                    self.new_register(Some(generation))?;
                }
            }
            Message::Removed if source == b.owner => {
                bail!("Vlastník odebral přístup tomuto zařízení.")
            }
            Message::Queue(q)
                if source == b.owner
                    && q.len() <= 24
                    && self.can_recommend(self.archive.public()) =>
            {
                self.membership.suggestions = q;
                self.member_view();
            }
            Message::Recommend(base, id)
                if self.owner_device()
                    && self.can_recommend(source)
                    && base == b.current()?.id() =>
            {
                if let Some(q) = self.membership.queue.get_mut(&id) {
                    q.request.recommendation = Some(source);
                    self.queue_changed();
                }
            }
            Message::Renew {
                revision,
                profile,
                device,
                channel,
                expires,
            } if source == b.owner && b.maximum => {
                let now = archive::now();
                if revision == b.current()?.id()
                    && profile == self.archive.public()
                    && device == self.archive.device()
                    && channel == self.peers[&who].channel
                    && expires > now
                    && expires <= now + LEASE.as_millis() as u64 + 2000
                {
                    self.membership.latest =
                        Some(Instant::now() + Duration::from_millis(expires - now).min(LEASE));
                }
            }
            _ => {}
        }
        Ok(())
    }
    pub(super) fn check_member_expiry(&self) -> Result<Option<Instant>> {
        let expiry = match self
            .net
            .council
            .as_ref()
            .map(witnesses::Guard::check)
            .transpose()
        {
            Ok(v) => v.map(Instant::from_std),
            Err(e) => {
                for p in self.peers.values() {
                    p.link.conn.close(35u32.into(), b"quorum expired");
                }
                return Err(e);
            }
        };
        if self.published.is_none()
            || !self
                .membership
                .book
                .as_ref()
                .is_some_and(|b| b.maximum && b.owner != self.archive.public())
        {
            return Ok(expiry);
        }
        if self.has_lease() {
            return Ok(self.membership.latest.into_iter().chain(expiry).min());
        }
        for p in self.peers.values() {
            p.link.conn.close(35u32.into(), b"access expired");
        }
        bail!("Vypršelo potvrzení vlastníka. Přenosy byly ukončeny.")
    }
    pub(super) fn member_tick(&mut self) -> Result<()> {
        if self.net.council.is_some() && self.published.is_some() {
            if let Some(b) = &self.membership.book
                && self.custom.reconcile(&self.net.ticket, b.current()?)?
            {
                self.enforce_moderation();
                self.flush_custom();
            }
            self.member_view();
        }
        let Some(b) = &self.membership.book else {
            return Ok(());
        };
        let now = Instant::now();
        if self.owner_device() {
            if b.maximum
                && self
                    .membership
                    .renewed
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(4))
            {
                let revision = b.current()?.id();
                for p in self.peers.values().filter(|p| p.joined) {
                    send(
                        &p.link,
                        &Message::Renew {
                            revision,
                            profile: p.chat.key,
                            device: p.chat.device,
                            channel: p.channel,
                            expires: archive::now() + LEASE.as_millis() as u64,
                        },
                    );
                }
                self.membership.renewed = Some(now);
            }
            let n = self.membership.queue.len();
            self.membership
                .queue
                .retain(|_, q| q.at.elapsed() < WAIT && !q.answer.is_closed());
            self.membership
                .denied
                .retain(|_, t| t.elapsed() < Duration::from_secs(60));
            if n != self.membership.queue.len() {
                self.queue_changed();
            }
        } else if self.published.is_some() {
            if let Some(addr) = self.membership.owner_addr.clone()
                && !self.peers.contains_key(&id(addr.id))
                && self
                    .membership
                    .retry
                    .is_none_or(|t| t.elapsed() > Duration::from_secs(3))
            {
                self.membership.retry = Some(now);
                self.learn(vec![addr]);
            }
        }
        if self.membership.dirty {
            self.member_view();
        }
        Ok(())
    }
}
