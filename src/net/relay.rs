//! One-hop fallback for members of a single room. A second QUIC endpoint
//! authenticates the same identities and has ONLY this in-memory transport.
//! Forwarding accepts opaque packets addressed only to connected members.
use super::*;
#[path = "tcp_mesh.rs"]
mod tcp_mesh;
use iroh::{
    TransportAddr,
    endpoint::transports::{CustomEndpoint, CustomSender, CustomTransport, RecvInfo, Transmit},
};
use iroh_base::CustomAddr;
use std::{
    io,
    sync::Mutex,
    task::{Context as Cx, Poll, ready},
};
pub(super) use tcp_mesh::run as tcp_run;

const KIND: u64 = 0x4f5a5231;
const MAGIC: &[u8; 4] = RELAY_PREFIX;
const OFFER: u8 = 0;
const PASS: u8 = 1;
const DELIVER: u8 = 2;
// The outer receiver accepts datagrams of at most 1016 bytes.
const OFFER_PAGE: usize = (1016 - 5) / 32;
const FIRST_PAGE: u8 = 3;
const LAST_PAGE: u8 = FIRST_PAGE + (CAPACITY - 1).div_ceil(OFFER_PAGE) as u8 - 1;
// Even a 1200-byte QUIC Initial won't fit in one outer QUIC datagram.
const PIECE: usize = 1000;
const HEADER: usize = 16;
const RATE: usize = 6_000_000;
const RETRY: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 20 });
const GRACE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });
const ALIVE: Duration = Duration::from_secs(8);
pub(super) const ALPN: &[u8] = b"bitwave/peer-relay/e2ee/6";

fn addr(who: Id) -> CustomAddr {
    CustomAddr::from_parts(KIND, &who.to_be_bytes())
}
fn target(a: &CustomAddr) -> Option<Id> {
    if a.id() != KIND {
        return None;
    }
    Some(Id::from_be_bytes(a.data().try_into().ok()?))
}
type Datagram = (Id, Vec<u8>);
#[derive(Debug)]
pub(super) enum Traffic {
    Outer(Id, u64, Vec<u8>),
    Inner(Id, Vec<u8>),
}

