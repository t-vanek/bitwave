//! Manual addresses are local settings. DHT destinations are numeric,
//! restricted to public relay endpoints, with TLS pins from the room record.
use super::*;

#[derive(Clone, Debug)]
pub enum Fallback {
    Off,
    Discover,
    Tcp(String),
}
impl From<bool> for Fallback {
    fn from(enabled: bool) -> Self {
        if enabled { Self::Discover } else { Self::Off }
    }
}

fn permitted(ip: Ipv4Addr) -> bool {
    !ip.is_unspecified() && !ip.is_broadcast() && !ip.is_multicast() && ip.octets()[0] != 0
}

fn target(raw: &str) -> Option<(&str, u16)> {
    let raw = raw.trim();
    let (host, port) = match raw.split_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().ok()?),
        None => (raw, PORT),
    };
    if host.is_empty() || host.len() > 253 || port == 0 {
        return None;
    }
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return permitted(ip).then_some((host, port));
    }
    if host.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
        return None;
    }
    host.split('.')
        .all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
        .then_some((host, port))
}
pub fn valid_target(raw: &str) -> bool {
    let mut nodes = std::collections::BTreeSet::new();
    raw.split(',')
        .all(|t| target(t).is_some() && nodes.insert(t.trim().to_ascii_lowercase()))
        && nodes.len() <= 3
}

async fn dial(raw: &str) -> Result<(tls::Client, tls::Pin)> {
    let (host, port) = target(raw).context("Zkontroluj adresu TCP uzlu.")?;
    let addresses = tokio::net::lookup_host((host, port)).await?;
    for addr in addresses
        .filter(|a| matches!(a,SocketAddr::V4(v) if permitted(*v.ip())))
        .take(4)
    {
        if let Ok(Ok(socket)) = timeout(Duration::from_secs(3), TcpStream::connect(addr)).await {
            socket.set_nodelay(true)?;
            return tls::connect(socket, None).await;
        }
    }
    bail!("TCP uzel není dostupný. Ověř IPv4, port a dostupnost služby.")
}

fn room_slot(key: &Key, relay: &tls::Pin) -> Token {
    continuity::tag(
        key,
        &[b"bitwave/explicit-tcp/slot/1".as_slice(), relay].concat(),
    )
}

// Only ephemeral transport identifiers and opaque membership proofs reach the
// relay. The application still requires the inner authenticated QUIC session.
pub(super) struct Client {
    hello: [u8; 64],
    tx: mpsc::Sender<Vec<u8>>,
}
pub(super) type Rooms = BTreeMap<Token, BTreeMap<Id, Client>>;
struct Member<'a>(&'a Pool, Token, Id);
impl Drop for Member<'_> {
    fn drop(&mut self) {
        let mut rooms = self.0.rooms.lock().unwrap();
        if let Some(room) = rooms.get_mut(&self.1) {
            room.remove(&self.2);
            if room.is_empty() {
                rooms.remove(&self.1);
            }
        }
    }
}
fn number(data: &[u8]) -> Id {
    Id::from_be_bytes(data[..4].try_into().unwrap())
}
// Charge every packet against one shared virtual clock. A coarse
// Windows wakeup can overshoot by a timer tick. Carry at most 16 ms
// (64 kB) of credit so that a late wakeup does not permanently lower BPS.
fn reserve_packet(next: &mut Instant, now: Instant, len: usize) -> Instant {
    let at = (*next).max(now.checked_sub(Duration::from_millis(16)).unwrap_or(now));
    *next = at + Duration::from_nanos(((len as u64 + 2) * 1_000_000_000).div_ceil(BPS));
    at
}

// Coalesce only already queued records. Preserve length prefixes and
// ordering and never wait for the next video packet before flushing audio.
async fn send_ready(
    w: &mut (impl AsyncWriteExt + Unpin),
    first: &[u8],
    queue: &mut mpsc::Receiver<Vec<u8>>,
) -> Result<()> {
    if queue.is_empty() {
        return send(w, first).await;
    }
    let mut batch = Vec::with_capacity(16 * 1024);
    let mut add = |bytes: &[u8]| -> Result<()> {
        ensure!((16..=MAX_PACKET).contains(&bytes.len()));
        batch.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        batch.extend_from_slice(bytes);
        Ok(())
    };
    add(first)?;
    for _ in 1..8 {
        let Ok(next) = queue.try_recv() else {
            break;
        };
        add(&next)?;
    }
    w.write_all(&batch).await?;
    w.flush().await?;
    Ok(())
}

