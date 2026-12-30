use super::*;
use iroh::{EndpointId, SecretKey};
use ring::hmac;
use std::net::Ipv4Addr;
use tokio::{net::UdpSocket, time::sleep};

// Discovery probes the first ranks. Each reply contains the whole roster.
pub(super) const DISCOVERY_SLOTS: usize = 10;
// Keep the address vector first for older clients. The capacity here is
// advisory for browsing. Admission uses only the signed room settings.
#[derive(Clone, Serialize)]
pub(super) struct Roster {
    pub addresses: Vec<EndpointAddr>,
    pub capacity: RoomCapacity,
}

impl Roster {
    pub fn rank(&self) -> usize {
        self.addresses
            .iter()
            .filter(|a| a.id < self.addresses[0].id)
            .count()
    }
    fn decode(bytes: &[u8]) -> Result<Self> {
        let (addresses, tail) = postcard::take_from_bytes::<Vec<EndpointAddr>>(bytes)?;
        ensure!((1..=CAPACITY).contains(&addresses.len()));
        let capacity = if tail.is_empty() {
            RoomCapacity(10) // Legacy responder.
        } else {
            let (n, rest) = postcard::take_from_bytes::<RoomCapacity>(tail)?;
            ensure!(rest.is_empty() && n.valid());
            n
        };
        Ok(Self {
            addresses,
            capacity,
        })
    }
}
const LOOKUP: &[u8] = b"ozvena/discovery/4";

pub(super) fn tag(key: &Key, data: &[u8]) -> [u8; 32] {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), data)
        .as_ref()
        .try_into()
        .unwrap()
}

pub(super) fn verify(key: &Key, data: &[u8], mac: &[u8]) -> Result<()> {
    hmac::verify(&hmac::Key::new(hmac::HMAC_SHA256, key), data, mac)
        .map_err(|_| anyhow::anyhow!("Neplatná pozvánka."))
}

// These disposable discovery addresses never identify participants.
// Each personal QUIC endpoint has its own independent secret.
fn slot(key: &Key, n: usize) -> SecretKey {
    let mut label = LOOKUP.to_vec();
    label.push(n as u8);
    SecretKey::from_bytes(&tag(key, &label))
}

// The invite may point at a machine that has already left. On a LAN a
// single-hop multicast query locates the new UDP port even without DNS.
// Only the public room ID is sent. QUIC authenticates it before Hello.
const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 82, 31);
fn local_port(id: EndpointId) -> u16 {
    let b = id.as_bytes();
    33000 + u16::from_be_bytes([b[0], b[1]]) % 15000
}

async fn answer_local(
    id: EndpointId,
    port: u16,
    key: Key,
    roster: watch::Receiver<Roster>,
) -> std::io::Result<()> {
    let mut network = autonet::Monitor::start();
    // Two members can briefly own the same rank while the old roster's
    // listener is being retired. Retry within the local lookup window
    // before backing off on persistent bind errors.
    let initial = Duration::from_millis(50);
    let mut delay = initial;
    loop {
        let start = std::time::Instant::now();
        tokio::select! {
            _ = network.changed() => {
                delay = initial;
                continue;
            }
            _ = answer_on_interface(id, port, key, &roster) => {}
        }
        if roster.has_changed().is_err() {
            return Ok(());
        }
        if start.elapsed() >= Duration::from_secs(5) {
            delay = initial;
        }
        tokio::select! {
            _ = network.changed() => delay = initial,
            _ = sleep(delay) => delay = (delay * 2).min(Duration::from_secs(5)),
        }
    }
}

async fn answer_on_interface(
    id: EndpointId,
    port: u16,
    key: Key,
    roster: &watch::Receiver<Roster>,
) -> std::io::Result<()> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, local_port(id))).await?;
    let _ = s.join_multicast_v4(GROUP, Ipv4Addr::UNSPECIFIED);
    let mut buf = [0u8; 65];
    loop {
        let Ok((len, addr)) = s.recv_from(&mut buf).await else {
            break;
        };
        if (len == 32 || len == 64) && buf[..32] == *id.as_bytes() {
            if len == 64
                && roster
                    .borrow()
                    .addresses
                    .iter()
                    .any(|a| tag(&key, a.id.as_bytes()) == buf[32..64])
            {
                continue;
            }
            let _ = s.send_to(&port.to_be_bytes(), addr).await;
        }
    }
    Ok(())
}