#[derive(Debug)]
struct Transport {
    me: Id,
    send: mpsc::Sender<Traffic>,
    receiver: Mutex<Option<mpsc::Receiver<Datagram>>>,
}
#[derive(Debug)]
struct Port {
    me: Id,
    local: n0_watcher::Watchable<Vec<CustomAddr>>,
    sender: mpsc::Sender<Traffic>,
    receiver: mpsc::Receiver<Datagram>,
}
#[derive(Debug)]
struct Sender(mpsc::Sender<Traffic>);
impl CustomTransport for Transport {
    fn bind(&self) -> io::Result<Box<dyn CustomEndpoint>> {
        let receiver = self
            .receiver
            .lock()
            .unwrap()
            .take()
            .ok_or(io::ErrorKind::AlreadyExists)?;
        Ok(Box::new(Port {
            me: self.me,
            local: n0_watcher::Watchable::new(vec![addr(self.me)]),
            sender: self.send.clone(),
            receiver,
        }))
    }
}
impl CustomSender for Sender {
    fn is_valid_send_addr(&self, a: &CustomAddr) -> bool {
        target(a).is_some()
    }
    fn poll_send(
        &self,
        _: &mut Cx<'_>,
        dst: &CustomAddr,
        _: Option<&CustomAddr>,
        tx: &Transmit<'_>,
    ) -> Poll<io::Result<()>> {
        let Some(who) = target(dst) else {
            return Poll::Ready(Err(io::ErrorKind::InvalidInput.into()));
        };
        if tx.contents.len() <= PIECE * 2 {
            // Bounded like a UDP queue. The inner QUIC handles loss.
            let _ = self.0.try_send(Traffic::Inner(who, tx.contents.to_vec()));
        }
        Poll::Ready(Ok(()))
    }
}
impl CustomEndpoint for Port {
    fn watch_local_addrs(&self) -> n0_watcher::Direct<Vec<CustomAddr>> {
        self.local.watch()
    }
    fn create_sender(&self) -> Arc<dyn CustomSender> {
        Arc::new(Sender(self.sender.clone()))
    }
    fn poll_recv(
        &mut self,
        cx: &mut Cx<'_>,
        bufs: &mut [io::IoSliceMut<'_>],
        metas: &mut [noq_udp::RecvMeta],
        infos: &mut [RecvInfo],
    ) -> Poll<io::Result<usize>> {
        loop {
            let Some((from, bytes)) = ready!(self.receiver.poll_recv(cx)) else {
                return Poll::Pending;
            };
            let n = bytes.len();
            if n > bufs[0].len() {
                continue;
            }
            bufs[0][..n].copy_from_slice(&bytes);
            infos[0] = RecvInfo::new(addr(from), Some(addr(self.me)));
            metas[0] = Default::default();
            metas[0].len = n;
            metas[0].stride = n;
            return Poll::Ready(Ok(1));
        }
    }
}

pub(super) async fn bind(ep: &Endpoint, send: mpsc::Sender<Traffic>) -> Result<(Endpoint, Hub)> {
    bind_protocol(ep.secret_key().clone(), send, ALPN).await
}
pub(super) async fn bind_protocol(
    key: iroh::SecretKey,
    send: mpsc::Sender<Traffic>,
    alpn: &[u8],
) -> Result<(Endpoint, Hub)> {
    let (tx, rx) = mpsc::channel(512);
    let transport = Transport {
        me: id(key.public()),
        send,
        receiver: Mutex::new(Some(rx)),
    };
    let inner = security::endpoint(presets::Minimal)
        .clear_ip_transports()
        .clear_relay_transports()
        .secret_key(key)
        .alpns(vec![alpn.to_vec()])
        .add_custom_transport(Arc::new(transport))
        .bind()
        .await?;
    ensure!(inner.bound_sockets().is_empty() && inner.addr().relay_urls().next().is_none());
    Ok((
        inner,
        Hub {
            tx,
            enabled: true,
            next_offer: Instant::now(),
            next_punch: Instant::now(),
            offers: Default::default(),
            routes: Default::default(),
            retry: Default::default(),
            orphans: Default::default(),
            seq: rand::random(),
            parts: Default::default(),
            budget: RATE,
            window: Instant::now(),
            forwarded: 0,
        },
    ))
}

#[derive(Default)]
struct Offer {
    pages: BTreeMap<u8, (Instant, Vec<EndpointId>)>,
}
impl Offer {
    fn members(&self) -> impl Iterator<Item = &EndpointId> {
        self.pages.values().flat_map(|(_, ids)| ids)
    }
    fn update(&mut self, kind: u8, ids: Vec<EndpointId>) {
        if kind == OFFER {
            self.pages.clear();
        } else {
            self.pages.remove(&OFFER);
        }
        self.pages.insert(kind, (Instant::now(), ids));
    }
}

fn offer_packets(ids: &[EndpointId]) -> Vec<Vec<u8>> {
    let count = ids.len().div_ceil(OFFER_PAGE).max(1);
    (0..count)
        .map(|page| {
            let mut msg = MAGIC.to_vec();
            msg.push(if count == 1 {
                OFFER
            } else {
                FIRST_PAGE + page as u8
            });
            for id in ids.iter().skip(page * OFFER_PAGE).take(OFFER_PAGE) {
                msg.extend_from_slice(id.as_bytes());
            }
            msg
        })
        .collect()
}
struct RouteInfo {
    via: Id,
    remote: EndpointId,
    since: Instant,
}
struct Half {
    at: Instant,
    index: u8,
    total: usize,
    data: Vec<u8>,
}
pub(super) struct Hub {
    tx: mpsc::Sender<Datagram>,
    enabled: bool,
    next_offer: Instant,
    next_punch: Instant,
    offers: BTreeMap<Id, Offer>,
    routes: BTreeMap<Id, RouteInfo>,
    retry: BTreeMap<Id, Instant>,
    orphans: BTreeMap<Id, Instant>,
    seq: u32,
    parts: BTreeMap<(Id, u32), Half>,
    budget: usize,
    window: Instant,
    pub(super) forwarded: u64,
}

fn wire_len(n: usize) -> usize {
    let size = HEADER + n;
    // Leave legacy microphone and application audio packet sizes unambiguous.
    size + usize::from(
        size == crate::audio::opus::LEGACY + 4 || size == crate::app_sound::LEGACY + 4,
    )
}
fn fragment(who: Id, seq: u32, packet: &[u8], index: usize) -> Vec<u8> {
    let data = &packet[index * PIECE..packet.len().min((index + 1) * PIECE)];
    let mut buf = Vec::with_capacity(wire_len(data.len()));
    buf.extend_from_slice(MAGIC);
    buf.push(PASS);
    buf.extend_from_slice(&who.to_be_bytes());
    buf.extend_from_slice(&seq.to_be_bytes());
    buf.extend_from_slice(&(packet.len() as u16).to_be_bytes());
    buf.push(index as u8);
    buf.extend_from_slice(data);
    buf.resize(wire_len(data.len()), 0);
    buf
}

struct Part<'a> {
    who: Id,
    seq: u32,
    total: usize,
    index: u8,
    data: &'a [u8],
}
fn parse(b: &[u8]) -> Option<Part<'_>> {
    if b.len() < HEADER || !b.starts_with(MAGIC) || !matches!(b[4], PASS | DELIVER) {
        return None;
    }
    let total = u16::from_be_bytes(b[13..15].try_into().ok()?) as usize;
    let index = b[15];
    let start = index as usize * PIECE;
    if !(16..=2 * PIECE).contains(&total) || start >= total {
        return None;
    }
    let n = PIECE.min(total - start);
    if b.len() != wire_len(n) {
        return None;
    }
    Some(Part {
        who: Id::from_be_bytes(b[5..9].try_into().ok()?),
        seq: u32::from_be_bytes(b[9..13].try_into().ok()?),
        total,
        index,
        data: &b[HEADER..HEADER + n],
    })
}