impl Pool {
    pub(super) async fn throttle(&self, len: usize) {
        let at = {
            let mut next = self.next.lock().unwrap();
            reserve_packet(&mut next, Instant::now(), len)
        };
        if at.saturating_duration_since(Instant::now()) >= Duration::from_millis(3) {
            tokio::time::sleep_until(at).await;
        }
    }
    pub(super) async fn serve_room(
        &self,
        slot: Token,
        mut socket: tls::Server,
        public: bool,
    ) -> Result<()> {
        let mut hello = [0; 64];
        timeout(Duration::from_secs(5), socket.read_exact(&mut hello)).await??;
        let me = number(&hello);
        let (send_to, mut queue) = mpsc::channel(256);
        let suggest = send_to.clone();
        {
            let mut rooms = self.rooms.lock().unwrap();
            let room = rooms.entry(slot).or_default();
            ensure!(room.len() < CAPACITY && !room.contains_key(&me));
            room.insert(me, Client { hello, tx: send_to });
        }
        let _membership = Member(self, slot, me);
        let (mut reader, mut writer) = tokio::io::split(socket);
        let read = async {
            let mut last = None::<Instant>;
            loop {
                let mut frame = timeout(Duration::from_secs(12), recv(&mut reader)).await??;
                if frame[0] == 0 && frame.len() == 17 {
                    if public
                        && frame.as_slice() == ASK_NEIGHBORS
                        && last.is_none_or(|t| t.elapsed() >= Duration::from_secs(45))
                    {
                        last = Some(Instant::now());
                        let data = neighbors(&self.contacts.lock().unwrap());
                        let _ = suggest.try_send(data);
                    }
                    continue;
                }
                ensure!((1..=3).contains(&frame[0]) && (21..=2048).contains(&frame.len()));
                let dst = number(&frame[1..]);
                ensure!(dst != me);
                frame[1..5].copy_from_slice(&me.to_be_bytes());
                let target = self.rooms.lock().unwrap()[&slot]
                    .get(&dst)
                    .map(|p| p.tx.clone());
                if let Some(tx) = target {
                    self.throttle(frame.len()).await;
                    let len = frame.len();
                    if tx.try_send(frame).is_ok() {
                        self.bytes.fetch_add(len as u64, Ordering::Relaxed);
                    }
                }
            }
        };
        let write = async {
            let mut tick = tokio::time::interval(Duration::from_secs(1));
            loop {
                let packet = tokio::select! {
                _=tick.tick()=>{
                let mut roster=vec![0;17];
                for (&id,member) in &self.rooms.lock().unwrap()[&slot]{if id!=me {roster.extend(member.hello);}}
                roster
                }
                Some(data)=queue.recv()=>data
                };
                timeout(
                    Duration::from_secs(6),
                    send_ready(&mut writer, &packet, &mut queue),
                )
                .await??;
            }
        };
        tokio::select! {r=read=>r,r=write=>r}
    }
}

// A v0.45 server treats this as a normal heartbeat. Older clients never
// request the extension. A peer cannot inject type 4 via the packet forwarder.
const ASK_NEIGHBORS: &[u8; 17] = b"\x00BW-RELAY-LIST-01";
fn neighbors(nodes: &[SocketAddrV4]) -> Vec<u8> {
    let mut packet = vec![4];
    for addr in nodes.iter().filter(|a| valid(**a)).take(4) {
        packet.extend(addr.ip().octets());
        packet.extend(addr.port().to_be_bytes());
    }
    packet.resize(25, 0);
    packet
}
fn addresses(packet: &[u8]) -> Result<Vec<SocketAddrV4>> {
    ensure!(packet.len() == 25 && packet[0] == 4);
    let mut list = Vec::new();
    for a in packet[1..].as_chunks::<6>().0 {
        let addr = SocketAddrV4::new(
            Ipv4Addr::new(a[0], a[1], a[2], a[3]),
            u16::from_be_bytes([a[4], a[5]]),
        );
        if valid(addr) && !list.contains(&addr) {
            list.push(addr);
        }
    }
    Ok(list)
}

pub(in crate::net) type Circuit = mpsc::Sender<Vec<u8>>;
pub(in crate::net) enum Notice {
    Roster(Circuit, Vec<EndpointId>, Token),
    Packet(Vec<u8>),
    Neighbors(Vec<SocketAddrV4>),
    Down,
}
fn proof(key: &Key, relay: &tls::Pin, peer: EndpointId) -> Token {
    continuity::tag(
        key,
        &[b"bitwave/mesh/1".as_slice(), relay, peer.as_bytes()].concat(),
    )
}

