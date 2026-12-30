use super::{distribution::Distribution, *};
use crate::audio::opus;
use iroh::EndpointId;
use std::collections::BTreeSet;
use tokio::time::Instant;
#[path = "confirmations.rs"]
mod confirmations;
#[path = "file_transfer.rs"]
mod file_transfer;
#[path = "nickname.rs"]
mod nickname;
#[path = "reconnect.rs"]
mod reconnect;
#[path = "recording.rs"]
mod recording;
#[path = "relay.rs"]
mod relay;
#[path = "room_settings.rs"]
mod room_settings;
#[path = "moderation_gate.rs"]
mod moderation_gate;
#[path = "member_gate.rs"]
mod member_gate;
use custom::moderation as md;
#[path = "sync_chat.rs"]
mod sync_chat;
use super::archive::{Archive, Hash};
use crate::video::negotiation::{Caps, Offer};
use sync_chat::{Exchange, Transfers};
#[path = "video_control.rs"]
mod video_control;
use video_control::VideoControl;

// Tagging the existing four-byte prefix leaves voice and relay datagram
// lengths unchanged. Never use a datagram field as the caller identity.
fn voice_tag(who: Id, seq: u16) -> Id {
    who ^ 0x8000_0000 ^ u32::from(seq)
}
fn voice_sequence(who: Id, tag: Id) -> Option<u16> {
    let delta = who ^ tag;
    (delta >> 16 == 0x8000).then_some(delta as u16)
}

fn id(device: EndpointId) -> Id {
    Id::from_be_bytes(device.as_bytes()[..4].try_into().unwrap())
}

#[derive(Serialize, Deserialize)]
struct Profile {
    address: EndpointAddr,
    name: String,
    av1: bool,
    proof: [u8; 32],
}

#[derive(Clone, Serialize, Deserialize)]
enum Wire {
    Joined(Option<(u64, bool)>),
    Roster(Vec<EndpointAddr>),
    Call(bool, bool),
    Request(u64, Vec<Id>),
    Grant(u64),
    Busy(u64),
    Live(u64, bool),
    Release(u64),
    Refused(String),
    Probe(u64, u64, Offer),
    Support(u64, u64, Caps),
    Keyframe(u64),
    History(Vec<Hash>),
    Signed(Vec<u8>),
    Photo(Hash),
    Reaction(Vec<u8>),
    Heads(Vec<Hash>),
    Need(Vec<Hash>),
    Nodes(archive::dag::Batch),
    GroupNeed(Vec<Hash>),
    Groups(Vec<archive::dag::groups::Certificate>),
    Frontier(Vec<Hash>, u64),
    Pull(u64, u64, Hash),
    Slice(u64, u64, archive::dag::Batch, bool),
    Browse(u64, archive::Cursor, bool),
    Locate(u64, Hash),
    Offers(u64, Vec<(archive::Cursor, Hash, u32)>, bool),
    ReserveName(u64, String),
    NameVote(u64, bool),
    FinishName(u64, bool),
    Retired(Box<epoch::Seal>),
}
#[path = "quality.rs"]
mod quality;
struct Peer {
    channel:Hash,
    membership_rate:room_settings::Rate,
    moderated: bool,
    admitted_version: Hash,
    moderation_rate: room_settings::Rate,
    last_repair: Option<Instant>,
    opus: bool,
    timed_media: bool,
    recording_ready: bool,
    last_clock: Option<Instant>,
    last_seen: Instant,
    quality: quality::LinkQuality,
    next_direct: Instant,
    hybrid_report: Option<(Instant, Vec<EndpointId>)>,
    nick: nickname::PeerName,
    custom: room_settings::Rate,
    receipt_rate: Option<(Instant, usize)>,
    social_in: social::Rate,
    social_out: social::Rate,
    volunteer: bool,
    relayed: bool,
    link: Link<Wire>,
    address: EndpointAddr,
    serial: u64,
    preferred: bool,
    neighbors: BTreeSet<Id>,
    joined: bool,
    chat: Exchange,
}
struct Arrival {
    membership: Option<member_gate::Verified>,
    binding: Vec<u8>,
    channel: Hash,
    volunteer: bool,
    relayed: bool,
    profile: Profile,
    link: Link<Wire>,
    serial: u64,
    preferred: bool,
}
enum Incoming {
    Check(Box<member_gate::Check>),
    Authority(String),
    Denied,
    FileReady(Box<file_transfer::Ready>),
    FilePeers(
        Hash,
        Arc<crate::files::Meta>,
        oneshot::Sender<Result<Vec<file_transfer::Remote>>>,
    ),
    Browsed(archive::Direction, Vec<(Id, u64, Frame)>, bool, bool),
    EncoderCaps(u64, u64, Caps),
    Found(Vec<EndpointAddr>),
    Ready(Box<Arrival>),
    Failed(EndpointAddr),
    Packet(Id, u64, Packet),
    Left(Id, u64),
    ReadPost(Id, u64, Vec<Hash>, oneshot::Sender<Option<Frame>>),
    Fetched(
        Id,
        u64,
        Vec<Hash>,
        Option<String>,
        Option<archive::transfer::Rows>,
    ),
}
enum Packet {
    Control(Wire, ControlExtra),
    Audio(Id, Vec<u8>),
    Video(Id, Frame),
}
#[derive(Clone)]
struct Network {
    council: Option<witnesses::Guard>,
    media: watch::Receiver<MediaIntent>,
    fence: Option<epoch::Fence>,
    chat_key: archive::Credentials,
    issuer: Option<iroh::SecretKey>,
    member_key: watch::Sender<Option<Key>>,
    ep: Endpoint,
    ticket: Arc<Ticket>,
    name: watch::Sender<String>,
    bus: mpsc::Sender<Incoming>,
    directory: dht::Directory,
    tcp: Option<String>,
    seeds: bootstrap::Seeds,
    tcp_routes: Arc<std::sync::Mutex<BTreeMap<Id, (usize, u32)>>>,
    inner: Option<Endpoint>,
    traffic: mpsc::Sender<relay::Traffic>,
}

fn binding(from: EndpointId, to: EndpointId, live_only: bool) -> Vec<u8> {
    let protocol = if live_only {
        b"WaveRoom/live-only/1".as_slice()
    } else {
        ALPN
    };
    [protocol, from.as_bytes(), to.as_bytes()].concat()
}
impl Network {
    async fn handshake(&self, conn: Connection, outgoing: bool, relayed: bool) -> Result<()> {
        if let Some(q) = &self.council {
            q.check()?;
        }
        let local = self.ep.id();
        let remote = conn.remote_id();
        let who = id(remote);
        ensure!(who != id(local));
        let (mut writer, mut reader) = if outgoing {
            conn.open_bi().await?
        } else {
            conn.accept_bi().await?
        };
        let (mut send, mut receive_keys) = content::session_with_key(
            &conn, &self.ticket, outgoing, &self.ticket.0, self.council.as_ref(),
        )?;
        let local_profile = Profile {
            address: self.directory.address(&self.ep),
            name: self.name.borrow().clone(),
            av1: crate::av1::available(),
            proof: continuity::tag(
                &self.ticket.0,
                &binding(local, remote, self.ticket.live_only()),
            ),
        };
        let mut channel = [0u8; 32];
        conn.export_keying_material(
            &mut channel,
            b"EXPORTER-BitWave-hybrid-bind-v1",
            &archive::scope(&self.ticket),
        )
        .map_err(|_| anyhow::anyhow!("Chyba vazby identity."))?;
        let membership = if self.ticket.anchor().is_some() {
            let (verified, grant) = self.membership_handshake(
                &conn, outgoing, channel, &mut reader, &mut writer,
                &mut send.control, &mut receive_keys.control,
            ).await?;
            if let Some(q) = &self.council {
                q.check()?;
            }
            (send, receive_keys) = content::session_with_key(
                &conn, &self.ticket, outgoing, &grant.key, self.council.as_ref(),
            )?;
            Some(verified)
        } else {
            None
        };
        let hello =
            postcard::to_allocvec(&(local_profile, *b"AV18", self.chat_key.bind(local, channel)?))?;
        send.control.write(&mut writer, hello, CONTROL_MAX).await?;
        let bytes = receive_keys.control.read(&mut reader, CONTROL_MAX).await?;
        let ((profile, codec, identity), tail) =
            postcard::take_from_bytes::<(Profile, [u8; 4], Vec<u8>)>(&bytes)?;
        ensure!(tail.is_empty() && codec == *b"AV18");
        continuity::verify(
            &self.ticket.0,
            &binding(remote, local, self.ticket.live_only()),
            &profile.proof,
        )?;
        ensure!(profile.address.id == remote && valid_name(&profile.name));
        ensure!(!self.ticket.direct() || profile.address.relay_urls().next().is_none());
        if let Some(f) = &self.fence {
            f.exchange(
                &mut send.control,
                &mut writer,
                &mut receive_keys.control,
                &mut reader,
            )
            .await?;
        }
        let serial = rand::random();
        let arrival = Arrival {
            membership,
            binding: identity,
            channel,
            volunteer: conn.alpn() == volunteer::TUNNEL,
            relayed,
            profile,
            serial,
            preferred: outgoing == (local < remote),
            link: link(conn.clone(), writer, send, self.media.clone()),
        };
        let bus = self.bus.clone();
        let outer = (!relayed && self.inner.is_some()).then(|| self.traffic.clone());
        let scope = archive::scope(&self.ticket);
        bus.send(Incoming::Ready(Box::new(arrival)))
            .await
            .map_err(|_| anyhow::anyhow!("Odpojeno"))?;
        tokio::spawn(async move {
            let post = |p| {
                bus.try_send(Incoming::Packet(who, serial, p))
                    .map_err(|_| anyhow::anyhow!("Přetížení"))
            };
            let history = receive_keys.history.clone();
            let traffic = receive(
                &conn,
                reader,
                receive_keys,
                |m: Wire, supports| async move {
                    let msg = if matches!(m, Wire::Nodes(_) | Wire::Slice(..)) {
                        tokio::task::spawn_blocking(move || -> Result<Wire> {
                            if let Wire::Nodes(ref b) | Wire::Slice(_, _, ref b, _) = m {
                                b.preverify(scope)?;
                            }
                            Ok(m)
                        })
                        .await??
                    } else {
                        m
                    };
                    post(Packet::Control(msg, supports))
                },
                |tag, p| {
                    let _ = post(Packet::Audio(tag, p));
                },
                |data| {
                    if let Some(tx) = &outer
                        && data.len() <= 1016
                    {
                        let _ = tx.try_send(relay::Traffic::Outer(who, serial, data.to_vec()));
                    }
                },
                |source, f| {
                    let _ = post(Packet::Video(source, f));
                },
            );
            let transfers = crate::updates::serve(&conn, &history, |ids, tx| {
                let _ = bus.try_send(Incoming::ReadPost(who, serial, ids, tx));
            });
            tokio::select! {
                result=traffic=>if result.is_err(){conn.close(35u32.into(),b"invalid content stream");},
                _=transfers=>{}
            }
            let _ = bus.send(Incoming::Left(who, serial)).await;
        });
        Ok(())
    }
    fn dial(&self, addr: EndpointAddr) {
        let net = self.clone();
        tokio::spawn(async move {
            let target = addr.clone();
            net.directory.punch_peer(&addr);
            let result = timeout(member_gate::deadline(&net.ticket,12), async {
                let conn = net.ep.connect(addr, ALPN).await?;
                net.handshake(conn, true, false).await
            })
            .await;
            if !matches!(result, Ok(Ok(()))) {
                let _ = net.bus.send(Incoming::Failed(target)).await;
            }
        });
    }
}
struct Proposal {
    token: u64,
    sound: bool,
    recording_allowed: bool,
    grants: BTreeSet<Id>,
    deadline: Instant,
}

