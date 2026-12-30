//! Public catalogue only. No chat identity, address, membership list or
//! private room code can be sent in these messages.
use super::public_rooms::Listing;
use super::*;
use iroh::{EndpointId, SecretKey, Signature};
use std::sync::Mutex;
use tokio::time::Instant;

pub(super) const PROTOCOL: &[u8] = b"bitwave/public/status/3";
pub(super) const TTL: i64 = 75_000;
pub(super) type Tag = nearby::Tag;
const DELTAS: usize = 3;
const MAX_PACKET: usize = 1536;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Announcement {
    pub listing: Listing,
    pub issuer: EndpointId,
    // Millisecond sequence is monotone per ephemeral issuer, including
    // concurrent LAN, DHT and live replies from this session.
    pub updated: i64,
    signature: Vec<u8>,
}
impl Announcement {
    fn payload(&self) -> Result<Vec<u8>> {
        let mut bytes = b"BitWave/public/announcement/v3\0".to_vec();
        bytes.extend(postcard::to_allocvec(&(
            &self.listing,
            self.issuer,
            self.updated,
        ))?);
        Ok(bytes)
    }
    pub(super) fn new(key: &SecretKey, listing: Listing, updated: i64) -> Result<Self> {
        let mut ad = Self {
            listing,
            issuer: key.public(),
            updated,
            signature: Vec::new(),
        };
        ad.signature = key.sign(&ad.payload()?).to_bytes().to_vec();
        Ok(ad)
    }
    pub(super) fn check(&self, now: i64) -> Result<Tag> {
        ensure!((now - TTL + 1..=now + 5_000).contains(&self.updated));
        ensure!(self.listing.capacity.valid() && self.listing.count as usize <= CAPACITY);
        let tag = nearby::tag(&self.listing.room.ticket()?);
        self.issuer.verify(
            &self.payload()?,
            &Signature::from_bytes(self.signature.as_slice().try_into()?),
        )?;
        Ok(tag)
    }
    pub(super) fn newer(&self, old: &Self) -> bool {
        // A departure only withdraws that endpoint's own listing.
        (self.listing.count != 0 || self.issuer == old.issuer) && self.updated > old.updated
    }
}
#[derive(Clone)]
pub(super) struct Source {
    ep: Endpoint,
    room: PublicRoom,
    roster: watch::Receiver<continuity::Roster>,
    clock: Arc<std::sync::atomic::AtomicI64>,
}
impl Source {
    pub(super) fn new(
        ep: Endpoint,
        room: PublicRoom,
        roster: watch::Receiver<continuity::Roster>,
    ) -> Self {
        Self {
            ep,
            room,
            roster,
            clock: Default::default(),
        }
    }
    pub(super) fn sign(&self, leaving: bool) -> Result<Announcement> {
        use std::sync::atomic::Ordering::Relaxed;
        let now = dht::millis()?;
        let old = self
            .clock
            .try_update(Relaxed, Relaxed, |last| Some(now.max(last + 1)))
            .unwrap();
        let occupancy = self.roster.borrow();
        Announcement::new(
            self.ep.secret_key(),
            Listing {
                room: self.room.clone(),
                count: if leaving {
                    0
                } else {
                    occupancy.addresses.len() as u8
                },
                capacity: occupancy.capacity,
            },
            now.max(old + 1),
        )
    }
}
#[derive(Default)]
pub(super) struct Pool {
    cache: BTreeMap<Tag, Announcement>,
    sent: BTreeMap<EndpointId, BTreeMap<Tag, i64>>,
    rates: BTreeMap<EndpointId, Instant>,
}
type Batch = [Option<Announcement>; DELTAS];
impl Pool {
    fn allow(&mut self, peer: EndpointId) -> bool {
        self.rates
            .retain(|_, t| t.elapsed() < Duration::from_secs(2));
        if self.rates.len() >= 32 || self.rates.contains_key(&peer) {
            return false;
        }
        self.rates.insert(peer, Instant::now());
        true
    }
    pub(super) fn accept(&mut self, ad: Announcement, now: i64) -> Option<Tag> {
        let tag = ad.check(now).ok()?;
        if self.cache.get(&tag).is_some_and(|old| !ad.newer(old)) {
            return None;
        }
        if self.cache.len() >= 128 && !self.cache.contains_key(&tag) {
            let oldest = *self.cache.iter().min_by_key(|(_, ad)| ad.updated)?.0;
            self.cache.remove(&oldest);
        }
        self.cache.insert(tag, ad);
        Some(tag)
    }
    fn deltas(&mut self, to: EndpointId, except: Tag, now: i64) -> Batch {
        self.cache.retain(|_, ad| ad.updated > now - TTL);
        if self.sent.len() >= 64 && !self.sent.contains_key(&to) {
            self.sent.pop_first();
        }
        let seen = self.sent.entry(to).or_default();
        seen.retain(|tag, _| self.cache.contains_key(tag));
        let mut entries: Vec<_> = self
            .cache
            .iter()
            .filter(|(tag, ad)| {
                **tag != except && ad.issuer != to && seen.get(*tag).is_none_or(|v| *v < ad.updated)
            })
            .collect();
        // Prefer unseen rooms, then recent changes. Never forward a stale
        // wrapper with a new timestamp.
        entries.sort_by_key(|(tag, ad)| (seen.contains_key(*tag), std::cmp::Reverse(ad.updated)));
        let mut iter = entries.into_iter();
        std::array::from_fn(|_| {
            let (&tag, ad) = iter.next()?;
            seen.insert(tag, ad.updated);
            Some(ad.clone())
        })
    }
}
#[derive(Serialize, Deserialize)]
struct Request {
    tag: Tag,
    nonce: [u8; 16],
    push: Batch,
}
#[derive(Serialize, Deserialize)]
struct Reply {
    nonce: [u8; 16],
    current: Announcement,
    pull: Batch,
}
async fn packet<T: DeserializeOwned>(recv: &mut RecvStream) -> Result<T> {
    let bytes = recv.read_to_end(MAX_PACKET).await?;
    let (value, tail) = postcard::take_from_bytes(&bytes)?;
    ensure!(tail.is_empty());
    Ok(value)
}
#[derive(Clone)]
pub(super) struct Server {
    source: Source,
    pub stop: watch::Sender<bool>,
    pool: Arc<Mutex<Pool>>,
    slots: Arc<tokio::sync::Semaphore>,
}
impl Server {
    pub(super) fn new(source: Source) -> Self {
        Self {
            source,
            pool: Default::default(),
            slots: Arc::new(tokio::sync::Semaphore::new(32)),
            stop: watch::channel(false).0,
        }
    }
    pub(super) async fn answer(&self, conn: Connection) -> Result<()> {
        let _slot = self.slots.try_acquire()?;
        let peer = conn.remote_id();
        ensure!(self.pool.lock().unwrap().allow(peer));
        let (mut send, mut recv) = conn.accept_bi().await?;
        let req: Request = packet(&mut recv).await?;
        ensure!(req.tag == nearby::tag(&self.source.room.ticket()?));
        let now = dht::millis()?;
        let pull = {
            let mut pool = self.pool.lock().unwrap();
            let pull = pool.deltas(peer, req.tag, now);
            for ad in req.push.into_iter().flatten() {
                pool.accept(ad, now);
            }
            pull
        };
        let mut roster = self.source.roster.clone();
        let mut leaving = self.stop.subscribe();
        ensure!(!*leaving.borrow());
        roster.borrow_and_update();
        let reply = Reply {
            nonce: req.nonce,
            current: self.source.sign(false)?,
            pull,
        };
        send.write_all(&postcard::to_allocvec(&reply)?).await?;
        send.finish()?;
        let _ = send.stopped().await;
        // Reuse the authenticated path for the first change between two
        // polls. No callback address, membership grant or extra dial.
        let until = Instant::now() + Duration::from_secs(6);
        loop {
            tokio::select! {
                _=conn.closed()=>return Ok(()),
                _=tokio::time::sleep_until(until)=>return Ok(()),
                _=leaving.changed()=>break,
                changed=roster.changed()=>{
                    if changed.is_err(){return Ok(());}
                    let latest = roster.borrow();
                    if latest.addresses.len() != reply.current.listing.count as usize || latest.capacity != reply.current.listing.capacity {break;}
                }
            }
        }
        let ad = self.source.sign(*leaving.borrow())?;
        let (mut out, _) = conn.open_bi().await?;
        out.write_all(&postcard::to_allocvec(&ad)?).await?;
        out.finish()?;
        let _ = out.stopped().await;
        Ok(())
    }
}
pub(super) async fn change(conn: &Connection, tag: Tag, since: i64) -> Result<Announcement> {
    let (_, mut input) = conn.accept_bi().await?;
    let ad: Announcement = packet(&mut input).await?;
    ensure!(
        ad.issuer == conn.remote_id() && ad.updated > since && ad.check(dht::millis()?)? == tag
    );
    Ok(ad)
}
pub(super) struct Observation {
    pub conn: Connection,
    pub current: Announcement,
    pub changes: Vec<Announcement>,
    pub contact: EndpointAddr,
    pub latency: Duration,
}
pub(super) async fn probe(
    ep: &Endpoint,
    contact: EndpointAddr,
    tag: Tag,
    pool: Arc<Mutex<Pool>>,
) -> Result<Observation> {
    let peer = contact.id;
    let conn = ep.connect(contact.clone(), PROTOCOL).await?;
    ensure!(conn.remote_id() == peer);
    let nonce = rand::random();
    let push = pool.lock().unwrap().deltas(peer, tag, dht::millis()?);
    let req = Request { tag, nonce, push };
    let (mut send, mut recv) = conn.open_bi().await?;
    let started = Instant::now();
    send.write_all(&postcard::to_allocvec(&req)?).await?;
    send.finish()?;
    let reply: Reply = packet(&mut recv).await?;
    let latency = started.elapsed();
    let now = dht::millis()?;
    ensure!(
        reply.nonce == nonce && reply.current.issuer == peer && reply.current.check(now)? == tag
    );
    ensure!(reply.current.listing.count > 0 && reply.current.updated >= now - 10_000);
    let mut pool = pool.lock().unwrap();
    pool.accept(reply.current.clone(), now);
    let changes = reply
        .pull
        .into_iter()
        .flatten()
        .filter(|a| pool.accept(a.clone(), now).is_some())
        .collect();
    Ok(Observation {
        conn,
        current: reply.current,
        changes,
        contact,
        latency,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn listing() -> Listing {
        Listing {
            room: PublicRoom {
                id: rand::random(),
                title: "Čajovna".into(),
                live_only: true,
            },
            count: 3,
            capacity: RoomCapacity(16),
        }
    }
    fn secret() -> SecretKey {
        SecretKey::from_bytes(&rand::random())
    }
    #[test]
    fn signatures_expiry_replay_and_departure() -> Result<()> {
        let now = dht::millis()?;
        let key = secret();
        let live = Announcement::new(&key, listing(), now)?;
        let mut pool = Pool::default();
        let tag = pool.accept(live.clone(), now).unwrap();
        assert!(pool.accept(live.clone(), now).is_none());
        let mut changed = live.clone();
        changed.listing.count = 10;
        assert!(changed.check(now).is_err());
        assert!(live.check(now + TTL).is_err());
        assert!(live.check(now - 6_000).is_err());
        let to = secret().public();
        assert!(pool.allow(to));
        assert!(!pool.allow(to));
        assert_eq!(pool.deltas(to, [0; 16], now).iter().flatten().count(), 1);
        assert!(pool.deltas(to, [0; 16], now).iter().all(Option::is_none));
        let mut gone = live.listing.clone();
        gone.count = 0;
        assert!(
            pool.accept(Announcement::new(&secret(), gone.clone(), now + 1)?, now)
                .is_none()
        );
        assert_eq!(
            pool.accept(Announcement::new(&key, gone, now + 2)?, now),
            Some(tag)
        );
        assert!(pool.accept(live, now).is_none());
        assert_eq!(
            pool.deltas(to, [0; 16], now)[0]
                .as_ref()
                .unwrap()
                .listing
                .count,
            0
        );
        Ok(())
    }
    async fn endpoint() -> Result<Endpoint> {
        Ok(security::endpoint(presets::Minimal)
            .relay_mode(iroh::RelayMode::Disabled)
            .bind_addr("127.0.0.1:0")?
            .alpns(vec![PROTOCOL.to_vec()])
            .bind()
            .await?)
    }
    #[tokio::test]
    async fn quic_status_and_push_pull_across_independent_browsers() -> Result<()> {
        let ep = endpoint().await?;
        let addr = EndpointAddr::new(ep.id()).with_ip_addr(
            ep.bound_sockets()
                .into_iter()
                .find(|a| a.is_ipv4())
                .unwrap(),
        );
        let room = listing().room;
        let tag = nearby::tag(&room.ticket()?);
        let (tx, rx) = watch::channel(continuity::Roster {
            addresses: vec![addr.clone()],
            capacity: RoomCapacity(16),
        });
        let server = Server::new(Source::new(ep.clone(), room, rx));
        let first = endpoint().await?;
        let second = endpoint().await?;
        let seed = listing();
        let pool = Arc::new(Mutex::new(Pool::default()));
        let now = dht::millis()?;
        pool.lock()
            .unwrap()
            .accept(Announcement::new(&secret(), seed.clone(), now)?, now);
        let serve = || async {
            let conn = ep.accept().await.context("closed")?.await?;
            server.answer(conn).await
        };
        let inspect = async {
            let reply = probe(&first, addr.clone(), tag, pool).await?;
            assert_eq!(reply.current.listing.count, 1);
            assert!(reply.changes.is_empty());
            tx.send_modify(|o| o.capacity = RoomCapacity(25));
            let update = change(&reply.conn, tag, reply.current.updated).await?;
            assert_eq!(update.listing.capacity, RoomCapacity(25));
            tx.send_modify(|o| o.addresses.push(first.addr()));
            Ok::<_, anyhow::Error>(())
        };
        timeout(Duration::from_secs(6), async {
            tokio::try_join!(serve(), inspect)
        })
        .await??;
        let observe = async {
            let reply = probe(&second, addr, tag, Default::default()).await?;
            assert_eq!(reply.current.listing.count, 2);
            server.stop.send_replace(true);
            let withdrawn = change(&reply.conn, tag, reply.current.updated).await?;
            assert_eq!(withdrawn.listing.count, 0);
            Ok::<_, anyhow::Error>(reply)
        };
        let (_, reply) = timeout(Duration::from_secs(6), async {
            tokio::try_join!(serve(), observe)
        })
        .await??;
        assert_eq!(reply.changes.len(), 1);
        assert_eq!(reply.changes[0].listing, seed);
        Ok(())
    }
}