pub(in crate::net) async fn connect_mesh(
    destination: &Destination,
    key: Key,
    me: EndpointId,
    index: usize,
    bus: mpsc::Sender<(usize, Notice)>,
) -> Result<()> {
    let (mut socket, relay) = timeout(Duration::from_secs(10), async {
        match destination {
            Destination::Manual(raw) => dial(raw).await,
            Destination::Public(addr, pin) => {
                ensure!(valid(*addr));
                let tcp = TcpStream::connect(*addr).await?;
                tcp.set_nodelay(true)?;
                let (mut stream, key) = tls::connect(tcp, *pin).await?;
                stream.write_u8(4).await?;
                stream.write_all(&[0; 32]).await?;
                stream.flush().await?;
                ensure!(stream.read_u8().await? == 4);
                Ok((stream, key))
            }
        }
    })
    .await??;
    let slot = room_slot(&key, &relay);
    let hello = [&[3u8][..], &slot, me.as_bytes(), &proof(&key, &relay, me)].concat();
    timeout(Duration::from_secs(5), async {
        let offset = usize::from(matches!(destination, Destination::Public(..)));
        socket.write_all(&hello[offset..]).await?;
        socket.flush().await
    })
    .await??;
    let (mut reader, mut writer) = tokio::io::split(socket);
    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(256);
    let public = matches!(destination, Destination::Public(..));
    let read = async {
        loop {
            let packet = timeout(Duration::from_secs(7), recv(&mut reader)).await??;
            let notice = if packet[0] == 0 {
                ensure!(
                    packet.len() >= 17
                        && (packet.len() - 17).is_multiple_of(64)
                        && packet.len() <= 17 + 64 * (CAPACITY - 1)
                );
                let mut roster = vec![];
                for item in packet[17..].as_chunks::<64>().0 {
                    if let Ok(other) = EndpointId::from_bytes(item[..32].try_into()?)
                        && other != me
                        && proof(&key, &relay, other) == item[32..]
                    {
                        roster.push(other);
                    }
                }
                Notice::Roster(tx.clone(), roster, relay)
            } else if packet[0] == 4 && public {
                Notice::Neighbors(addresses(&packet)?)
            } else {
                ensure!((1..=3).contains(&packet[0]) && (21..=2048).contains(&packet.len()));
                Notice::Packet(packet)
            };
            bus.send((index, notice))
                .await
                .map_err(|_| anyhow::anyhow!("Odpojeno"))?;
        }
    };
    let write = async {
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut next = Instant::now();
        loop {
            let frame = tokio::select! {
                _=tick.tick()=>{
                    if public && Instant::now()>=next{
                        next=Instant::now()+Duration::from_secs(60);
                        ASK_NEIGHBORS.to_vec()
                    }else{vec![0;17]}
                },
                Some(data)=rx.recv()=>data
            };
            timeout(
                Duration::from_secs(6),
                send_ready(&mut writer, &frame, &mut rx),
            )
            .await??;
        }
    };
    tokio::select! {r=read=>r,r=write=>r}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relay_clock_limits_idle_credit_and_compensates_a_late_wakeup() {
        let base = Instant::now();
        let mut next = base;
        for _ in 0..40 {
            reserve_packet(&mut next, base, 998);
        }
        assert_eq!(next - base, Duration::from_millis(10));
        assert_eq!(
            reserve_packet(&mut next, base + Duration::from_millis(18), 998),
            base + Duration::from_millis(10)
        );
        let idle = base + Duration::from_secs(60);
        let at = reserve_packet(&mut next, idle, 998);
        assert_eq!(idle - at, Duration::from_millis(16));
        for _ in 0..3999 {
            reserve_packet(&mut next, idle, 998);
        }
        assert_eq!(next - at, Duration::from_secs(1));
    }

    #[tokio::test]
    async fn relay_batch_preserves_boundaries_and_limits_work() -> Result<()> {
        let (tx, mut rx) = mpsc::channel(10);
        for n in 1..=9u8 {
            tx.try_send(vec![n; 17 + n as usize]).unwrap();
        }
        let mut data = Vec::new();
        send_ready(&mut data, &[0; 17], &mut rx).await?;
        let mut bytes = &data[..];
        for n in 0..8u8 {
            assert_eq!(recv(&mut bytes).await?, vec![n; 17 + n as usize]);
        }
        assert!(bytes.is_empty());
        assert_eq!(rx.len(), 2);
        Ok(())
    }
    #[test]
    fn referrals_filter_invalid_targets_and_duplicates() -> Result<()> {
        let addr = "1.2.3.4:42541".parse()?;
        let bytes = neighbors(&[
            addr,
            addr,
            "192.168.0.1:42541".parse()?,
            "1.2.3.5:80".parse()?,
        ]);
        ensure!(addresses(&bytes)? == [addr]);
        ensure!(addresses(&bytes[..24]).is_err());
        let mut bad = bytes;
        bad[1..5].copy_from_slice(&[10, 0, 0, 1]);
        bad[11..13].fill(0);
        ensure!(addresses(&bad)?.is_empty());
        Ok(())
    }
    #[test]
    fn local_settings_only() {
        assert_eq!(
            target(" relay.example.org "),
            Some(("relay.example.org", PORT))
        );
        assert_eq!(target("192.168.1.4:443"), Some(("192.168.1.4", 443)));
        for s in [
            "",
            "http://host",
            "host:0",
            "0.0.0.0",
            "224.0.0.1",
            "host:65536",
            "1.2.3.999",
            "user@node",
            "a:1:2",
        ] {
            assert!(!valid_target(s));
        }
        assert!(valid_target("127.0.0.1:5000, example.net,192.168.1.5"));
        assert!(!valid_target("a,b,c,d"));
        assert!(!valid_target("a,A"));
        assert!(!valid_target("a,,b"));
        let key: Key = rand::random();
        assert_ne!(room_slot(&key, &[1; 32]), room_slot(&key, &[2; 32]));
        assert_ne!(
            room_slot(&key, &[1; 32]),
            room_slot(&rand::random(), &[1; 32])
        );
    }
}