struct Mesh {
    net: Network,
    ui: Ui,
    room: Room,
    archive: Archive,
    custom: custom::Store,
    admission: moderation_gate::Admission,
    membership:member_gate::Gate,
    transfers: Transfers,
    swarm: file_transfer::Swarm,
    me: Id,
    peers: BTreeMap<Id, Peer>,
    recovery: reconnect::Recovery,
    dialing: BTreeSet<Id>,
    failed_contacts: BTreeMap<EndpointId, Instant>,
    expected: BTreeMap<Id, EndpointAddr>,
    hints: BTreeMap<Id, (EndpointAddr, Instant)>,
    published: Option<watch::Sender<continuity::Roster>>,
    advert: Option<nearby::Advert>,
    sent_names: Option<archive::names::Names>,
    state_pending: bool,
    rename: Option<nickname::Request>,
    proposal: Option<Proposal>,
    vote: Option<(Id, u64)>,
    pending: BTreeMap<Id, u64>,
    distribution: Distribution,
    video_control: VideoControl,
    voice_seq: u16,
    sound_seq: u16,
    audio_encoders: opus::Senders,
    hub: Option<relay::Hub>,
    #[cfg(test)]
    blocked: BTreeSet<Id>,
}

impl Mesh {
    fn report(&self, e: Event) {
        self.try_report(e);
    }
    fn try_report(&self, e: Event) -> bool {
        // Update the decoder independently of the bounded UI event channel.
        // This covers release, peer loss and a restart by the same sender.
        if let Event::State(room) = &e {
            self.ui.mixer.ambient.sharing(room.sharing.is_some());
            let stream = room
                .sharing
                .filter(|id| *id != self.me)
                .map(|id| (id, self.distribution.stream));
            self.ui.video.set_stream(stream);
        }
        let sent = self.ui.events.try_send(Output::Report(e)).is_ok();
        crate::wake_background();
        sent
    }
    fn tell(&self, to: Id, msg: Wire) {
        if let Some(peer) = self.peers.get(&to) {
            peer.link.control(msg);
        }
    }
    fn all(&self, msg: Wire) {
        for peer in self.peers.values() {
            peer.link.control(msg.clone());
        }
    }
    // Remote reports are advisory only. Count both ends of a
    // pair in the current roster. A replacement connection starts empty.
    fn reported_pairs(&self) -> usize {
        let reports = |a: &Peer, b: &Peer| {
            a.hybrid_report.as_ref().is_some_and(|(at, ids)| {
                at.elapsed() < Duration::from_secs(12) && ids.contains(&b.address.id)
            })
        };
        let mut count = 0;
        for (i, a) in self.peers.values().enumerate() {
            for b in self.peers.values().skip(i + 1) {
                if reports(a, b) && reports(b, a) {
                    count += 1;
                }
            }
        }
        count
    }
    fn refresh_security(&mut self) -> bool {
        let reports = self.reported_pairs();
        let mut changed = self.room.reported_pairs != reports;
        self.room.reported_pairs = reports;
        for (&who, member) in &mut self.room.members {
            let verified = self.peers.get(&who).is_some_and(|p| {
                let live = |p: &Peer| {
                    p.link.conn.close_reason().is_none() && security::verified(&p.link.conn)
                };
                live(p)
                    && (!p.relayed
                        || p.volunteer
                        || self
                            .hub
                            .as_ref()
                            .and_then(|h| h.verified_via(p.address.id))
                            .and_then(|via| self.peers.get(&via))
                            .is_some_and(|hop| !hop.relayed && live(hop)))
            });
            changed |= verified != member.hybrid;
            member.hybrid = verified;
        }
        changed
    }
    fn state(&mut self) {
        if self.membership.book.is_some() && self.published.is_none() {
            return;
        }
        self.room.members.get_mut(&self.me).unwrap().links = self.peers.len();
        self.refresh_security();
        // A transport can exist before Joined confirms membership and
        // the media paths become usable.
        self.room.reconnecting = self.recovery.missing() && !self.peers.values().any(|p| p.joined);
        self.room.forwarded_bytes = self.hub.as_ref().map_or(0, |h| h.forwarded);
        self.state_pending = !self.try_report(Event::State(self.room.clone()));
    }
    fn complete(&self) -> bool {
        self.peers.values().all(|p| {
            p.neighbors.len() == self.peers.len()
                && p.neighbors
                    .iter()
                    .all(|other| self.room.members.contains_key(other))
        })
    }
    fn addresses(&self) -> Vec<EndpointAddr> {
        std::iter::once(self.net.directory.address(&self.net.ep))
            .chain(self.peers.values().map(|p| p.address.clone()))
            .collect()
    }
    fn publish(&mut self) -> Result<()> {
        let addresses = self.addresses();
        let roster = self.public_roster(&addresses);
        if let Some(tx) = &self.published {
            tx.send_replace(roster);
        } else {
            let (tx, rx) = watch::channel(roster);
            self.published = Some(tx);
            self.update_member_key();
            if let Some(room) = self.net.ticket.listing() {
                self.advert = Some(nearby::Advert::start(
                    room.clone(),
                    rx.clone(),
                    self.net.ep.clone(),
                    self.net.directory.clone(),
                    self.ui.events.clone(),
                ));
            }
            let publish_contact=self.membership.book.as_ref().is_none_or(|b|b.owner==self.archive.public());
            if publish_contact && self.net.ticket.direct() && !self.net.ep.bound_sockets().is_empty() {
                tokio::spawn(self.net.directory.clone().publish(
                    self.net.ep.clone(),
                    self.net.ticket.clone(),
                    rx.clone(),
                    self.ui.events.clone(),
                ));
            }
            if publish_contact && (!self.net.ep.bound_sockets().is_empty() || !self.net.ticket.direct()) {
                tokio::spawn(continuity::advertise(self.net.ticket.clone(), rx));
            }
            if self.ui.pair.is_none() {
                let code = self.net.ticket.code()?;
                let _ = self.ui.events.try_send(Output::Invite(code));
            }
            self.report(Event::Welcome(self.me));
            self.queue_changed();
            self.open_names();
            self.flush_custom();
            for post in std::mem::take(&mut self.archive.restored) {
                self.show_post(post);
            }
        }
        self.state();
        self.roster(addresses);
        Ok(())
    }
    fn public_roster(&self,addresses:&[EndpointAddr])->continuity::Roster{
        if self.membership.book.is_some(){
            continuity::Roster{addresses:addresses.iter().take(1).cloned().collect(),capacity:RoomCapacity::default()}
        }else{
            continuity::Roster{addresses:addresses.to_vec(),capacity:self.room.capacity}
        }
    }
    fn learn(&mut self, addresses: Vec<EndpointAddr>) {
        for addr in addresses.into_iter().take(CAPACITY) {
            let who = id(addr.id);
            if self.room.members.contains_key(&who)
                || self.room.members.len() + self.expected.len() >= self.room.capacity.0
                    && !self.expected.contains_key(&who)
            {
                continue;
            }
            self.expected.insert(who, addr.clone());
            if self.dialing.insert(who) {
                self.net.dial(addr);
            }
        }
    }

    fn attach(&mut self, arrival: Arrival) -> Result<()> {
        let Ok((author,device)) = self.archive.check_binding(arrival.profile.address.id, arrival.channel, &arrival.binding) else {
            arrival.link.conn.close(35u32.into(), b"identity required");
            self.chat_error("Nelze ověřit identitu nebo zařízení člena.");
            return Ok(());
        };
        if !self.current_link(arrival.membership.as_ref(),author,device){
            arrival.link.conn.close(35u32.into(),b"stale membership");
            return Ok(());
        }
        if self.ui.pair.is_none() {
            self.check_entry(arrival, author, device);
            return Ok(());
        }
        self.admit(arrival,author,device,false)
    }