fn direct(peers: &BTreeMap<Id, Peer>, who: Id) -> Option<&Peer> {
    peers.get(&who).filter(|p| p.joined && !p.relayed)
}

impl Hub {
    pub(super) fn enable(&mut self, on: bool) {
        self.enabled = on;
        self.next_offer = Instant::now();
    }
    pub(super) fn forget(&mut self, who: Id) {
        self.offers.remove(&who);
        self.retry.remove(&who);
        self.orphans.remove(&who);
        self.routes.retain(|_, r| r.via != who);
        self.next_offer = Instant::now();
    }
    pub(super) fn verified_via(&self, remote: EndpointId) -> Option<Id> {
        self.routes
            .get(&id(remote))
            .filter(|r| r.remote == remote)
            .map(|r| r.via)
    }
    fn via(&self, who: Id) -> Option<Id> {
        self.routes.get(&who).map(|r| r.via)
    }
    pub(super) fn traffic(&mut self, me: Id, peers: &BTreeMap<Id, Peer>, item: Traffic) {
        match item {
            Traffic::Inner(who, bytes) => {
                if direct(peers, who).is_some() || bytes.len() < 16 {
                    return;
                }
                let Some(via) = self.via(who).and_then(|h| direct(peers, h)) else {
                    return;
                };
                self.seq = self.seq.wrapping_add(1);
                for i in 0..bytes.len().div_ceil(PIECE) {
                    let _ = via
                        .link
                        .conn
                        .send_datagram(fragment(who, self.seq, &bytes, i).into());
                }
            }
            Traffic::Outer(from, serial, mut buf) => {
                if !direct(peers, from).is_some_and(|p| p.serial == serial)
                    || buf.len() < 5
                    || !buf.starts_with(MAGIC)
                {
                    return;
                }
                if matches!(buf[4], OFFER | FIRST_PAGE..=LAST_PAGE) {
                    if buf.len() > 5 + 32 * OFFER_PAGE || !(buf.len() - 5).is_multiple_of(32) {
                        return;
                    }
                    let members = buf[5..]
                        .as_chunks::<32>()
                        .0
                        .iter()
                        .filter_map(|b| EndpointId::from_bytes(b).ok())
                        .collect();
                    self.offers.entry(from).or_default().update(buf[4], members);
                    return;
                }
                let Some(part) = parse(&buf) else { return };
                let who = part.who;
                if who == from || who == me {
                    return;
                }
                if buf[4] == PASS {
                    // Rewrite the sender using the authenticated incoming link.
                    // DELIVER packets terminate at the next hop, unconditionally.
                    if !self.enabled
                        || !self.offers.contains_key(&who)
                        || !self.offers.contains_key(&from)
                    {
                        return;
                    }
                    let Some(to) = direct(peers, who) else { return };
                    if self.window.elapsed() >= Duration::from_secs(1) {
                        self.budget = RATE;
                        self.window = Instant::now();
                    }
                    if buf.len() > self.budget {
                        return;
                    }
                    self.budget -= buf.len();
                    buf[4] = DELIVER;
                    buf[5..9].copy_from_slice(&from.to_be_bytes());
                    let len = buf.len();
                    if to.link.conn.send_datagram(buf.into()).is_ok() {
                        self.forwarded += len as u64;
                    }
                } else if direct(peers, who).is_none()
                    && self
                        .offers
                        .get(&from)
                        .is_some_and(|o| o.members().any(|e| id(*e) == who))
                {
                    self.accept_part(part);
                }
            }
        }
    }
    fn accept_part(&mut self, part: Part<'_>) {
        let Part {
            who,
            seq,
            total,
            index,
            data,
        } = part;
        let bytes = if total <= PIECE {
            data.to_vec()
        } else if let Some(other) = self.parts.remove(&(who, seq)) {
            if other.total != total
                || other.index == index
                || other.at.elapsed() > Duration::from_secs(2)
            {
                return;
            }
            if index == 0 {
                [data, &other.data].concat()
            } else {
                [&other.data[..], data].concat()
            }
        } else {
            if self.parts.len() < 256 {
                self.parts.insert(
                    (who, seq),
                    Half {
                        at: Instant::now(),
                        total,
                        index,
                        data: data.to_vec(),
                    },
                );
            }
            return;
        };
        let _ = self.tx.try_send((who, bytes));
    }