async fn local_hint(
    id: EndpointId,
    exclude: Option<[u8; 32]>,
) -> std::io::Result<std::net::SocketAddr> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    s.set_multicast_ttl_v4(1)?;
    let port = local_port(id);
    let mut query = id.as_bytes().to_vec();
    if let Some(tag) = exclude {
        query.extend(tag);
    }
    s.send_to(&query, (Ipv4Addr::LOCALHOST, port)).await?;
    let _ = s.send_to(&query, (GROUP, port)).await;
    let mut buf = [0u8; 3];
    loop {
        let (n, mut addr) = s.recv_from(&mut buf).await?;
        if n == 2 && addr.port() == port {
            addr.set_port(u16::from_be_bytes([buf[0], buf[1]]));
            return Ok(addr);
        }
    }
}

// A lookup returns contact addresses only. No chat, control votes or
// media cross this endpoint. Losing it cannot interrupt existing links.
async fn respond(incoming: iroh::endpoint::Incoming, key: Key, roster: Roster) -> Result<()> {
    answer(incoming.await?, key, roster).await
}

pub(super) async fn answer(conn: Connection, key: Key, roster: Roster) -> Result<()> {
    let (mut send, mut recv) = conn.accept_bi().await?;
    let proof: [u8; 32] = read(&mut recv).await?;
    verify(&key, conn.remote_id().as_bytes(), &proof)?;
    write(&mut send, &roster).await?;
    send.finish()?;
    let _ = send.stopped().await;
    Ok(())
}

pub(super) async fn advertise(ticket: Arc<Ticket>, mut roster: watch::Receiver<Roster>) {
    loop {
        let rank = roster.borrow_and_update().rank();
        if rank >= DISCOVERY_SLOTS {
            if roster.changed().await.is_err() {
                return;
            }
            continue;
        }
        let mut builder = if ticket.direct() {
            security::endpoint(presets::Minimal)
        } else {
            security::endpoint(presets::N0)
        };
        builder = builder
            .secret_key(slot(&ticket.0, rank))
            .alpns(vec![LOOKUP.to_vec()]);
        if let Route::Relay(relay) = &ticket.1 {
            builder = builder.relay_mode(iroh::RelayMode::custom([relay.clone()]));
        }
        let Ok(ep) = builder.bind().await else {
            sleep(Duration::from_secs(2)).await;
            continue;
        };
        let local = ep
            .bound_sockets()
            .into_iter()
            .find(|a| a.is_ipv4())
            .map(|a| tokio::spawn(answer_local(ep.id(), a.port(), ticket.0, roster.clone())));
        loop {
            tokio::select! {
                update=roster.changed()=>{
                    if update.is_err(){if let Some(t)=local {t.abort();} ep.close().await;return;}
                    let list=roster.borrow();
                    if list.rank()!=rank {break;}
                }
                Some(incoming)=ep.accept()=>{
                    let reply=respond(incoming,ticket.0,roster.borrow().clone());
                    tokio::spawn(timeout(Duration::from_secs(4),reply));
                }
            }
        }
        if let Some(t) = local {
            t.abort();
        }
        tokio::spawn(async move {
            ep.close().await;
        });
    }
}

pub(super) async fn query(
    ep: Endpoint,
    ticket: Arc<Ticket>,
    index: usize,
    retry: bool,
) -> Result<Roster> {
    lookup(ep, ticket, index, retry, None).await
}
pub(super) async fn lookup(
    ep: Endpoint,
    ticket: Arc<Ticket>,
    index: usize,
    retry: bool,
    exclude: Option<EndpointId>,
) -> Result<Roster> {
    let id = slot(&ticket.0, index).public();
    let mut addr = EndpointAddr::new(id);
    if let Route::Relay(url) = &ticket.1 {
        addr = addr.with_relay_url(url.clone());
    }
    if !ep.bound_sockets().is_empty()
        && let Ok(Ok(hint)) = timeout(
            Duration::from_millis(100),
            local_hint(id, exclude.map(|known| tag(&ticket.0, known.as_bytes()))),
        )
        .await
    {
        addr = addr.with_ip_addr(hint);
    } else if !retry || ticket.direct() {
        bail!("Další pokus přes síť");
    }
    exchange(&ep, addr, LOOKUP, &ticket.0).await
}

pub(super) async fn exchange(
    ep: &Endpoint,
    addr: EndpointAddr,
    protocol: &[u8],
    key: &Key,
) -> Result<Roster> {
    let conn = ep.connect(addr, protocol).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    write(&mut send, &tag(key, ep.id().as_bytes())).await?;
    Roster::decode(&read_bytes(&mut recv).await?)
}

