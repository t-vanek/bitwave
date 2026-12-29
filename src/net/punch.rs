//! A separate IPv4 path for port-restricted NATs. STUN, the short opening
//! datagrams and QUIC all use exactly the same OS socket, even after re-mapping.
use super::*;
use iroh::TransportAddr;
use iroh::endpoint::transports::{
    CustomEndpoint, CustomSender, CustomTransport, RecvInfo, Transmit,
};
use iroh_base::CustomAddr;
use std::{
    io,
    net::{Ipv4Addr, SocketAddr},
    sync::Mutex,
    task::{Context as Cx, Poll, ready},
};
use tokio::{io::ReadBuf, net::UdpSocket, time::sleep};

const KIND: u64 = 0x4f5a5544;
const COOKIE: [u8; 4] = [0x21, 0x12, 0xa4, 0x42];
const KNOCK: &[u8] = b"\x00OZ-P1";
type Transaction = (SocketAddr, [u8; 12]);

fn encode(addr: SocketAddr) -> CustomAddr {
    let std::net::IpAddr::V4(ip) = addr.ip() else {
        unreachable!()
    };
    CustomAddr::from_parts(
        KIND,
        &[ip.octets().as_slice(), &addr.port().to_be_bytes()].concat(),
    )
}

fn decode(addr: &CustomAddr) -> Option<SocketAddr> {
    if addr.id() != KIND {
        return None;
    }
    let [a, b, c, d, p, q]: [u8; 6] = addr.data().try_into().ok()?;
    let addr = SocketAddr::from(([a, b, c, d], u16::from_be_bytes([p, q])));
    dht::usable(addr).then_some(addr)
}

pub(super) fn mapped(addr: &EndpointAddr) -> Option<SocketAddr> {
    addr.addrs.iter().find_map(|a| match a {
        TransportAddr::Custom(c) => decode(c),
        _ => None,
    })
}

pub(super) fn route(id: iroh::EndpointId, addr: SocketAddr) -> EndpointAddr {
    EndpointAddr::from_parts(id, [TransportAddr::Custom(encode(addr))])
}

// RFC 8489 Binding success, uncredentialed IPv4, XOR-MAPPED-ADDRESS.
// Check both the source and random transaction before accepting a mapping.
fn response(packet: &[u8], source: SocketAddr, (server, tx): Transaction) -> Option<SocketAddr> {
    if source != server
        || packet.len() < 20
        || packet[..2] != [1, 1]
        || packet[4..8] != COOKIE
        || packet[8..20] != tx
        || u16::from_be_bytes([packet[2], packet[3]]) as usize != packet.len() - 20
    {
        return None;
    }
    let mut data = &packet[20..];
    let mut result = None;
    while !data.is_empty() {
        let [a, b, c, d]: [u8; 4] = data.get(..4)?.try_into().ok()?;
        let n = u16::from_be_bytes([c, d]) as usize;
        let v = data.get(4..4 + n)?;
        if [a, b] == [0, 32] && n == 8 && v[1] == 1 {
            let port = u16::from_be_bytes([v[2], v[3]]) ^ 0x2112;
            let ip = u32::from_be_bytes(v[4..].try_into().ok()?) ^ u32::from_be_bytes(COOKIE);
            let addr = SocketAddr::from((Ipv4Addr::from(ip), port));
            if dht::usable(addr) {
                result = Some(addr);
            }
        }
        data = data.get(4 + n.next_multiple_of(4)..)?;
    }
    result
}

#[derive(Clone, Debug)]
pub(super) struct Path {
    socket: Arc<UdpSocket>,
    pending: Arc<Mutex<Option<Transaction>>>,
    recent: Arc<Mutex<BTreeMap<SocketAddr, tokio::time::Instant>>>,
    restart: watch::Sender<()>,
    local: n0_watcher::Watchable<Vec<CustomAddr>>,
}