    fn refresh(&mut self, me: Id, peers: &BTreeMap<Id, Peer>, now: Instant) {
        self.parts
            .retain(|_, part| part.at.elapsed() < Duration::from_secs(2));
        self.offers.retain(|h, o| {
            o.pages.retain(|_, (seen, _)| seen.elapsed() < ALIVE);
            direct(peers, *h).is_some() && !o.pages.is_empty()
        });
        if now >= self.next_offer {
            let ids: Vec<_> = peers
                .iter()
                .filter(|(who, p)| {
                    self.enabled && p.joined && !p.relayed && self.offers.contains_key(*who)
                })
                .map(|(_, p)| p.address.id)
                .collect();
            let packets = offer_packets(&ids);
            for p in peers.values().filter(|p| p.joined && !p.relayed) {
                for msg in &packets {
                    let _ = p.link.conn.send_datagram(msg.clone().into());
                }
            }
            self.next_offer = now + Duration::from_secs(2);
        }
        let mut choices = BTreeMap::<Id, Vec<(Id, EndpointId)>>::new();
        for (&h, offer) in &self.offers {
            let Some(helper) = direct(peers, h) else {
                continue;
            };
            for &remote in offer.members() {
                let who = id(remote);
                if who != me
                    && helper.neighbors.contains(&who)
                    && direct(peers, who).is_none()
                    && peers.get(&who).is_none_or(|p| p.address.id == remote)
                {
                    choices.entry(who).or_default().push((h, remote));
                }
            }
        }
        self.routes.retain(|who, r| {
            choices
                .get(who)
                .is_some_and(|c| c.contains(&(r.via, r.remote)))
        });
        for (who, candidates) in choices {
            let score = |via: Id| peers[&via].quality.path_cost(who);
            let &(via, remote) = candidates
                .iter()
                .min_by_key(|(via, _)| (score(*via), *via))
                .unwrap();
            let route = self.routes.entry(who).or_insert(RouteInfo {
                via,
                remote,
                since: now,
            });
            // Keep a live route across small measurement fluctuations.
            if remote == route.remote
                && now.duration_since(route.since) > Duration::from_secs(8)
                && score(via) + 25 < score(route.via) * 4 / 5
            {
                route.via = via;
                route.since = now;
            }
        }
        self.retry.retain(|who, _| self.routes.contains_key(who));
        self.orphans.retain(|who, _| {
            peers.get(who).is_some_and(|p| p.relayed) && !self.routes.contains_key(who)
        });
    }
}

impl Mesh {
    pub(super) fn relay_tick(&mut self) -> Result<()> {
        let Some(hub) = self.hub.as_mut() else {
            return Ok(());
        };
        let now = Instant::now();
        hub.refresh(self.me, &self.peers, now);
        let mut changed = false;
        // Both sides refresh the opening, even though only one dials.
        let punch = now >= hub.next_punch;
        if punch {
            hub.next_punch = now + Duration::from_secs(8);
        }
        let mut lost = Vec::new();
        for (&who, peer) in &mut self.peers {
            if !peer.relayed {
                continue;
            }
            if punch {
                self.net.directory.punch_peer(&peer.address);
            }
            if peer.volunteer {
                if self.me < who
                    && now >= peer.next_direct
                    && !self.net.ep.bound_sockets().is_empty()
                    && self.dialing.insert(who)
                {
                    self.net.dial(peer.address.clone());
                    peer.next_direct = now + RETRY;
                }
                continue;
            }
            if let Some(via) = hub.via(who) {
                let member = self.room.members.get_mut(&who).unwrap();
                changed |= member.via != Some(via) || !member.hybrid;
                member.via = Some(via);
            } else {
                changed |= self.room.members[&who].hybrid;
                if !hub.orphans.contains_key(&who) && self.dialing.insert(who) {
                    self.net.dial(peer.address.clone());
                }
                if hub.orphans.entry(who).or_insert(now).elapsed() > Duration::from_secs(5) {
                    lost.push(who);
                }
            }
        }
        for (&who, r) in &hub.routes {
            if self.me >= who
                || r.since.elapsed() < GRACE
                || hub.retry.get(&who).is_some_and(|t| *t > now)
            {
                continue;
            }
            if let Some(peer) = self.peers.get(&who) {
                if peer.relayed && !peer.volunteer && self.dialing.insert(who) {
                    self.net.dial(peer.address.clone());
                    hub.retry.insert(who, now + RETRY);
                }
            } else if self.room.members.len() < self.room.capacity.0 {
                let net = self.net.clone();
                let remote = r.remote;
                hub.retry.insert(
                    who,
                    now + Duration::from_secs(if cfg!(test) { 3 } else { 10 }),
                );
                tokio::spawn(async move {
                    let Some(inner) = &net.inner else { return };
                    let target =
                        EndpointAddr::from_parts(remote, [TransportAddr::Custom(addr(who))]);
                    let _ = timeout(Duration::from_secs(8), async {
                        let conn = inner.connect(target, ALPN).await?;
                        net.handshake(conn, true, true).await
                    })
                    .await;
                });
            }
        }
        for who in lost {
            self.lost(who)?;
        }
        if changed {
            self.state();
        }
        Ok(())
    }
}