    fn admit(&mut self, arrival: Arrival,author:Hash,device:Hash,moderated:bool) -> Result<()> {
        let Arrival {
            binding:_,
            membership:_,
            channel,
            volunteer,
            relayed,
            profile,
            serial,
            preferred,
            link,
        } = arrival;
        let who = id(profile.address.id);
        if let Some((_, peer)) = self.ui.pair
            && (author != peer || self.peers.keys().any(|id| *id != who))
        {
            self.dialing.remove(&who);
            self.expected.remove(&who);
            link.conn.close(35u32.into(), b"private conversation");
            return Ok(());
        }
        #[cfg(test)]
        if !relayed && self.blocked.contains(&who) {
            self.dialing.remove(&who);
            self.expected.remove(&who);
            return Ok(());
        }
        let via = if relayed && !volunteer {
            let Some(via) = self
                .hub
                .as_ref()
                .and_then(|h| h.verified_via(profile.address.id))
            else {
                return Ok(());
            };
            Some(via)
        } else {
            None
        };
        self.distribution.reset_weights();
        self.dialing.remove(&who);
        self.expected.remove(&who);
        self.hints.remove(&who);
        let upgrade = volunteer
            && self.net.tcp_routes.lock().unwrap().contains_key(&who)
            && self
                .peers
                .get(&who)
                .is_some_and(|p| !p.volunteer && p.quality.ready());
        if let Some(old) = self.peers.get(&who) {
            // Simultaneous dials converge on the same connection at both ends.
            if old.address.id != profile.address.id
                || (!upgrade
                    && ((!old.relayed && relayed)
                        || (old.relayed == relayed && (old.preferred || !preferred))))
            {
                return Ok(());
            }
        } else {
            if let Err(reason) = self
                .available_name(who, &profile.name)
                .and_then(|name| self.room.join(who, name))
            {
                link.control(Wire::Refused(reason.into()));
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    drop(link);
                });
                return Ok(());
            }
            self.cancel("Složení místnosti se změnilo. Spusť sdílení znovu.");
        }
        self.abort_rename("Spojení v místnosti se změnila. Zkus změnit přezdívku znovu.");
        self.room.members.get_mut(&who).unwrap().profile = None;
        self.room.members.get_mut(&who).unwrap().av1 = profile.av1;
        self.room.members.get_mut(&who).unwrap().via = via;
        self.room.members.get_mut(&who).unwrap().volunteer = volunteer;
        // Never allow buffered audio from a superseded connection to leak
        // into a new peer session with a fresh sequence counter.
        if self.peers.contains_key(&who) {
            self.ui.mixer.stop_speaker(who);
            if self.room.sharing == Some(who) {
                self.ui.track.clear();
            }
        }
        let neighbors = self
            .peers
            .get(&who)
            .map(|p| p.neighbors.clone())
            .unwrap_or_default();
        self.peers.insert(
            who,
            Peer {
                channel,
                membership_rate:Default::default(),
                moderated,
                admitted_version: self.custom.view.moderation_version(),
                moderation_rate: Default::default(),
                last_repair: None,
                opus: false,
                timed_media: false,
                recording_ready: false,
                last_clock: None,
                last_seen: Instant::now(),
                quality: Default::default(),
                next_direct: Instant::now() + Duration::from_secs(if upgrade { 90 } else { 20 }),
                hybrid_report: None,
                nick: Default::default(),
                custom: Default::default(),
                receipt_rate: None,
                social_in: Default::default(),
                social_out: Default::default(),
                volunteer,
                relayed,
                address: profile.address,
                serial,
                preferred,
                link,
                neighbors,
                joined: false,
                chat: Exchange::verified(author, device),
            },
        );
        let live = (self.room.sharing == Some(self.me)
            && !media_blocked()
            && !self.ui.media.borrow().locked)
            .then_some((self.distribution.stream, self.room.sound));
        self.peers[&who].link.control_with(
            Wire::Joined(live),
            Some(live.map_or(Extension::RecordingReady, |_| {
                Extension::RecordingInfo(self.room.recording_info.clone())
            })),
        );
        // A public search result may be stale or full. Do not save or advertise
        // a new replica until an existing participant has admitted us.
        if !self.ui.require_member || self.published.is_some() {
            self.publish()?;
        }
        Ok(())
    }

    fn lost(&mut self, who: Id) -> Result<()> {
        if let Some(peer) = self.peers.remove(&who) {
            self.recovery.lost(&peer);
        }
        self.ui.mixer.forget_peer(who);
        if self.room.sharing == Some(self.me) && !self.peers.values().any(|p| p.joined) {
            self.ui.metrics.video.suspend();
        }
        if self.room.sharing == Some(who) {
            self.ui.track.clear();
        }
        self.abort_rename("Někdo se odpojil. Zkus změnit přezdívku znovu.");
        if let Some(hub) = self.hub.as_mut() {
            hub.forget(who);
        }
        self.dialing.remove(&who);
        self.distribution.reset_weights();
        self.room.leave(who);
        self.recording_peer_done(who);
        let info = &self.room.recording_info;
        if self.room.sharing == Some(self.me) && info.recorder == Some(who) {
            self.recording_activity(who, info.stream, info.revision, info.turn, RecordingAction::Release);
        }
        self.pending.remove(&who);
        if self.vote.is_some_and(|(id, _)| id == who) {
            self.vote = None;
        }
        self.cancel("Složení místnosti se změnilo. Spusť sdílení znovu.");
        self.grant_next();
        if self.ui.require_member && self.published.is_none() {
            return Ok(());
        }
        self.publish()
    }

    fn incoming(&mut self, input: Incoming) -> Result<()> {
        if let Some(q) = &self.net.council {
            q.check()?;
        }
        match input {
            Incoming::Authority(code) => {
                if let Ok(other)=parse_ticket(&code)
                    && let Err(error)=succession::observe(&self.net.ticket,&other) {
                    for p in self.peers.values() { p.link.conn.close(35u32.into(),b"authority changed"); }
                    return Err(error);
                }
            }
            Incoming::Check(c)=>{
                let result=self.check_member(*c).map(|_|true);
                self.member_result(result)?;
            }
            Incoming::Denied if self.membership.book.is_some() && self.published.is_none()=>bail!("Přístup nebyl schválen nebo byl odvolán."),
            Incoming::Packet(who,s,p) if self.admission.pending.contains_key(&(who,s)) => {
                self.entry_packet(who,s,p)?;
            }
            Incoming::Left(who,s) if self.admission.pending.remove(&(who,s)).is_some() => {
                self.dialing.remove(&who);
            }
            Incoming::Browsed(c, posts, more, failed) => self.browsed(c, posts, more, failed),
            Incoming::FileReady(ready) => self.file_ready(*ready),
            Incoming::FilePeers(id, meta, reply) => {
                let _ = reply.send(self.file_peers(id, &meta));
            }
            Incoming::ReadPost(who, serial, ids, reply) => {
                self.serve_history(who, serial, ids, reply)
            }
            Incoming::Fetched(who, serial, ids, name, rows) => {
                self.receive_history(who, serial, ids, name, rows)
            }
            Incoming::EncoderCaps(stream, nonce, caps) => {
                self.video_support(self.me, stream, nonce, caps)
            }
            Incoming::Ready(a) => self.attach(*a)?,
            Incoming::Found(list) => self.learn(list),
            Incoming::Failed(attempt) => {
                let who = id(attempt.id);
                self.dialing.remove(&who);
                if self.membership.book.is_some() && self.published.is_none()
                    && self.failed_contacts.len() < CAPACITY
                {
                    self.failed_contacts.insert(attempt.id, Instant::now());
                }
                // A fresh roster can arrive while a dial on the old path is pending.
                if let Some(newer) = self.expected.remove(&who)
                    && newer != attempt
                {
                    self.learn(vec![newer]);
                }
            }
            Incoming::Packet(who, s, p) if self.peers.get(&who).is_some_and(|v| v.serial == s) => {
                self.peers.get_mut(&who).unwrap().last_seen = Instant::now();
                match p {
                    Packet::Control(msg, supports) => self.control(who, msg, supports)?,
                    _ if !self.peers[&who].joined => {}
                    Packet::Audio(..) if media_blocked() || self.ui.media.borrow().locked => {}
                    Packet::Audio(tag, bytes) => {
                        // The authenticated connection identifies the speaker. The
                        // encrypted tag carries only a per-stream sequence number.
                        let voice =
                            self.room.members[&who].mic && self.room.members[&self.me].listening;
                        let sound = self.room.sharing == Some(who) && self.room.sound;
                        let seq = voice_sequence(who, tag);
                        if sound && let Some(grant) = &self.room.recording
                            && (bytes.len() == crate::app_sound::LEGACY
                                || ((2..=opus::MAX).contains(&bytes.len())
                                    && matches!(bytes[0], opus::SOUND | opus::TIMED_SOUND)))
                        {
                            grant.0.received_audio(seq, &bytes, crate::metrics::clock::micros());
                        }
                        match bytes.len() {
                            opus::LEGACY if voice => self.ui.mixer.push_legacy(who, seq, &bytes),
                            crate::app_sound::LEGACY if sound => self.ui.track.push(&bytes),
                            2..=opus::MAX => {
                                if let Some(n) = seq {
                                    match bytes[0] {
                                        opus::VOICE if voice => {
                                            self.ui.mixer.push_opus(who, n, bytes)
                                        }
                                        opus::SOUND if sound => self.ui.track.push_opus(n, bytes),
                                        // An authenticated datagram can arrive before
                                        // the sender's capability on the control stream.
                                        opus::TIMED_SOUND if sound => {
                                            self.ui.track.push_opus(n, bytes)
                                        }
                                        _ => {}
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    Packet::Video(source, frame) => self.video_in(who, source, frame),
                }
            }
            Incoming::Left(who, s) if self.peers.get(&who).is_some_and(|v| v.serial == s) => {
                self.lost(who)?
            }
            _ => {}
        }
        Ok(())
    }

    fn control(&mut self, who: Id, msg: Wire, extra: ControlExtra) -> Result<()> {
        if !self.peers[&who].joined {
            match msg {
                Wire::Joined(live) => {
                    let peer=&self.peers[&who];
                    if !self.allowed_entry(peer.chat.key,peer.chat.device)
                        || (!peer.moderated && self.custom.view.options().strict) {
                        return self.lost(who);
                    }
                    // A change or loss of authority while Joined was in flight
                    // invalidates both Ready acknowledgements in strict rooms.
                    if self.custom.view.options().strict &&
                        (peer.admitted_version != self.custom.view.moderation_version()
                            || !self.authorized_entry(peer.chat.key)){
                        let addr=peer.address.clone();
                        peer.link.conn.close(35u32.into(),b"refresh admission");
                        self.lost(who)?;
                        self.learn(vec![addr]);
                        return Ok(());
                    }
                    if self.published.is_none() {
                        self.publish()?;
                    }
                    self.recovery.restored(who);
                    let ready = matches!(extra, Some(Extension::RecordingReady | Extension::RecordingInfo(_)));
                    self.peers.get_mut(&who).unwrap().recording_ready = ready;
                    // Legacy clients ignore REC4 and never receive a grant.
                    if !ready {
                        self.recording_peer_done(who);
                    }
                    self.sync_admission(who);
                    self.start_chat(who);
                    self.member_joined(who);
                    self.offer_custom(who);
                    if let Some((token, sound)) = live {
                        self.live(who, token, sound, extra);
                    } else if self.room.sharing == Some(who) {
                        // A replacement transport can supersede an old link
                        // before its final Release reaches us.
                        self.release_share(who, self.distribution.stream);
                    }
                    self.resume_media(Some(who));
                }
                // A failed attempt to repair one edge must not tear down the
                // other connections. Keep first-time admission errors terminal.
                Wire::Refused(reason)
                    if self.published.is_some()
                        && (self.ui.reopening
                            || self.recovery.interrupted
                            || self.peers.values().any(|p| p.joined)) =>
                {
                    self.recovery.restored(who);
                    self.report(Event::Notice(reason));
                    self.lost(who)?;
                }
                Wire::Refused(reason) => bail!("{reason}"),
                _ => {}
            }
            return Ok(());
        }
        match msg {
            Wire::Joined(_) | Wire::Refused(_) => {}
            Wire::Retired(seal) => {
                if epoch::retire(&self.net.ticket, &seal).context(
                    "Přístup byl zrušen, ale změnu nelze zapsat. Nepoužívej starou pozvánku.",
                )? {
                    bail!(
                        "Vlastník změnil přístup. Vyžádej si novou pozvánku a heslo. Dosavadní historie zůstává v počítači."
                    );
                }
            }
            Wire::ReserveName(token, name) => self.reserve_name(who, token, name),
            Wire::NameVote(token, ok) => self.name_vote(who, token, ok),
            Wire::FinishName(token, commit) => self.finish_name(who, token, commit),
            Wire::Roster(list) if list.is_empty() => match extra {
                Some(Extension::RecordingStopped(stream, revision)) => {
                    let info = &self.room.recording_info;
                    if !info.allowed && info.stream == stream && info.revision == revision {
                        self.recording_peer_done(who);
                    }
                }
                Some(Extension::RecordingActivity(stream, revision, turn, action)) => {
                    self.recording_activity(who, stream, revision, turn, action);
                }
                Some(Extension::Opus) => self.peers.get_mut(&who).unwrap().opus = true,
                Some(Extension::TimedMedia) => self.peers.get_mut(&who).unwrap().timed_media = true,
                Some(Extension::Clock(pulse)) => self.media_clock(who, pulse),
                Some(Extension::Settings(record)) => self.receive_custom(who, record),
                Some(Extension::Membership(data))=>self.member_message(who,&data)?,
                Some(Extension::Moderation(data)) => self.receive_moderation(who,&data),
                Some(Extension::Receipts(items)) => self.receive_receipts(who, items),
                Some(Extension::Social(signal)) => self.receive_social(who, signal),
                Some(Extension::Economy(stream))
                    if self.room.sharing == Some(self.me)
                        && self.distribution.stream == stream
                        && self.peers[&who].joined =>
                {
                    self.peers.get_mut(&who).unwrap().quality.economy_support = Some(stream);
                }
                Some(Extension::VideoCursor(cursor))
                    if self.room.sharing == Some(self.me)
                        && self.distribution.stream == cursor.stream
                        && self.peers[&who].joined =>
                {
                    self.peers
                        .get_mut(&who)
                        .unwrap()
                        .quality
                        .receive_cursor(cursor, self.distribution.sent_frames());
                }
                Some(Extension::Delivery(report))
                    if self.room.sharing == Some(self.me)
                        && self.distribution.stream == report.stream
                        && self.peers[&who].joined =>
                {
                    self.peers
                        .get_mut(&who)
                        .unwrap()
                        .quality
                        .receive_delivery(report);
                }
                Some(Extension::Quality(report)) => {
                    self.peers.get_mut(&who).unwrap().quality.receive(report)
                }
                Some(Extension::Hybrid(ids)) => {
                    self.peers.get_mut(&who).unwrap().hybrid_report = Some((Instant::now(), ids));
                    if self.room.reported_pairs != self.reported_pairs() {
                        self.state();
                    }
                }
                Some(Extension::Avatar(record)) => {
                    self.receive_avatar(who, Arc::unwrap_or_clone(record))
                }
                _ => {}
            },
            Wire::Roster(list) => {
                if list.len() > CAPACITY
                    || (self.net.ticket.direct()
                        && list.iter().any(|a| a.relay_urls().next().is_some()))
                    || list.first().map(|a| a.id) != Some(self.peers[&who].address.id)
                {
                    return Ok(());
                }
                match extra {
                    Some(Extension::Name(name)) => self.roster_name(who, name),
                    Some(Extension::Names(names)) => self.receive_names(who, names),
                    _ => {}
                }
                let neighbors: BTreeSet<_> = list.iter().skip(1).map(|a| id(a.id)).collect();
                let peer = self.peers.get_mut(&who).unwrap();
                peer.address = list[0].clone();
                let changed = peer.neighbors != neighbors;
                peer.neighbors = neighbors;
                self.room.members.get_mut(&who).unwrap().links = peer.neighbors.len();
                // The joining peer dials the entire initial list itself.
                // Repair only missing edges after a grace period. The lower
                // ID always dials, avoiding a second link replacing one that
                // has already delivered its first messages.
                for addr in list.into_iter().skip(1) {
                    let other = id(addr.id);
                    if !self.room.members.contains_key(&other)
                        && !self.expected.contains_key(&other)
                        && !self.hints.contains_key(&other)
                    {
                        self.net.directory.punch_peer(&addr);
                    }
                    if self.me < other
                        && !self.room.members.contains_key(&other)
                        && self.hints.len() < CAPACITY
                    {
                        self.hints
                            .entry(other)
                            .or_insert((addr, Instant::now() + Duration::from_millis(650)));
                    }
                }
                if changed {
                    self.state();
                }
            }
            Wire::Probe(stream, nonce, mut offer) => {
                if let Some(Extension::PreferCodec(kind)) = extra {
                    offer.codec = kind;
                }
                self.probe_video(who, stream, nonce, offer)
            }
            Wire::Support(stream, nonce, mut caps) => {
                if let Some(Extension::CodecRates(kind, rates)) = extra {
                    caps.additional = Some((kind, rates));
                }
                self.video_support(who, stream, nonce, caps)
            }
            Wire::Keyframe(stream) => self.refresh_video(who, stream),
            Wire::Reaction(data) => self.direct_reaction(who, data),
            Wire::Heads(ids) => self.graph_heads(who, ids, None),
            Wire::Browse(token, c, forward) => self.offer_page(who, token, c, forward, None),
            Wire::Locate(token, id) => self.offer_page(who, token, (0, id), false, Some(id)),
            Wire::Offers(token, page, more) => self.offers(who, token, page, more),
            Wire::Frontier(ids, n) => self.graph_heads(who, ids, Some(n)),
            Wire::Pull(token, start, prefix) => self.send_range(who, token, start, prefix),
            Wire::Slice(token, start, nodes, last) => {
                if let Some(nodes) = self.open_batch(who, nodes) {
                    self.accept_range(who, token, start, nodes, last)
                }
            }
            Wire::GroupNeed(ids) => self.send_groups(who, ids),
            Wire::Groups(certs) => self.receive_groups(who, certs),
            Wire::Need(ids) => self.graph_request(who, ids),
            Wire::Nodes(nodes) => {
                if let Some(nodes) = self.open_batch(who, nodes) {
                    self.graph_nodes(who, nodes)
                }
            }
            Wire::History(ids) => self.inventory(who, ids),
            Wire::Signed(raw) => self.direct_text(who, raw),
            Wire::Photo(hash) => self.photo_offer(who, hash),
            Wire::Call(listening, mic) => {
                let key=self.peers[&who].chat.key;
                let listening=listening && !self.custom.view.blocked(key,md::DROP_CALL);
                let mic=mic && listening && !self.custom.view.blocked(key,md::MUTE);
                if !mic || !listening {
                    self.ui.mixer.stop_speaker(who);
                }
                self.apply(who, Action::Call { listening, mic });
            }
            Wire::Request(token, group) => self.request(who, token, group),
            Wire::Grant(token) => {
                if let Some(proposal) = &mut self.proposal
                    && proposal.token == token
                {
                    proposal.grants.insert(who);
                    self.commit();
                }
            }
            Wire::Busy(token) => {
                if self.proposal.as_ref().is_some_and(|p| p.token == token) {
                    self.cancel("Sdílení obsadil jiný člen nebo se mění spojení.");
                }
            }
            Wire::Live(token, sound) => {
                if self.vote == Some((who, token)) {
                    self.live(who, token, sound, extra);
                }
            }
            Wire::Release(token) => self.release_share(who, token),
        }
        Ok(())
    }

    fn release_share(&mut self, who: Id, token: u64) {
        if self.pending.get(&who) == Some(&token) {
            self.pending.remove(&who);
        }
        if self.vote == Some((who, token)) {
            self.vote = None;
        }
        if self.room.sharing == Some(who) && self.distribution.stream == token {
            self.ui.track.clear();
            self.apply(who, Action::Share(false));
        }
        self.grant_next();
    }

    fn apply(&mut self, who: Id, action: Action) {
        match self.room.apply(who, action) {
            Ok(e @ Event::State(_)) => self.state_pending = !self.try_report(e),
            Ok(e) => self.report(e),
            Err(msg) if who == self.me => self.report(Event::Notice(msg.into())),
            _ => {}
        }
    }
}

// Distributed mutual exclusion. A voter can only have one outstanding
// grant. Competing applicants yield to the smaller authenticated ID.
// A membership change cancels an uncommitted request.
impl Mesh {
    fn cancel(&mut self, reason: &str) {
        if let Some(p) = self.proposal.take() {
            self.all(Wire::Release(p.token));
            self.report(Event::Notice(reason.into()));
        }
    }
    fn grant_next(&mut self) {
        if self.vote.is_none()
            && self.proposal.is_none()
            && self.room.sharing.is_none()
            && let Some((who, token)) = self.pending.pop_first()
        {
            self.vote = Some((who, token));
            self.tell(who, Wire::Grant(token));
        }
    }
    fn request(&mut self, who: Id, token: u64, group: Vec<Id>) {
        if !self.may_present(who)
            || self.room.sharing.is_some()
            || !self.room.members.keys().copied().eq(group)
            || (self.proposal.is_some() && self.me < who)
        {
            self.tell(who, Wire::Busy(token));
            return;
        }
        self.cancel("Jiný člen požádal o sdílení současně.");
        self.pending.insert(who, token);
        self.grant_next();
    }
    fn propose(&mut self, sound: bool, recording_allowed: bool) {
        if !self.may_present(self.me) {
            self.report(Event::Notice("Role nepovoluje sdílení obrazovky.".into()));
            return;
        }
        if self.vote.is_some() || self.room.sharing.is_some() || self.proposal.is_some() {
            self.report(Event::Notice("Obrazovku už sdílí někdo jiný.".into()));
            return;
        }
        if !self.complete() {
            self.report(Event::Notice(
                "Počkej na propojení všech členů a zkus to znovu.".into(),
            ));
            return;
        }
        let token = rand::random();
        self.proposal = Some(Proposal {
            token,
            sound,
            recording_allowed,
            grants: Default::default(),
            deadline: Instant::now() + Duration::from_secs(5),
        });
        self.all(Wire::Request(
            token,
            self.room.members.keys().copied().collect(),
        ));
        self.commit();
    }
    fn commit(&mut self) {
        self.audio_encoders.reset_sound();
        if media_blocked() || self.ui.media.borrow().locked {
            self.cancel("BitWave je uzamčený.");
            return;
        }
        if self
            .proposal
            .as_ref()
            .is_some_and(|p| p.grants.len() == self.peers.len())
        {
            let p = self.proposal.take().unwrap();
            self.video_control = Default::default();
            self.ui.metrics.video.clear();
            if !self.peers.values().any(|p| p.joined) {
                self.ui.metrics.video.suspend();
            }
            self.distribution = Distribution::new(p.token);
            self.room.update_recording(RecordingInfo {
                stream: p.token,
                allowed: p.recording_allowed,
                ..Default::default()
            }, p.sound);
            self.apply(
                self.me,
                if p.sound {
                    Action::ShareWithSound
                } else {
                    Action::Share(true)
                },
            );
            self.announce_live();
        }
    }
    fn live(&mut self, who: Id, token: u64, sound: bool, extra: ControlExtra) {
        if !self.may_present(who) {
            return;
        }
        let info = match extra {
            Some(Extension::RecordingInfo(info)) if info.stream == token => info,
            _ => RecordingInfo { stream: token, ..Default::default() },
        };
        if let Some(owner) = self.room.sharing {
            if owner == who && self.distribution.stream == token {
                #[cfg(test)]
                if let Some(delayed) = &mut self.video_control.held_recording_info {
                    *delayed = Some(info);
                    return;
                }
                self.receive_recording_info(info);
                self.confirm_recording_stopped(who);
                return;
            }
            if owner < who {
                return;
            }
            if owner == self.me {
                self.all(Wire::Release(self.distribution.stream));
            }
            self.ui.track.clear();
            self.room.leave_share();
        }
        self.cancel("Sdílení právě začal jiný člen.");
        for (other, t) in std::mem::take(&mut self.pending) {
            self.tell(other, Wire::Busy(t));
        }
        self.vote = Some((who, token));
        self.video_control = Default::default();
        self.distribution = Distribution::new(token);
        self.room.update_recording(info, sound);
        self.sync_recorder();
        self.confirm_recording_stopped(who);
        self.apply(
            who,
            if sound {
                Action::ShareWithSound
            } else {
                Action::Share(true)
            },
        );
    }
    fn connected_helper(&self, peer: &Peer) -> bool {
        peer.joined
            && peer.neighbors.len() == self.peers.len()
            && peer
                .neighbors
                .iter()
                .all(|other| self.room.members.contains_key(other))
    }
    fn can_forward(&self, peer: &Peer) -> bool {
        self.connected_helper(peer)
            && peer.link.video.capacity() > 1
            && peer.quality.available(self.distribution.stream)
    }
    // Reserve room for already submitted GPU work. Pacing before encode
    // keeps the AV1 reference chain intact and only coalesces raw frames.
    fn pace_video(&mut self, tick: bool) {
        let blocked = self.peers.values().any(|p| p.joined)
            && self.peers.values().all(|p| {
                !p.joined
                    || p.link.video.capacity() <= 3
                    || (p.link.video.capacity() <= 5 && p.link.writes.load().writing)
            });
        // A few slow writes alone can be scheduler jitter. Require a
        // backlog or a verified serialization risk for the last refresh.
        if tick && blocked {
            self.distribution.last_blocked = Some(Instant::now());
        }
        // Simulcast is direct per recipient. Never add those rates as
        // if the viewers were forwarding a single striped rendition.
        if tick
            && !self
                .peers
                .values()
                .any(|p| p.joined && p.quality.economy.active)
        {
            let routes = || {
                self.peers
                    .values()
                    .filter(|p| p.joined)
                    .map(|p| p.link.writes.load())
            };
            let drain = if self
                .distribution
                .last_blocked
                .is_some_and(|at| at.elapsed() < Duration::from_millis(180))
                && routes().any(|q| q.writing)
            {
                routes().map(|q| q.urgent).sum::<Option<u32>>()
            } else {
                None
            };
            let risk = || {
                let (at, bytes) = self.distribution.last_refresh?;
                if at.elapsed() > Duration::from_millis(1500)
                    || !self.peers.values().all(|p| self.connected_helper(p))
                {
                    return None;
                }
                super::flow::refresh_risk(routes(), bytes)
            };
            if let Some(kbps) = drain.or_else(risk).filter(|k| *k > 0 && *k <= 4000) {
                self.ui.metrics.video.warn_congestion(kbps);
            }
        }
        if tick && blocked {
            self.distribution.paced_ticks = self.distribution.paced_ticks.saturating_add(1);
        }
        self.ui.metrics.video.set_backpressure(blocked);
    }
    fn video_out(&mut self, mut frame: Frame, mut low: Option<Frame>) {
        let current = *self.ui.media.borrow();
        let epoch = Some(current.lock_epoch);
        if current.locked
            || media_blocked()
            || self.room.sharing != Some(self.me)
            || !self.peers.values().any(|p| p.joined)
            || !self.room.recording_pending.is_empty()
            || !(6..=MAX_FRAME).contains(&frame.len())
        {
            return;
        }
        let Ok((kind, color)) = crate::video::VideoCodec::parse(frame[4]) else {
            return;
        };
        if kind != crate::video::VideoCodec::Av1 {
            if frame.len() <= 9 {
                return;
            }
            let size = (
                u16::from_be_bytes([frame[5], frame[6]]) as u32,
                u16::from_be_bytes([frame[7], frame[8]]) as u32,
            );
            if !self.confirmed_video_frame(kind, color, size) {
                self.ui.metrics.video.force_key();
                return;
            }
        }
        // Relayed stripes must be byte-identical across mixed-version rooms.
        if self.peers.values().any(|p| p.joined && !p.timed_media) {
            crate::video::legacy_frame(&mut frame);
            if let Some(small) = &mut low {
                crate::video::legacy_frame(small);
            }
        }
        // Switch only on a common refresh. All copies stay direct while
        // peers use different reference chains. A missing companion can
        // never be replaced by an inter frame from the other encoder.
        let low = low.filter(|data| {
            data.len() <= MAX_FRAME && data.len() > 9 && data.get(..5) == frame.get(..5)
        });
        if frame[4] & 1 != 0 {
            // Only a successful striped enqueue below can arm the
            // in-flight repair guard. Direct copies are independent.
            self.distribution.last_refresh = None;
            let ordinary = self
                .peers
                .values()
                .any(|p| p.joined && !p.quality.economy.wanted);
            for p in self.peers.values_mut() {
                let tier = &mut p.quality.economy;
                tier.active = ordinary && p.joined && tier.wanted && low.is_some();
            }
        }
        if self
            .peers
            .values()
            .any(|p| p.joined && p.quality.economy.active)
        {
            let signer = self.net.ep.secret_key();
            let small: BTreeMap<_, _> = self
                .peers
                .iter()
                .filter(|(_, p)| p.joined && p.quality.economy.active)
                .filter_map(|(&id, _)| {
                    Some((id, self.distribution.economy(signer, id, low.as_ref()?)))
                })
                .collect();
            let normal = self.distribution.pack(signer, &frame, false);
            for (&id, p) in &mut self.peers {
                if !p.joined {
                    continue;
                }
                let packet = if p.quality.economy.active {
                    let Some(data) = small.get(&id) else {
                        self.ui.metrics.video.force_key();
                        continue;
                    };
                    data
                } else {
                    &normal
                };
                let sent = p
                    .link
                    .video
                    .try_send((self.me, packet.clone(), epoch))
                    .is_ok();
                p.quality.video_attempt(sent, packet.len());
                if !sent {
                    self.ui.metrics.network_drop();
                }
            }
            self.pace_video(false);
            return;
        }
        let mut candidates: Vec<_> = self
            .peers
            .iter()
            .filter(|(_, peer)| self.can_forward(peer))
            .map(|(&id, peer)| (id, peer.quality.weight(self.distribution.stream)))
            .collect();
        if candidates.len() > 1 {
            let loads: BTreeMap<_, _> = candidates
                .iter()
                .map(|&(id, _)| (id, self.peers[&id].link.writes.load()))
                .collect();
            super::flow::prefer_ready(
                &mut candidates,
                |id| loads[&id],
                frame[4] & 1 != 0,
                frame.len(),
            );
        }
        // If every uplink is backed up, do not multiply a large frame
        // into one copy per viewer. A partial mesh still requires unicast.
        if self.peers.len() > 1
            && candidates.is_empty()
            && self
                .peers
                .values()
                .any(|p| self.connected_helper(p) && p.link.video.capacity() <= 1)
            && let Some((&id, _)) = self
                .peers
                .iter()
                .filter(|(_, p)| self.connected_helper(p))
                .max_by_key(|(_, p)| p.link.video.capacity())
        {
            candidates.push((id, 1));
        }
        if self.peers.len() > 1
            && let Some(who) = self.distribution.route(&candidates, frame.len())
        {
            let packet = self
                .distribution
                .pack(self.net.ep.secret_key(), &frame, true);
            let peer = self
                .peers
                .get_mut(&who)
                .expect("route selected from current peers");
            let bytes = packet.len();
            let sent = peer.link.video.try_send((self.me, packet, epoch)).is_ok();
            peer.quality.route_attempt(sent, bytes);
            if sent && frame[4] & 1 != 0 {
                self.distribution.last_refresh = Some((Instant::now(), frame.len()));
            }
            if !sent {
                self.ui.metrics.network_drop();
            }
        } else {
            let packet = self
                .distribution
                .pack(self.net.ep.secret_key(), &frame, false);
            let bytes = packet.len();
            for peer in self.peers.values_mut().filter(|p| p.joined) {
                let sent = peer
                    .link
                    .video
                    .try_send((self.me, packet.clone(), epoch))
                    .is_ok();
                peer.quality.video_attempt(sent, bytes);
                if !sent {
                    self.ui.metrics.network_drop();
                }
            }
        }
        self.pace_video(false);
    }
    fn video_in(&mut self, from: Id, source: Id, packet: Frame) {
        if self.room.sharing != Some(source) || source == self.me || !self.may_present(source) {
            return;
        }
        let sender = self.peers[&source].address.id;
        let accepted = if source == from {
            self.distribution.accept_for(sender, &packet, Some(self.me))
        } else {
            self.distribution.accept(sender, &packet)
        };
        if !accepted {
            return;
        }
        if source == from && packet[0] == 1 {
            let bytes = packet.len();
            for (&other, peer) in &mut self.peers {
                if other == source || !peer.joined {
                    continue;
                }
                let sent = peer
                    .link
                    .video
                    .try_send((source, packet.clone(), None))
                    .is_ok();
                self.distribution.record_forward(sent, bytes);
                peer.quality.video_attempt(sent, bytes);
                if !sent {
                    self.ui.metrics.network_drop();
                }
            }
        }
        let mut burst = false;
        while let Some(frame) = self.distribution.pop() {
            if media_blocked() || self.ui.media.borrow().locked {
                continue;
            }
            if let Some(grant) = &self.room.recording {
                grant.0.received_video(
                    &frame,
                    self.video_control.received_fps.unwrap_or(30),
                    crate::metrics::clock::micros(),
                );
            }
            let result = if burst {
                self.ui.video.enqueue((source, frame), true)
            } else {
                self.ui.video.try_send((source, frame))
            };
            burst = true;
            if result.is_err() {
                self.ui.metrics.stage(crate::metrics::Stage::DecodeDrop);
                self.ui.metrics.skip();
                self.ui.metrics.video.request_repair(source);
            }
        }
    }
    fn receive_social(&mut self, who: Id, signal: social::Signal) {
        // The current serial and Joined were checked before dispatch. Take
        // the signer from the verified device binding, never from a roster.
        let peer = self.peers.get_mut(&who).unwrap();
        if peer.social_in.allow(&signal, std::time::Instant::now())
            && !self.archive.is_blocked(peer.chat.key, peer.chat.device)
            && self
                .ui
                .events
                .try_send(Output::Social(peer.chat.key, signal))
                .is_ok()
        {
            crate::wake_background();
        }
    }

    fn send_social(&mut self, target: Option<social::Profile>, signal: social::Signal) {
        if !signal.valid() || (target.is_none() && !matches!(signal, social::Signal::Typing(_))) {
            return;
        }
        let now = std::time::Instant::now();
        for peer in self.peers.values_mut() {
            if peer.joined
                && target.is_none_or(|key| key == peer.chat.key)
                && peer.social_out.allow(&signal, now)
                && !self.archive.is_blocked(peer.chat.key, peer.chat.device)
            {
                // Optional controls must not disconnect a slow peer. A legacy
                // client sees only an empty roster and ignores the trailing tag.
                let _ = peer.link.ctrl.try_send((
                    Wire::Roster(Vec::new()),
                    Some(Extension::Social(signal.clone())),
                ));
            }
        }
    }

    fn input(&mut self, input: Input) {
        if input.starts_or_carries_media() && (media_blocked() || self.ui.media.borrow().locked) {
            return;
        }
        match input {
            Input::Confirm(to, items, public) => self.send_receipts(to, items, public),
            Input::RetryPost(r) => self.retry_post(r),
            Input::Social(target, signal) => self.send_social(target, signal),
            Input::File(request, work) => self.transfer_file(*request, work),
            #[cfg(test)]
            Input::DamageGraph(path) => {
                self.archive.test_damage(&path).unwrap();
                self.sync_history();
            }
            #[cfg(test)]
            Input::AgeAttachments => {
                let ids = self.archive.test_cleanup().unwrap();
                self.ui.events.try_send(Output::Evicted(ids)).unwrap();
            }
            #[cfg(test)]
            Input::PruneTest(path) => {
                self.archive.test_compact(&path).unwrap();
                self.sync_history();
            }
            #[cfg(test)]
            Input::SeedGraph(n) => {
                self.archive.seed(n);
                self.sync_history();
            }
            Input::Revoke(key) => {
                if let Err(err) = self.archive.revoke(key) {
                    self.chat_error(&err.to_string());
                } else {
                    self.sync_history();
                }
            }
            Input::Forward(enabled) => {
                if let Some(h) = self.hub.as_mut() {
                    h.enable(enabled);
                }
            }
            #[cfg(test)]
            Input::RouteChanged => self.route_changed(Instant::now()),
            #[cfg(test)]
            Input::BlockDirect(who, true) => {
                self.blocked.insert(who);
                if self.peers.get(&who).is_some_and(|p| !p.relayed) {
                    self.lost(who).unwrap();
                }
            }
            #[cfg(test)]
            Input::BlockDirect(who, false) => {
                self.blocked.remove(&who);
            }
            Input::Rotate(_) => unreachable!("rotation is a session boundary"),
            Input::Rename(name) => self.rename(name),
            Input::Avatar(pixels) => self.set_avatar(pixels),
            Input::Settings(edit) => self.edit_custom(*edit),
            Input::Membership(cmd)=>if let Err(e)=self.member_command(*cmd){self.chat_error(&e.to_string());},
            Input::Moderate(cmd) => self.moderate(*cmd),
            Input::Browse(dir) => self.browse(dir, None),
            Input::FileScan(scan) => self.archive.scan_files(scan,&self.custom.view),
            Input::FileSources(probe) => self.probe_file(probe),
            Input::Scan(scan) => {
                let selection = self.archive.select_visible(scan.direction(),&self.custom.view);
                tokio::task::spawn_blocking(move || scan.complete(selection.read()));
            }
            Input::Optimize => {
                self.archive.optimize();
                self.sync_history();
            }
            Input::Attachment(id) => {
                if let Some(c) = self.archive.missing_at(id) {
                    self.browse(archive::Direction::Latest, Some(c));
                }
            }
            Input::Change(change) => {
                if let Err(err) = self.change(change) {
                    self.chat_error(&err.to_string());
                }
            }
            Input::DraftImage {
                text,
                bytes,
                reply,
                done,
            } => {
                let name = self.room.members[&self.me].name.clone();
                let result = self.publish_post(&name, &text, &bytes, reply, false);
                let _ = done.send(result.map_err(|error| error.to_string()));
                crate::wake_background();
            }
            Input::Image(text, bytes) => {
                self.post(self.room.members[&self.me].name.clone(), text, &bytes, None)
            }
            Input::Do(Action::Chat(text)) => match self.room.apply(self.me, Action::Chat(text)) {
                Ok(Event::Message(_, name, text)) => {
                    self.post(name, text, &[], None);
                }
                Err(msg) => self.report(Event::Notice(msg.into())),
                _ => {}
            },
            Input::Do(Action::Call { listening, mic }) => {
                let key=self.archive.public();
                let listening=listening && !self.custom.view.blocked(key,md::DROP_CALL);
                let mic=mic && listening && !self.custom.view.blocked(key,md::MUTE);
                if !mic || !listening {
                    self.audio_encoders.reset_voice();
                }
                if !listening {
                    self.ui.mixer.clear();
                }
                self.apply(self.me, Action::Call { listening, mic });
                self.all(Wire::Call(listening, mic));
            }
            Input::Do(Action::Share(true)) => self.propose(false, false),
            Input::Do(Action::ShareWithSound) => self.propose(true, false),
            Input::Do(Action::Share(false)) => {
                self.audio_encoders.reset_sound();
                if self.room.sharing == Some(self.me) {
                    self.all(Wire::Release(self.distribution.stream));
                    self.apply(self.me, Action::Share(false));
                }
                self.cancel("Požadavek na sdílení zrušen.");
            }
            Input::Voice(p) if self.room.members[&self.me].mic && p.len() == VOICE_BYTES => {
                self.ui.mixer.observe(self.me, &p);
                let tag = voice_tag(self.me, self.voice_seq);
                self.voice_seq = self.voice_seq.wrapping_add(1);
                let mut encoded = None;
                let mut legacy = None;
                for (&other, peer) in &mut self.peers {
                    if peer.joined && self.room.members[&other].listening {
                        if peer.opus
                            && let Some(data) = encoded
                                .get_or_insert_with(|| self.audio_encoders.encode(&p, opus::VOICE))
                                .as_deref()
                        {
                            peer.link.voice(tag, data);
                        } else if let Some(data) = legacy
                            .get_or_insert_with(|| self.audio_encoders.legacy(&p))
                            .as_ref()
                        {
                            peer.link.voice(tag, data);
                        }
                    }
                }
            }
            Input::Sound(p, captured)
                if self.room.sharing == Some(self.me)
                    && self.room.sound
                    && self.room.recording_pending.is_empty()
                    && p.len() == crate::app_sound::BYTES =>
            {
                let tag = voice_tag(self.me, self.sound_seq);
                self.sound_seq = self.sound_seq.wrapping_add(1);
                let mut encoded = None;
                let mut timed = None;
                for peer in self.peers.values_mut().filter(|p| p.joined) {
                    if peer.opus
                        && let Some(data) = encoded
                            .get_or_insert_with(|| self.audio_encoders.encode(&p, opus::SOUND))
                            .as_deref()
                    {
                        let data = if peer.timed_media {
                            timed
                                .get_or_insert_with(|| opus::with_timestamp(data, captured))
                                .as_deref()
                                .unwrap_or(data)
                        } else {
                            data
                        };
                        peer.link.voice(tag, data);
                    } else {
                        for packet in p.as_chunks::<{ crate::app_sound::LEGACY }>().0 {
                            peer.link.voice(self.me, packet);
                        }
                    }
                }
            }
            Input::Screen(frame) => self.video_out(frame, None),
            Input::ScreenPair(frame, low) => self.video_out(frame, Some(low)),
            Input::UpdatePeers(reply) => {
                let _ = reply.send(self.peers.values().map(|p| p.link.conn.clone()).collect());
            }
            #[cfg(test)]
            Input::HoldRecordingInfo(hold, reply) => {
                if hold {
                    self.video_control.held_recording_info = Some(None);
                } else if let Some(Some(info)) = self.video_control.held_recording_info.take() {
                    self.receive_recording_info(info);
                    self.confirm_recording_stopped(self.room.sharing.unwrap());
                }
                let _ = reply.send(());
            }
            #[cfg(test)]
            Input::VideoBudget(id, kbps, strict) => {
                *self.peers[&id].link.budget.lock().unwrap() = (kbps, strict);
            }
            #[cfg(test)]
            Input::Stats(tx) => {
                let _ = tx.send((self.peers.len(), self.distribution.forwarded));
            }
            _ => {}
        }
    }
}

pub(super) async fn run(
    name: String,
    (ticket, joining, opening, capacity): (Ticket, bool, Option<Hash>, RoomCapacity),
    hint: Option<EndpointAddr>,
    mut ui: Ui,
    mut cmd: Commands,
    mut stop: oneshot::Receiver<()>,
    storage_guard: (Option<std::fs::File>, stdq::Sender<()>),
) -> Result<()> {
    let mut ticket = ticket;
    let seed = membership::take_seed(&mut ticket);
    let ticket = Arc::new(ticket);
    let public_network = ticket.direct() && !matches!(ui.fallback, volunteer::Fallback::Off);
    // Public relay rendezvous groups would reveal endpoints of waiting applicants.
    let use_groups=public_network && ticket.anchor().is_none();
    let tcp = match &ui.fallback {
        volunteer::Fallback::Tcp(raw) if use_groups => Some(raw.clone()),
        _ => None,
    };
    let fixed = tcp.is_some();
    let mut seeds = ui.seeds.clone();
    if public_network && !fixed {
        seeds.prepare(&ticket, !joining, ui.remember);
    }
    let seeded = seeds.initial.validate().is_ok();
    if let Some(raw) = tcp.as_deref() {
        ensure!(
            volunteer::valid_target(raw),
            "Zkontroluj adresy TCP uzlů v Nastavení → Síť uzlů."
        );
    }
    let mut directory = ui.directory.clone();
    let (traffic, mut packets) = mpsc::channel(1024);
    let mut memory_hub = None;
    if let Route::Relay(url) = &ticket.1 {
        ensure!(
            iroh::RelayMode::Default.relay_map().contains(url),
            "Neznámý relay."
        );
    }
    let mut monitor = autonet::Monitor::start();
    let mut delay = 1u64;
    let ep = loop {
        let binding = async {
            if ticket.direct() {
                directory.bind().await
            } else {
                Ok(security::endpoint(presets::N0)
                    .alpns(vec![ALPN.to_vec()])
                    .bind()
                    .await?)
            }
        };
        let result = tokio::select! {
            _=&mut stop => return Ok(()),
            result=binding => result,
        };
        match result {
            Ok(ep) => break ep,
            Err(error) if ui.reopening && !fixed && !seeded && reconnect::retry_bind(&error) => {
                let _ = ui.events.try_send(Output::Volunteer(
                    "Čekám na síť. Připojení obnovím automaticky…".into(),
                ));
                tokio::select! {
                    _=&mut stop => return Ok(()),
                    _=monitor.changed() => delay = 1,
                    _=tokio::time::sleep(Duration::from_secs(delay)) => delay = (delay * 2).min(30),
                }
            }
            Err(error) if !use_groups => return Err(error),
            Err(_) => {
                let _ = ui.events.try_send(Output::Nat(if fixed || seeded {
                    "UDP není dostupné · zkouším TCP.".into()
                } else {
                    "Chybí první TCP kontakt. Požádej člena o novou pozvánku s TCP uzlem.".into()
                }));
                directory = dht::Directory::default();
                let key = iroh::SecretKey::from_bytes(&rand::random());
                let (ep, hub) = relay::bind_protocol(key, traffic.clone(), relay::ALPN).await?;
                memory_hub = Some(hub);
                ensure!(ep.bound_sockets().is_empty());
                break ep;
            }
        }
    };
    let udp = !ep.bound_sockets().is_empty();
    let (end_mapping, mapping_stop) = oneshot::channel();
    let mapping = if ticket.direct()
        && udp
        && autonet::options().mapping
        && crate::net::autonet::network_env_os("PUBLIC_ADDR").is_none()
    {
        Some(tokio::spawn(mapping::run(
            ep.clone(),
            ui.metrics.clone(),
            mapping_stop,
        )))
    } else {
        None
    };
    let me = id(ep.id());
    let mut room = Room::default();
    room.join(me, name.clone()).map_err(anyhow::Error::msg)?;
    let (bus, mut rx) = mpsc::channel(256);
    let (inner, hub) = if let Some(hub) = memory_hub {
        (Some(ep.clone()), Some(hub))
    } else if ticket.direct() {
        let (inner, hub) = relay::bind(&ep, traffic.clone()).await?;
        (Some(inner), Some(hub))
    } else {
        (None, None)
    };
    let mut archive = Archive::new(&ticket);
    if ui.remember {
        archive
            .persist(&ticket, ui.events.clone())
            .context("Nelze načíst identitu nebo archiv. Původní data zůstala zachována.")?;
    } else {
        archive.use_profile()?;
    }
    #[cfg(test)]
    if let Some(signer) = &ui.pair_signer {
        archive.set_test_profile(signer.clone());
    }
    if let Some((owner, _)) = ui.pair {
        ensure!(
            archive.public() == owner,
            "Soukromý chat patří jiné identitě."
        );
    }
    room.members.get_mut(&me).unwrap().profile = Some(archive.public());
    #[cfg(test)]
    if succession::storage(){ui.remember=true;}
    let council = witnesses::Guard::start(
        ticket.clone(), &ep, archive.public(), archive.administrative_device(),
    )?;
    let book=membership::Book::open(&ticket,&archive,seed,ui.remember)?;
    let net = Network {
        council: council.clone(),
        issuer:book.as_ref().and_then(|b|b.signing_device()),
        member_key:watch::channel(None).0,
        media: ui.media.clone(),
        fence: archive.graph.fence.clone(),
        chat_key: archive.credentials()?,
        inner: inner.clone(),
        traffic,
        ep: ep.clone(),
        ticket: ticket.clone(),
        name: watch::channel(name).0,
        directory,
        tcp,
        seeds,
        tcp_routes: Default::default(),
        bus,
    };
    let mut custom = custom::Store::open_with_capacity(
        &ticket,
        opening,
        archive.custom_signer(),
        ui.remember,
        capacity,
    )?;
    custom.issuer=net.issuer.clone();
    custom.council = council;
    if let Some(b)=&book && b.owner==archive.public(){
        custom.reconcile(&ticket,b.current()?)?;
    }
    if let Some(b)=&book && b.owner!=archive.public(){
        ui.require_member=true;
        let _=ui.events.try_send(Output::Volunteer(format!(
            "Čekám na schválení vlastníkem.\nProfil · {}\nZařízení · {}",
            identity::fingerprint(&archive.public()), identity::fingerprint(&archive.device())
        )));
    }
    room.capacity = custom.view.capacity();
    let mut mesh = Mesh {
        admission: Default::default(),
        membership:member_gate::Gate::new(book),
        custom,
        archive,
        transfers: Default::default(),
        swarm: Default::default(),
        net,
        hub,

        #[cfg(test)]
        blocked: Default::default(),
        ui,
        room,
        me,
        peers: Default::default(),
        recovery: Default::default(),
        dialing: Default::default(),
        failed_contacts: Default::default(),
        expected: Default::default(),
        hints: Default::default(),
        published: None,
        advert: None,
        sent_names: None,
        state_pending: false,
        rename: None,
        proposal: None,
        vote: None,
        pending: Default::default(),
        distribution: Default::default(),
        video_control: Default::default(),
        voice_seq: 0,
        sound_seq: 0,
        audio_encoders: Default::default(),
    };
    // Publish locally even if every other replica is offline. The room secret
    // remains the invitation. A public lookup never carries room contents.
    let persistent = mesh.ui.persistent && ticket.direct();
    let reopen_legacy = mesh.ui.reopening && !ticket.direct();
    if mesh.custom.view.blocked(mesh.archive.public(),md::BAN|md::KICK){
        // A later signed lift may still arrive over the quarantined link.
        mesh.ui.require_member=true;
    }
    let mut lookup: Option<tokio::task::JoinHandle<()>> = None;
    if persistent && !mesh.ui.require_member {
        mesh.publish()?;
        if udp && let Some(addr) = hint {
            let probe = mesh.net.clone();
            tokio::spawn(async move {
                if let Ok(Ok(list)) = timeout(
                    Duration::from_secs(3),
                    dht::Directory::verify_contact(&probe.ep, &probe.ticket.0, addr),
                )
                .await
                {
                    let _ = probe.bus.send(Incoming::Found(list.addresses)).await;
                }
            });
        }
    } else if joining && udp && !reopen_legacy {
        let probe = mesh.net.clone();
        let discover = async move {
            let ep = probe.ep;
            // The isolated test has all clients on one PC. Suppress the LAN shortcut.
            #[cfg(test)]
            if public_network {
                bail!("Test bez přímé trasy");
            }
            if ticket.direct() {
                if let Some(addr) = hint
                    && let Ok(Ok(list)) = timeout(
                        Duration::from_secs(3),
                        dht::Directory::verify_contact(&ep, &ticket.0, addr),
                    )
                    .await
                {
                    return Ok(list);
                }
                if public_network {
                    return probe.directory.find(&ep, ticket, true).await;
                }
                let mut changes = autonet::Monitor::start();
                loop {
                    tokio::select! {
                        result=probe.directory.find(&ep,ticket.clone(),true)=>return result,
                        _=changes.changed()=>{
                            probe.directory.refresh();
                            ep.network_change().await;
                        }
                    }
                }
            } else {
                continuity::discover(&ep, ticket).await
            }
        };
        if public_network || mesh.membership.book.is_some() {
            let bus = mesh.net.bus.clone();
            let task = tokio::spawn(async move {
                if let Ok(list) = discover.await {
                    let _ = bus.send(Incoming::Found(list.addresses)).await;
                }
            });
            if mesh.membership.book.is_some() {
                lookup = Some(task);
            }
        } else {
            let list = tokio::select! {_=&mut stop=>return Ok(()),list=discover=>list?};
            mesh.learn(list.addresses);
        }
    } else if !joining && !mesh.ui.require_member {
        mesh.publish()?;
    }
    let video_events = mesh.ui.metrics.clone();
    let mut video_tick = tokio::time::interval(Duration::from_millis(16));
    video_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut seek = Instant::now() + Duration::from_millis(if cfg!(test) { 600 } else { 0 });
    let mut last_count = 0;
    let mut refresh = Instant::now() + Duration::from_secs(4);
    let mut deadline = Instant::now() + member_gate::deadline(&mesh.net.ticket,if public_network { 65 } else { 15 });
    let mut rescan = false;
    let mut job: Option<tokio::task::JoinHandle<Result<()>>> = None;
    let mut groups: Option<tokio::task::JoinHandle<Result<()>>> = None;
    let (available, group_ready) = watch::channel(false);
    let mut next = Instant::now()
        + Duration::from_secs(if joining && udp && (fixed || !cfg!(test)) {
            if fixed || seeded { 5 } else { 10 }
        } else {
            0
        });
    let mut group_start = next;
    if public_network && !fixed {
        next += Duration::from_secs(if cfg!(test) { 5 } else { 16 });
    }
    let (connected, active) = watch::channel(BTreeSet::new());
    let mut resume = None;
    let mut measured = Instant::now();
    let mut rotated = false;
    let mut applied = MediaIntent::default();
    let mut stale_inputs = 0usize;
    loop {
        let lease = mesh.check_member_expiry()?;
        let desired = *mesh.ui.media.borrow_and_update();
        if desired != applied {
            // A lock may have been cleared before this worker ran. Discard
            // pre-lock media from the bounded FIFO even if a new call starts
            // immediately. Still process chat and storage work in sequence.
            if desired.lock_epoch != applied.lock_epoch || desired.locked != applied.locked {
                mesh.clear_file_sources();
                stale_inputs = cmd.len();
            }
            mesh.apply_media(applied, desired);
            applied = desired;
        }
        tokio::select! {
            _=&mut stop=>break,
            Ok(())=mesh.ui.media.changed()=>{},
            _=async { if let Some(t) = lease { tokio::time::sleep_until(t).await; } }, if lease.is_some()=>continue,
            _=monitor.changed()=>{
                // Preserve authenticated connections, media, room identity and
                // the archive. Re-evaluate only address-dependent operations.
                let now = Instant::now();
                mesh.route_changed(now);
                if let Some(task) = lookup.take() { task.abort(); }
                if !fixed && !mesh.peers.values().any(|p|p.volunteer) && let Some(task)=job.take(){task.abort();}
                rescan = true;
                seek = now + Duration::from_millis(rand::random_range(300..1100));
                refresh = now;
                next = now + Duration::from_secs(3);
                group_start = now;
                if mesh.published.is_none() {
                    deadline = now + member_gate::deadline(&mesh.net.ticket,if public_network {65} else {36});
                }
            }
            Some(incoming)=ep.accept(), if udp || !mesh.net.ticket.direct()=>{
                let net=mesh.net.clone();
                let roster=mesh.published.as_ref().filter(|_|mesh.membership.book.as_ref().is_none_or(|b|b.owner==mesh.archive.public())).map(|tx|tx.subscribe());
                let server=mesh.advert.as_ref().map(|a|a.server.clone());
                tokio::spawn(async move{
                    let _=timeout(member_gate::deadline(&net.ticket,10),async {
                        let conn=incoming.await?;
                        if conn.alpn()==gossip::PROTOCOL {
                            return server.context("Soukromá místnost")?.answer(conn).await;
                        }
                        if conn.alpn()==dht::PROTOCOL {
                            let list=roster.context("Neaktivní místnost")?.borrow().clone();
                            return continuity::answer(conn,net.ticket.0,list).await;
                        }
                        net.handshake(conn,false,false).await
                    }).await;
                });
            }
            Some(incoming)=async{match &inner{Some(e)=>e.accept().await,None=>std::future::pending().await}}=>{
                let net=mesh.net.clone();
                tokio::spawn(async move{
                    let _=timeout(member_gate::deadline(&net.ticket,8),async{
                        net.handshake(incoming.await?,false,true).await
                    }).await;
                });
            }
            Some(item)=packets.recv()=>{
                if let Some(h)=mesh.hub.as_mut(){h.traffic(mesh.me,&mesh.peers,item);}
            }
            Some(input)=cmd.recv()=>{
                let stale = stale_inputs != 0;
                stale_inputs = stale_inputs.saturating_sub(1);
                if input.starts_or_carries_media() &&
                    (stale || applied.locked || mesh.ui.media.borrow().lock_epoch != applied.lock_epoch) {
                    continue;
                }
                match input {
                    Input::Rotate(request)=>{
                        if mesh.net.ticket.anchor().is_some() {
                            mesh.chat_error("Přístup mění vlastník v nabídce Členství a zařízení.");
                            continue;
                        }
                        if mesh.custom.unsaved(){
                            mesh.chat_error("Před změnou přístupu dokonči zápis nastavení.");
                            continue;
                        }
                        if mesh.custom.view.owner()!=Some(mesh.archive.public()) {
                            mesh.chat_error("Přístup může změnit jen ověřený vlastník místnosti.");
                            continue;
                        }
                        ensure!(mesh.ui.remember||cfg!(test),"Nejdřív ulož místnost.");
                        if let Some(new)=request.transfer {
                            ensure!(mesh.peers.values().any(|p|p.joined && p.chat.key==new.ed) &&
                                hybrid::fingerprint(&new.ed)==Some(new.fp),"Nový vlastník již není připojený.");
                        }
                        ensure!(!mesh.peers.values().any(|p|p.chat.synchronizing()),"Nejdřív dokonči synchronizaci historie.");
                        cmd.close();
                        let (next,seal)=epoch::rotate(&mesh.net.ticket,&mut mesh.archive,request)?;
                        rotated=true;
                        if mesh.net.ticket.access().is_some(){
                            mesh.all(Wire::Retired(Box::new(seal)));
                            tokio::time::sleep(Duration::from_millis(350)).await;
                        }
                        let _=mesh.ui.events.try_send(Output::Rotated(next.code()?));
                        crate::wake_background();
                        break;
                    }
                    other=>mesh.input(other),
                }
            },
            _=video_tick.tick(),if mesh.room.sharing.is_some()=> mesh.video_tick(true),
            _=video_events.video.changed.notified(),if mesh.room.sharing==Some(mesh.me)=>mesh.video_tick(false),
            Some(data)=rx.recv()=>mesh.incoming(data)?,
            _=tick.tick()=>{
                mesh.expire_names();
                mesh.flush_names();
                mesh.flush_avatars();
                mesh.flush_custom();
                mesh.member_tick()?;
                mesh.moderation_tick()?;
                if mesh.state_pending || mesh.refresh_security() {mesh.state();}
                let direct = mesh.net.ticket.direct();
                mesh.recover_links(Instant::now(), udp || !direct)?;
                // Old and new administration use the same rendezvous. A stale
                // announcement must not monopolize discovery before admission.
                let retry_entry = direct && joining && mesh.membership.book.is_some()
                    && mesh.published.is_none() && mesh.peers.is_empty()
                    && mesh.dialing.is_empty() && mesh.admission.pending.is_empty();
                let discover = retry_entry || reopen_legacy || ((persistent || mesh.recovery.interrupted) && mesh.published.is_some());
                if mesh.peers.len() < last_count && discover {
                    if let Some(task) = lookup.take() { task.abort(); }
                    seek = Instant::now() + Duration::from_millis(rand::random_range(0..600));
                }
                last_count = mesh.peers.len();
                if (udp || !direct) && (discover || rescan) && (mesh.ui.pair.is_none() || mesh.peers.is_empty()) && mesh.peers.len()+1<mesh.room.capacity.0 {
                    let now=Instant::now();
                    if now>=seek && lookup.as_ref().is_none_or(|t|t.is_finished()) {
                        rescan=false;
                        let probe=mesh.net.clone();
                        let mut known:Vec<_>=mesh.addresses().into_iter().map(|a|a.id).collect();
                        if retry_entry {
                            mesh.failed_contacts.retain(|_,when| when.elapsed()<Duration::from_secs(40));
                            known.extend(mesh.failed_contacts.keys().copied());
                        }
                        let full=mesh.peers.is_empty() || mesh.recovery.missing();
                        seek=now+Duration::from_secs(if cfg!(test){1}else if full{14+rand::random_range(0..8)}else{60+rand::random_range(0..30)});
                        lookup=Some(tokio::spawn(async move{
                            let find = async {
                                if direct {
                                    probe.directory.find_other(&probe.ep,probe.ticket.clone(),full,&known).await
                                } else {
                                    continuity::discover(&probe.ep,probe.ticket.clone()).await
                                }
                            };
                            if let Ok(Ok(list))=timeout(Duration::from_secs(if cfg!(test){2}else{36}),find).await{
                                let _=probe.bus.send(Incoming::Found(list.addresses)).await;
                            }
                        }));
                    }
                }
                mesh.relay_tick()?;
                mesh.sync_history();
                mesh.download();
                if measured.elapsed()>=Duration::from_secs(1){
                    mesh.sample_links(measured.elapsed());
                    measured=Instant::now();
                }
                if use_groups{
                    connected.send_replace(mesh.peers.iter().filter(|(_,peer)|peer.volunteer || !peer.quality.ready()).map(|(&id,_)|id).collect());
                    if groups.as_ref().is_some_and(|g|g.is_finished()){
                        let _=groups.take().unwrap().await;
                        available.send_replace(false);
                        group_start=Instant::now()+Duration::from_secs(5);
                        let _=mesh.ui.events.try_send(Output::Volunteer("Skupinový přenos se přerušil. Obnovuji spojení…".into()));
                    }
                    if groups.is_none() && Instant::now()>=group_start{
                        groups=Some(tokio::spawn(relay::tcp_run(mesh.net.clone(),mesh.ui.events.clone(),active.clone(),available.clone())));
                    }
                    if job.as_ref().is_some_and(|j|j.is_finished()){
                        let _=job.take().unwrap().await;
                        next=Instant::now()+Duration::from_secs(if cfg!(test){1}else{5});
                    }
                    if !mesh.peers.is_empty() {
                        if mesh.peers.values().any(|p|p.volunteer){
                            resume=Some(Instant::now()+Duration::from_secs(35));
                        }else{
                            if let Some(task)=job.take(){task.abort();}
                            resume=None;
                        }
                    }else if *group_ready.borrow(){
                        if let Some(task)=job.take(){task.abort();}
                    }else if udp && !fixed && job.is_none() && Instant::now()>=next{
                        let guest=if persistent && mesh.published.is_some() {rand::random::<bool>()}else{joining && (mesh.published.is_none() || resume.is_some_and(|t|t>Instant::now()))};
                        let events=mesh.ui.events.clone();
                        let _=events.try_send(Output::Volunteer(if guest{"Hledám připravenou cestu přes dobrovolný uzel…"}else{"Hledám dobrovolný uzel v DHT…"}.into()));
                        job=Some(tokio::spawn(relay::tunnel(mesh.net.clone(),guest,events)));
                    }
                }
                let mut missing=Vec::new();
                mesh.hints.retain(|_,(addr,after)| {
                    if *after>Instant::now(){true}else{missing.push(addr.clone());false}
                });
                missing.retain(|a|mesh.peers.values().any(|p|p.neighbors.contains(&id(a.id))));
                mesh.learn(missing);
                if !reopen_legacy && mesh.published.is_none() && Instant::now()>deadline{
                    if mesh.net.ticket.anchor().is_some(){bail!("Vstup se nepodařilo potvrdit. Vlastník musí být online a dostupný přes UDP.");}
                    if fixed{bail!("Připojení se nezdařilo. Zkontroluj stejnou adresu TCP uzlu BitWave 0.44.0 nebo novějšího u obou členů a dostupnost portu.");}
                    if public_network{bail!("Člen není dosažitelný. Při blokovaném UDP požádej člena o čerstvou pozvánku s funkčním TCP uzlem.");}
                    bail!("Členy místnosti se nepodařilo kontaktovat. Všichni členové potřebují BitWave 0.40.0 nebo novější se šifrováním obsahu.");
                }
                if mesh.proposal.as_ref().is_some_and(|p|p.deadline<Instant::now()){
                    mesh.cancel("Nepodařilo se potvrdit sdílení u všech členů.");
                    mesh.grant_next();
                }
                if Instant::now()>=refresh && let Some(tx)=&mesh.published{
                    let list=mesh.addresses();
                    tx.send_replace(mesh.public_roster(&list));
                    mesh.roster(list);
                    if mesh.hub.as_ref().is_some_and(|h|h.forwarded!=mesh.room.forwarded_bytes){mesh.state();}
                    refresh=Instant::now()+Duration::from_secs(4);
                }
            }
        }
    }
    // A close can race the last input already accepted by the UI.
    mesh.room.leave_share();
    cmd.close();
    while let Ok(input) = cmd.try_recv() {
        if !rotated
            && mesh.net.council.is_none()
            && mesh.archive.writable()
            && matches!(
                input,
                Input::Do(Action::Chat(_))
                    | Input::Change(_)
                    | Input::Image(_, _)
                    | Input::DraftImage { .. }
                    | Input::Avatar(_)
                    | Input::Revoke(_)
            )
        {
            mesh.input(input);
        }
    }
    if let Some(task) = lookup {
        task.abort();
    }
    if let Some(task) = groups {
        task.abort();
    }
    if let Some(task) = job {
        task.abort();
    }
    if let Some(mut ad) = mesh.advert.take() {
        ad.withdraw().await;
    }
    let _ = end_mapping.send(());
    if let Some(task) = mapping {
        let _ = timeout(Duration::from_millis(300), task).await;
    }
    drop(mesh.archive);
    drop(storage_guard);
    for peer in mesh.peers.values() {
        peer.link.conn.close(0u32.into(), b"left");
    }
    if let Some(inner) = inner
        && udp
    {
        inner.close().await;
    }
    ep.close().await;
    Ok(())
}
#[test]
fn voice_sequence_is_distinct_from_legacy_sender() {
    for id in [0, 1, 0x80000000, u32::MAX] {
        assert_eq!(voice_sequence(id, id), None);
        for n in [0, 1, 844, u16::MAX] {
            assert_eq!(voice_sequence(id, voice_tag(id, n)), Some(n));
        }
    }
}