impl Path {
    pub(super) async fn configured() -> Option<Self> {
        if cfg!(test) {
            return None;
        }
        let setting = autonet::options().stun;
        let raw = crate::net::autonet::network_env("STUN").unwrap_or_else(|_| {
            if setting.trim().is_empty() {
                "stun.cloudflare.com:3478,stun.l.google.com:19302".into()
            } else {
                setting
            }
        });
        let servers = autonet::stun(&raw).ok()?;
        if servers.is_empty() {
            return None;
        }
        Self::servers(servers).await.ok()
    }
    #[cfg(test)]
    pub(super) async fn start(server: String) -> io::Result<Self> {
        Self::servers(vec![server]).await
    }
    pub(super) async fn servers(servers: Vec<String>) -> io::Result<Self> {
        let socket = Arc::new(UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?);
        let (restart, mut reset) = watch::channel(());
        let path = Self {
            restart,
            socket: socket.clone(),
            pending: Default::default(),
            recent: Default::default(),
            local: n0_watcher::Watchable::new(vec![]),
        };
        let weak = Arc::downgrade(&socket);
        let local = path.local.clone();
        let pending = path.pending.clone();
        tokio::spawn(async move {
            let mut index = 0;
            let mut misses = 0;
            while let Some(sock) = weak.upgrade() {
                let server = &servers[index];
                let probe = async {
                    let mut ok = false;
                    if let Ok(Ok(mut ips)) = timeout(
                        Duration::from_secs(3),
                        tokio::net::lookup_host(server.as_str()),
                    )
                    .await
                        && let Some(dest) = ips.find(|a| a.is_ipv4() && a.port() != 0)
                    {
                        let tx: [u8; 12] = rand::random();
                        let packet = [&[0, 1, 0, 0][..], &COOKIE, &tx].concat();
                        *pending.lock().unwrap() = Some((dest, tx));
                        for ms in [500, 1000, 2000] {
                            let _ = sock.send_to(&packet, dest).await;
                            sleep(Duration::from_millis(ms)).await;
                            if pending.lock().unwrap().is_none() {
                                ok = true;
                                break;
                            }
                        }
                        *pending.lock().unwrap() = None;
                    }
                    ok
                };
                let ok = tokio::select! {
                    biased;
                    result=reset.changed()=>{if result.is_err(){break;} misses=0; continue;},
                    ok=probe=>ok
                };
                drop(sock);
                misses = if ok { 0 } else { misses + 1 };
                if !ok {
                    index = (index + 1) % servers.len();
                }
                if misses >= 2 {
                    let _ = local.set(vec![]);
                }
                tokio::select! {
                    result=reset.changed()=>{if result.is_err(){break;} misses=0;},
                    _=sleep(Duration::from_secs(if ok { 15 } else if servers.len()>1 {1} else { 6 }))=>{}
                }
            }
        });
        Ok(path)
    }
    pub(super) fn refresh(&self) {
        // An answer to the previous transaction must not restore a stale port.
        let mut pending = self.pending.lock().unwrap();
        *pending = None;
        let _ = self.local.set(vec![]);
        self.recent.lock().unwrap().clear();
        self.restart.send_replace(());
    }
    pub(super) fn translated(&self, external: SocketAddr) -> bool {
        self.socket
            .local_addr()
            .is_ok_and(|s| s.port() != external.port())
    }
    pub(super) fn public(&self) -> Option<SocketAddr> {
        self.local.get().first().and_then(decode)
    }
    pub(super) fn burst(&self, dest: SocketAddr) {
        if !dest.is_ipv4() || !dht::usable(dest) || Some(dest) == self.public() {
            return;
        }
        // Roster updates may repeat or arrive from several neighbors together.
        let mut recent = self.recent.lock().unwrap();
        recent.retain(|_, at| at.elapsed() < Duration::from_secs(3));
        if recent.len() >= CAPACITY || recent.contains_key(&dest) {
            return;
        }
        recent.insert(dest, tokio::time::Instant::now());
        drop(recent);
        let sock = self.socket.clone();
        tokio::spawn(async move {
            for _ in 0..3 {
                let _ = sock.send_to(KNOCK, dest).await;
                sleep(Duration::from_millis(300)).await;
            }
        });
    }
}
impl CustomTransport for Path {
    fn bind(&self) -> io::Result<Box<dyn CustomEndpoint>> {
        Ok(Box::new(self.clone()))
    }
}
impl CustomSender for Path {
    fn is_valid_send_addr(&self, addr: &CustomAddr) -> bool {
        decode(addr).is_some()
    }
    fn poll_send(
        &self,
        cx: &mut Cx<'_>,
        dst: &CustomAddr,
        _: Option<&CustomAddr>,
        tx: &Transmit<'_>,
    ) -> Poll<io::Result<()>> {
        let Some(addr) = decode(dst) else {
            return Poll::Ready(Err(io::ErrorKind::InvalidInput.into()));
        };
        // Default max_transmit_segments is one. No GSO on this path.
        self.socket
            .poll_send_to(cx, tx.contents, addr)
            .map(|r| r.map(|_| ()))
    }
}
impl CustomEndpoint for Path {
    fn watch_local_addrs(&self) -> n0_watcher::Direct<Vec<CustomAddr>> {
        self.local.watch()
    }
    fn create_sender(&self) -> Arc<dyn CustomSender> {
        Arc::new(self.clone())
    }
    fn poll_recv(
        &mut self,
        cx: &mut Cx<'_>,
        bufs: &mut [io::IoSliceMut<'_>],
        metas: &mut [noq_udp::RecvMeta],
        infos: &mut [RecvInfo],
    ) -> Poll<io::Result<usize>> {
        for _ in 0..16 {
            let mut buf = ReadBuf::new(&mut bufs[0]);
            let src = match ready!(self.socket.poll_recv_from(cx, &mut buf)) {
                Ok(src) => src,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionRefused
                    ) =>
                {
                    continue;
                }
                Err(e) => return Poll::Ready(Err(e)),
            };
            let data = buf.filled();
            if data.starts_with(&[1, 1]) {
                let mut pending = self.pending.lock().unwrap();
                if let Some(tx) = *pending
                    && let Some(addr) = response(data, src, tx)
                {
                    let _ = self.local.set(vec![encode(addr)]);
                    *pending = None;
                }
                continue;
            }
            if data.len() < 16 || !src.is_ipv4() || !dht::usable(src) {
                continue;
            }
            infos[0] = RecvInfo::new(encode(src), self.local.get().pop());
            metas[0] = Default::default();
            metas[0].len = data.len();
            metas[0].stride = data.len();
            return Poll::Ready(Ok(1));
        }
        cx.waker().wake_by_ref();
        Poll::Pending
    }
}