pub(super) async fn discover(ep: &Endpoint, ticket: Arc<Ticket>) -> Result<Roster> {
    for seconds in [1, 3, 6, 9] {
        let mut lookups = tokio::task::JoinSet::new();
        for index in 0..DISCOVERY_SLOTS {
            lookups.spawn(timeout(
                Duration::from_secs(seconds),
                query(ep.clone(), ticket.clone(), index, seconds > 1),
            ));
        }
        while let Some(answer) = lookups.join_next().await {
            if let Ok(Ok(Ok(roster))) = answer
                && !roster.addresses.iter().any(|a| a.id == ep.id())
            {
                return Ok(roster);
            }
        }
        sleep(Duration::from_millis(160)).await;
    }
    bail!("Místnost není dostupná. Ověř pozvánku a připojení.")
}

#[test]
fn discovery_capacity_preserves_legacy_prefix_and_rejects_bad_limits() -> Result<()> {
    let addr = EndpointAddr::new(SecretKey::from_bytes(&[1; 32]).public());
    let addresses = vec![addr];
    let legacy = postcard::to_allocvec(&addresses)?;
    assert_eq!(Roster::decode(&legacy)?.capacity, RoomCapacity(10));
    for n in [0, 1, 2, 128, 129] {
        let data = postcard::to_allocvec(&Roster {
            addresses: addresses.clone(),
            capacity: RoomCapacity(n),
        })?;
        assert_eq!(postcard::from_bytes::<Vec<EndpointAddr>>(&data)?, addresses);
        assert_eq!(Roster::decode(&data).is_ok(), (2..=128).contains(&n));
    }
    Ok(())
}

#[cfg(test)]
#[tokio::test]
async fn local_advertiser_recovers_when_previous_room_member_releases_slot() -> Result<()> {
    // When the roster changes, the old member may still own the discovery
    // slot during the replacement advertiser's first bind. Loopback only.
    let mut slot_owner = None;
    for _ in 0..8 {
        let key = rand::random();
        let id = slot(&key, 0).public();
        if let Ok(guard) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, local_port(id))).await {
            slot_owner = Some((key, id, guard));
            break;
        }
    }
    let (key, id, guard) = slot_owner.context("Cannot reserve a local test slot")?;
    let (_tx, rx) = watch::channel(Roster {
        addresses: Vec::new(),
        capacity: RoomCapacity::default(),
    });
    let mut replacement = Box::pin(answer_local(id, 49152, key, rx));
    tokio::select! {
        biased;
        _ = &mut replacement => bail!("Replacement advertiser stopped"),
        _ = sleep(Duration::from_millis(50)) => {}
    }
    drop(guard);
    let probe = async {
        for _ in 0..3 {
            let client = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
            client
                .send_to(id.as_bytes(), (Ipv4Addr::LOCALHOST, local_port(id)))
                .await?;
            let mut reply = [0; 3];
            if let Ok(Ok((2, from))) =
                timeout(Duration::from_millis(100), client.recv_from(&mut reply)).await
                && from.port() == local_port(id)
                && reply[..2] == 49152u16.to_be_bytes()
            {
                return Ok(());
            }
            sleep(Duration::from_millis(220)).await;
        }
        bail!("Temporary port contention exhausted all three local invite attempts")
    };
    tokio::select! {
        _ = replacement => bail!("Replacement advertiser stopped"),
        result = probe => result,
    }
}

#[cfg(test)]
#[tokio::test]
#[ignore = "uses the public iroh relay with temporary test identities"]
async fn saved_over_relay_only() -> Result<()> {
    let source = security::endpoint(presets::N0).bind().await?;
    timeout(Duration::from_secs(14), source.online())
        .await
        .context("Public relay unavailable")?;
    let relay = source
        .addr()
        .relay_urls()
        .next()
        .cloned()
        .context("No relay for the test room")?;
    let ticket = Arc::new(Ticket(rand::random(), Route::Relay(relay)));
    let (_tx, rx) = watch::channel(Roster {
        addresses: vec![source.addr()],
        capacity: RoomCapacity(20),
    });
    let task = tokio::spawn(advertise(ticket.clone(), rx));
    let visitor = security::endpoint(presets::N0)
        .clear_ip_transports()
        .bind()
        .await?;
    assert!(visitor.bound_sockets().is_empty());
    timeout(Duration::from_secs(14), visitor.online())
        .await
        .context("No relay for visitor")?;
    sleep(Duration::from_secs(2)).await;
    let found = timeout(
        Duration::from_secs(15),
        query(visitor.clone(), ticket, 0, true),
    )
    .await??;
    assert_eq!(found.addresses.len(), 1);
    assert_eq!(found.addresses[0].id, source.id());
    println!("Remembered room verified via public relay, direct transports disabled");
    task.abort();
    visitor.close().await;
    source.close().await;
    Ok(())
}