// The outer socket sees only length-prefixed encrypted QUIC packets. No
// roster or profile is exchanged until QUIC verifies the expected identity.
pub(super) async fn tunnel(
    net: Network,
    guest: bool,
    events: stdq::SyncSender<Output>,
) -> Result<()> {
    let (socket, other) = if guest {
        volunteer::guest(&net.directory, &net.ticket.0, net.ep.id()).await?
    } else {
        volunteer::owner(&net.directory, &net.ticket.0, net.ep.id(), &events).await?
    };
    let who = id(other);
    let (send, mut recv) = mpsc::channel(512);
    let (ep, hub) = bind_protocol(net.ep.secret_key().clone(), send, volunteer::TUNNEL).await?;
    let (mut rx, mut tx) = tokio::io::split(socket);
    let up = async {
        while let Some(item) = recv.recv().await {
            if let Traffic::Inner(dest, data) = item
                && dest == who
            {
                volunteer::send(&mut tx, &data).await?;
            }
        }
        bail!("Konec spojení")
    };
    let down = async {
        loop {
            let bytes = volunteer::recv(&mut rx).await?;
            hub.tx
                .send((who, bytes))
                .await
                .map_err(|_| anyhow::anyhow!("Spojení uzavřeno"))?;
        }
    };
    let session = async {
        let conn = timeout(Duration::from_secs(12), async {
            let conn = if guest {
                let target = EndpointAddr::from_parts(other, [TransportAddr::Custom(addr(who))]);
                ep.connect(target, volunteer::TUNNEL).await?
            } else {
                ep.accept().await.context("Spojení selhalo")?.await?
            };
            ensure!(conn.remote_id() == other);
            net.handshake(conn.clone(), guest, true).await?;
            Ok::<_, anyhow::Error>(conn)
        })
        .await??;
        conn.closed().await;
        Ok(())
    };
    let result = tokio::select! {r=up=>r,r=down=>r,r=session=>r};
    ep.close().await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn large_relay_offers_fit_even_when_pages_arrive_out_of_order() {
        let ids: Vec<_> = (1..CAPACITY)
            .map(|n| iroh::SecretKey::from_bytes(&[n as u8; 32]).public())
            .collect();
        let mut offer = Offer::default();
        for packet in offer_packets(&ids).into_iter().rev() {
            assert!(packet.len() <= 1016);
            assert!((FIRST_PAGE..=LAST_PAGE).contains(&packet[4]));
            offer.update(
                packet[4],
                packet[5..]
                    .as_chunks::<32>()
                    .0
                    .iter()
                    .map(|b| EndpointId::from_bytes(b).unwrap())
                    .collect(),
            );
        }
        assert!(offer.members().eq(&ids));
        offer.update(OFFER, Vec::new());
        assert_eq!(offer.members().count(), 0);
    }
    #[test]
    fn bounded_packets_do_not_overlap_audio() {
        for n in 16..=2 * PIECE {
            let bytes = vec![42; n];
            for index in 0..n.div_ceil(PIECE) {
                let mut packet = fragment(3, 10, &bytes, index);
                assert!(packet.len() <= 1016);
                assert!(
                    ![crate::audio::opus::LEGACY + 4, crate::app_sound::LEGACY + 4]
                        .contains(&packet.len())
                );
                assert_eq!(parse(&packet).unwrap().total, n);
                packet[15] = 3;
                assert!(parse(&packet).is_none());
            }
        }
    }
}
