//! Opt-in relay service. Only explicitly advertised listeners accept the
//! automatic group rendezvous. No relay opens a connection on behalf of a client.
use super::*;
use futures_lite::StreamExt;
use iroh::EndpointId;
use std::{
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    time::{Instant, sleep},
};

pub const PORT: u16 = 42541;
#[path = "tcp_pair.rs"]
mod tcp_pair;
pub(super) use tcp_pair::{Circuit, Notice, connect_mesh};
#[path = "relay_discovery.rs"]
mod discovery;
pub(super) use discovery::{Catalog, Destination, Node, Scan, discover};
pub use tcp_pair::{Fallback, valid_target};
#[path = "volunteer_tls.rs"]
mod tls;
const PAIRS: usize = 2;
const WAITERS: usize = 8;
const BPS: u64 = 4_000_000;
pub(super) const TUNNEL: &[u8] = b"bitwave/volunteer/e2ee/6";
type Token = [u8; 32];

fn swarm() -> mainline::Id {
    let hash = ring::digest::digest(&ring::digest::SHA256, b"bitwave/volunteer/tls/2");
    mainline::Id::from_bytes(&hash.as_ref()[..20]).unwrap()
}
fn valid(addr: SocketAddrV4) -> bool {
    let [a, b, c, _] = addr.ip().octets();
    if cfg!(test) && addr.ip().is_loopback() {
        return addr.port() != 0;
    }
    addr.port() == PORT
        && dht::usable(SocketAddr::V4(addr))
        && !matches!((a, b, c), (192, 0, 0) | (192, 88, 99) | (198, 18..=19, _))
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Offer {
    pub host: EndpointId,
    pub addr: SocketAddrV4,
    pub token: Token,
    pub relay: tls::Pin,
}

struct Pool {
    advertised: bool,
    contacts: Mutex<Vec<SocketAddrV4>>,
    tls: tls::Relay,
    rooms: Mutex<tcp_pair::Rooms>,
    waiting: Mutex<BTreeMap<(bool, Token), oneshot::Sender<tls::Server>>>,
    pairs: Semaphore,
    next: Mutex<Instant>,
    bytes: AtomicU64,
}
impl Pool {
    fn new() -> Result<Self> {
        Ok(Self {
            advertised: false,
            contacts: Default::default(),
            tls: tls::Relay::new()?,
            rooms: Default::default(),
            waiting: Default::default(),
            pairs: Semaphore::new(PAIRS),
            next: Mutex::new(Instant::now()),
            bytes: AtomicU64::new(0),
        })
    }
}

const MAX_PACKET: usize = 17 + 64 * (CAPACITY - 1);
pub(super) async fn recv(r: &mut (impl AsyncReadExt + Unpin)) -> Result<Vec<u8>> {
    let n = r.read_u16().await? as usize;
    ensure!((16..=MAX_PACKET).contains(&n));
    let mut buf = vec![0; n];
    r.read_exact(&mut buf).await?;
    Ok(buf)
}
pub(super) async fn send(w: &mut (impl AsyncWriteExt + Unpin), data: &[u8]) -> Result<()> {
    ensure!((16..=MAX_PACKET).contains(&data.len()));
    let mut wire = Vec::with_capacity(data.len() + 2);
    wire.extend_from_slice(&(data.len() as u16).to_be_bytes());
    wire.extend_from_slice(data);
    w.write_all(&wire).await?;
    w.flush().await?;
    Ok(())
}

impl Pool {
    async fn forward(
        &self,
        mut rx: tokio::io::ReadHalf<tls::Server>,
        mut tx: tokio::io::WriteHalf<tls::Server>,
    ) -> Result<()> {
        loop {
            let packet = timeout(Duration::from_secs(75), recv(&mut rx)).await??;
            ensure!(packet.len() <= 2048);
            self.throttle(packet.len()).await;
            timeout(Duration::from_secs(10), send(&mut tx, &packet)).await??;
            self.bytes.fetch_add(packet.len() as u64, Ordering::Relaxed);
        }
    }

    async fn serve(&self, client: TcpStream) -> Result<()> {
        client.set_nodelay(true)?;
        let mut client = timeout(Duration::from_secs(5), self.tls.accept(client)).await??;
        let mut hello = [0; 33];
        timeout(Duration::from_secs(5), async {
            client.read_exact(&mut hello).await
        })
        .await??;
        let token: Token = hello[1..].try_into()?;
        if hello[0] == 4 {
            // Confirm group support before the client discloses a room tag.
            ensure!(self.advertised && token == [0; 32]);
            let mut slot = [0; 32];
            timeout(Duration::from_secs(5), async {
                client.write_u8(4).await?;
                client.flush().await?;
                client.read_exact(&mut slot).await
            })
            .await??;
            return self.serve_room(slot, client, true).await;
        }
        if hello[0] == 3 {
            return self.serve_room(token, client, false).await;
        }
        // Mode 2 is a symmetric rendezvous for two outbound TCP clients.
        // Never allow it to consume a one-time DHT reservation (modes 0/1).
        ensure!(hello[0] <= 2);
        let fixed = hello[0] == 2;
        let slot = (fixed, token);
        let (tx, mut rx) = oneshot::channel();
        {
            let mut map = self.waiting.lock().unwrap();
            map.retain(|_, w| !w.is_closed());
            if hello[0] != 0
                && let Some(waiter) = map.remove(&slot)
            {
                let _ = waiter.send(client);
                return Ok(());
            }
            ensure!(hello[0] != 1 && self.pairs.available_permits() > 0);
            ensure!(map.len() < WAITERS && !map.contains_key(&slot));
            map.insert(slot, tx);
        }
        let wait = async {
            loop {
                client.write_u8(1).await?;
                client.flush().await?;
                tokio::select! {
                    other=&mut rx=>return Ok::<_,anyhow::Error>(other?),
                    _=client.read_u8()=>bail!("Odpojeno"),
                    _=sleep(Duration::from_secs(18))=>{}
                }
            }
        };
        let other = timeout(Duration::from_secs(600), wait).await;
        drop(rx);
        self.waiting.lock().unwrap().retain(|_, s| !s.is_closed());
        let mut guest = other??;
        let _slot = self.pairs.try_acquire()?;
        client.write_u8(2).await?;
        guest.write_u8(2).await?;
        client.flush().await?;
        guest.flush().await?;
        let (ar, aw) = tokio::io::split(client);
        let (br, bw) = tokio::io::split(guest);
        tokio::select! {r=self.forward(ar,bw)=>r,r=self.forward(br,aw)=>r}
    }
}

async fn run(
    listener: TcpListener,
    directory: Option<dht::Directory>,
    status: watch::Sender<String>,
) -> Result<()> {
    run_modes(listener, directory, status, true).await
}
async fn run_modes(
    listener: TcpListener,
    directory: Option<dht::Directory>,
    status: watch::Sender<String>,
    groups: bool,
) -> Result<()> {
    let port = listener.local_addr()?.port();
    let pool = Arc::new(Pool {
        advertised: groups && directory.is_some(),
        ..Pool::new()?
    });
    let mut tasks = tokio::task::JoinSet::new();
    let mut stats = tokio::time::interval(Duration::from_secs(1));
    let (reported, mut reports) = watch::channel(None);
    let announcements = async {
        let Some(directory) = &directory else {
            return std::future::pending::<()>().await;
        };
        loop {
            let Ok(node) = directory.node().await else {
                reported.send_replace(Some(false));
                sleep(Duration::from_secs(25)).await;
                continue;
            };
            let (pair, group) = tokio::join!(
                timeout(
                    Duration::from_secs(25),
                    node.announce_peer(swarm(), Some(port))
                ),
                async {
                    groups
                        && matches!(
                            timeout(
                                Duration::from_secs(25),
                                node.announce_peer(discovery::swarm(), Some(port))
                            )
                            .await,
                            Ok(Ok(_))
                        )
                }
            );
            let ok = if groups {
                group
            } else {
                matches!(pair, Ok(Ok(_)))
            };
            reported.send_replace(Some(ok));
            sleep(Duration::from_secs(if ok { 480 } else { 25 })).await;
        }
    };
    // Only the operator's public swarm supplies suggestions. Never copy a
    // client's manual destinations, room roster or remote socket addresses.
    let suggestions = async {
        if let Some(dir) = directory.as_ref().filter(|_| pool.advertised) {
            loop {
                if let Ok(Ok(found)) =
                    timeout(Duration::from_secs(10), discovery::public_nodes(dir)).await
                {
                    *pool.contacts.lock().unwrap() = found.into_iter().take(4).collect();
                }
                sleep(Duration::from_secs(90)).await;
            }
        }
        std::future::pending::<()>().await
    };
    tokio::pin!(suggestions);
    tokio::pin!(announcements);
    loop {
        tokio::select! {
            _=&mut suggestions=>break,
            _=&mut announcements=>break,
            Ok((socket,_))=listener.accept()=>{
                if tasks.len()<CAPACITY {
                    let p=pool.clone();
                    tasks.spawn(async move{let _=p.serve(socket).await;});
                }
            }
            Some(_)=tasks.join_next()=>{}
            _=stats.tick()=>{
                let state=if directory.is_none(){"TCP · bez zveřejnění v DHT"}else{match *reports.borrow_and_update(){
                    Some(true)=>"Oznámeno v DHT",Some(false)=>"Zápis do DHT zopakuji",None=>"Připojuji se k DHT…"
                }};
                let bytes=pool.bytes.load(Ordering::Relaxed);
                let n=PAIRS-pool.pairs.available_permits();
                let clients:usize=pool.rooms.lock().unwrap().values().map(BTreeMap::len).sum();
                status.send_replace(format!("{state}  ·  {clients} TCP klientů · {n}/{PAIRS} dvojic  ·  {:.2} MB",bytes as f64/1e6));
            }
        }
    }
    Ok(())
}

// The volunteer is a separate, explicitly started service. Dropping its
// handle shuts down the listener and all paired streams, including on exit.
pub struct Service {
    status: watch::Receiver<String>,
    stop: Option<oneshot::Sender<()>>,
}
impl Service {
    pub fn start(announce: bool) -> Self {
        let (tx, status) = watch::channel("Spouštím uzel…".into());
        let (stop, rx) = oneshot::channel();
        std::thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(anyhow::Error::from)
                .and_then(|rt| {
                    rt.block_on(async{
                    let listener=TcpListener::bind((Ipv4Addr::UNSPECIFIED,PORT)).await?;
                    tokio::select!{_=rx=>Ok(()),r=run(listener,announce.then(dht::Directory::default),tx.clone())=>r}
                })
                });
            if let Err(e) = result {
                tx.send_replace(format!("Uzel neběží. {e}"));
            }
        });
        Self {
            status,
            stop: Some(stop),
        }
    }
    pub fn status(&self) -> String {
        self.status.borrow().clone()
    }
    pub fn active(&self) -> bool {
        self.status.has_changed().is_ok()
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
    }
}

async fn connect(
    addr: SocketAddrV4,
    token: &Token,
    pin: Option<tls::Pin>,
) -> Result<(tls::Client, tls::Pin)> {
    ensure!(valid(addr));
    timeout(Duration::from_secs(5), async {
        let tcp = TcpStream::connect(addr).await?;
        tcp.set_nodelay(true)?;
        let (mut socket, key) = tls::connect(tcp, pin).await?;
        let guest = pin.is_some();
        socket.write_u8(u8::from(guest)).await?;
        socket.write_all(token).await?;
        socket.flush().await?;
        ensure!(socket.read_u8().await? == if guest { 2 } else { 1 });
        Ok((socket, key))
    })
    .await?
}

async fn reserve(directory: &dht::Directory, host: EndpointId) -> Result<(Offer, tls::Client)> {
    let node = directory.node().await?;
    let mut peers = node.get_peers(swarm());
    let mut seen = std::collections::BTreeSet::new();
    let mut attempts = tokio::task::JoinSet::new();
    let mut done = false;
    while !done || !attempts.is_empty() {
        tokio::select! {
            batch=peers.next(),if !done=>{
                let Some(batch)=batch else{done=true;continue};
                for addr in batch{
                    if seen.len()>=6 {done=true;break;}
                    if valid(addr) && seen.insert(addr){
                        attempts.spawn(async move{
                            let token=rand::random();
                            let (socket,relay)=connect(addr,&token,None).await?;
                            let offer=Offer{addr,token,host,relay};
                            Ok::<_,anyhow::Error>((offer,socket))
                        });
                    }
                }
            }
            Some(result)=attempts.join_next()=>if let Ok(Ok(pair))=result{return Ok(pair)}
        }
    }
    bail!("Žádný dobrovolný uzel není dosažitelný.")
}

fn proof_input(offer: &Offer, visitor: EndpointId) -> Vec<u8> {
    [
        b"bitwave/volunteer/guest/2".as_slice(),
        &offer.token,
        &offer.relay,
        offer.host.as_bytes(),
        visitor.as_bytes(),
    ]
    .concat()
}
pub(super) async fn owner(
    directory: &dht::Directory,
    key: &Key,
    host: EndpointId,
    events: &stdq::SyncSender<Output>,
) -> Result<(tls::Client, EndpointId)> {
    let (offer, mut socket) = timeout(Duration::from_secs(18), reserve(directory, host)).await??;
    let mut next = Instant::now();
    loop {
        if next <= Instant::now() {
            timeout(Duration::from_secs(18), directory.offer(key, &offer)).await??;
            let _ = events.try_send(Output::Volunteer("Dobrovolný uzel je připravený.".into()));
            next = Instant::now() + Duration::from_secs(52);
        }
        match timeout(Duration::from_secs(42), socket.read_u8()).await?? {
            1 => continue,
            2 => break,
            _ => bail!("Uzel není dostupný."),
        }
    }
    let greeting = timeout(Duration::from_secs(6), recv(&mut socket)).await??;
    ensure!(greeting.len() == 64);
    let visitor = EndpointId::from_bytes(greeting[..32].try_into()?)?;
    ensure!(visitor != host);
    continuity::verify(key, &proof_input(&offer, visitor), &greeting[32..])?;
    Ok((socket, visitor))
}
pub(super) async fn guest(
    directory: &dht::Directory,
    key: &Key,
    visitor: EndpointId,
) -> Result<(tls::Client, EndpointId)> {
    let offer = timeout(Duration::from_secs(10), directory.read_offer(key)).await??;
    ensure!(offer.host != visitor);
    let (mut socket, _) = connect(offer.addr, &offer.token, Some(offer.relay)).await?;
    let proof = continuity::tag(key, &proof_input(&offer, visitor));
    send(
        &mut socket,
        &[visitor.as_bytes().as_slice(), &proof].concat(),
    )
    .await?;
    Ok((socket, offer.host))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::timeout;

    async fn wait(
        s: &Session,
        what: &'static str,
        accept: impl Fn(&Output) -> bool,
    ) -> Result<Output> {
        timeout(Duration::from_secs(42), async {
            loop {
                while let Ok(ev) = s.rx.try_recv() {
                    if let Output::Failed(e) = &ev {
                        bail!("{e}");
                    }
                    if let Output::Volunteer(t) = &ev {
                        println!("{t}");
                    }
                    if accept(&ev) {
                        return Ok(ev);
                    }
                }
                sleep(Duration::from_millis(12)).await;
            }
        })
        .await
        .context(what)?
    }

    async fn public_test_relay(
        contacts: Vec<SocketAddrV4>,
    ) -> Result<(Node, tokio::task::JoinHandle<()>)> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let SocketAddr::V4(addr) = listener.local_addr()? else {
            unreachable!()
        };
        let pool = Arc::new(Pool {
            advertised: true,
            contacts: Mutex::new(contacts),
            ..Pool::new()?
        });
        let node = Node {
            addr,
            pin: pool.tls.key,
        };
        let server = tokio::spawn(async move {
            let mut tasks = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    Ok((socket,_))=listener.accept()=>{
                        let p=pool.clone();
                        tasks.spawn(async move{let _=p.serve(socket).await;});
                    }
                    Some(_)=tasks.join_next()=>{}
                }
            }
        });
        Ok((node, server))
    }

    #[tokio::test]
    async fn tcp_only_invite_referral_and_failover() -> Result<()> {
        let (backup, second) = public_test_relay(vec![]).await?;
        let (first, primary) = public_test_relay(vec![backup.addr]).await?;
        let room = Ticket(rand::random(), Route::Dht);
        let code = bootstrap::extend(&room, Catalog([Some(first), None, None]))?;
        let start = |name: &str| {
            Session::launch(
                name.into(),
                Some(code.clone()),
                None,
                Fallback::Discover,
                dht::Directory::without_udp(),
                false,
                false,
            )
        };
        let (a, b) = (start("Eva"), start("Petr"));
        for member in [&a, &b] {
            wait(member,"no UDP",|e|matches!(e,Output::Report(Event::State(r)) if r.members.len()==2 && r.members.values().any(|m|m.hybrid && m.volunteer))).await?;
            timeout(Duration::from_secs(8), async {
                while member.public_relays() != 2 {
                    sleep(Duration::from_millis(40)).await;
                }
            })
            .await?;
            let (_, list) = parse_invite(&member.invitation(&room.code()?)?)?;
            ensure!(list.0.contains(&Some(backup)) && list.0.contains(&Some(first)));
        }
        sleep(Duration::from_secs(2)).await;
        primary.abort();
        timeout(Duration::from_secs(8), async {
            while a.public_relays() != 1 || b.public_relays() != 1 {
                sleep(Duration::from_millis(40)).await;
            }
        })
        .await?;
        ensure!(parse_invite(&a.invitation(&room.code()?)?)?.1.0[0] == Some(backup));
        b.tx.try_send(Input::Do(Action::Chat("přes zálohu".into())))
            .unwrap();
        wait(
            &a,
            "backup delivery",
            |e| matches!(e,Output::Post(p) if p.body=="přes zálohu" && !p.historical),
        )
        .await?;
        second.abort();
        Ok(())
    }

    #[tokio::test]
    async fn tcp_only_without_contact_explains_bootstrap() -> Result<()> {
        let s = Session::launch(
            "Eva".into(),
            None,
            None,
            Fallback::Discover,
            dht::Directory::without_udp(),
            false,
            false,
        );
        wait(
            &s,
            "need invite",
            |e| matches!(e,Output::Volunteer(t) if t.contains("Chybí první TCP kontakt")),
        )
        .await?;
        ensure!(s.public_relays() == 0);
        Ok(())
    }

    #[tokio::test]
    async fn automatic_group_requires_advertisement_and_matching_pin() -> Result<()> {
        for advertised in [false, true] {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
            let SocketAddr::V4(addr) = listener.local_addr()? else {
                unreachable!()
            };
            let pool = Pool {
                advertised,
                ..Pool::new()?
            };
            let mut pin = pool.tls.key;
            if advertised {
                pin[0] ^= 1;
            }
            let key = rand::random();
            let id = iroh::SecretKey::from_bytes(&rand::random()).public();
            let target = Destination::Public(addr, Some(pin));
            let (tx, mut rx) = mpsc::channel(10);
            let (client, server) = tokio::join!(connect_mesh(&target, key, id, 0, tx), async {
                pool.serve(listener.accept().await.unwrap().0).await
            });
            ensure!(client.is_err() && server.is_err() && rx.try_recv().is_err());
            ensure!(pool.rooms.lock().unwrap().is_empty());
        }
        Ok(())
    }
    #[tokio::test]
    async fn volunteer_dht_group_without_addresses() -> Result<()> {
        let network = mainline::Testnet::builder(12).build()?;
        let directory = || -> Result<_> {
            Ok(dht::Directory::isolated(
                mainline::Dht::builder()
                    .bootstrap(&network.bootstrap)
                    .bind_address(Ipv4Addr::LOCALHOST)
                    .port(0)
                    .build()?
                    .as_async(),
            ))
        };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let address = listener.local_addr()?;
        let (tx, mut status) = watch::channel(String::new());
        let server = tokio::spawn(run(listener, Some(directory()?), tx));
        timeout(Duration::from_secs(30), async {
            while !status.borrow().contains("Oznámeno") {
                status.changed().await.unwrap();
            }
        })
        .await
        .context("mesh announcement")?;
        let start = |name: &str, ticket| -> Result<_> {
            Ok(Session::launch(
                name.into(),
                ticket,
                None,
                Fallback::Discover,
                directory()?,
                false,
                false,
            ))
        };
        let host = start("Eva", None)?;
        let Output::Invite(code) =
            wait(&host, "invite", |e| matches!(e, Output::Invite(_))).await?
        else {
            unreachable!()
        };
        wait(
            &host,
            "group offered",
            |e| matches!(e,Output::Volunteer(s) if s.contains("Skupinový TCP relay je připravený")),
        )
        .await?;
        let key = parse_ticket(&code)?.0;
        let (offer, _) = directory()?.read_group(&key).await?;
        ensure!(
            offer
                .0
                .iter()
                .flatten()
                .any(|n| SocketAddr::V4(n.addr) == address)
        );
        let b = start("Petr", Some(code.clone()))?;
        let c = start("Hana", Some(code.clone()))?;
        for member in [&host, &b, &c] {
            wait(member,"DHT group",|e|matches!(e,Output::Report(Event::State(r)) if r.members.len()==3 && r.members.values().filter(|m|m.hybrid && m.volunteer && m.links==2).count()==2)).await?;
        }
        host.tx
            .try_send(Input::Do(Action::Chat("všem přes DHT uzel".into())))
            .unwrap();
        for other in [&b, &c] {
            wait(
                other,
                "group delivery",
                |e| matches!(e,Output::Post(p) if p.body=="všem přes DHT uzel" && !p.historical),
            )
            .await?;
        }
        drop(host);
        for other in [&b, &c] {
            wait(
                other,
                "founder left",
                |e| matches!(e,Output::Report(Event::State(r)) if r.members.len()==2),
            )
            .await?;
        }
        let enriched = b.invitation(&code)?;
        ensure!(code != enriched && parse_ticket(&enriched)?.code()? == code);
        let d = Session::launch(
            "Adam".into(),
            Some(enriched),
            None,
            Fallback::Discover,
            dht::Directory::without_udp(),
            false,
            false,
        );
        for member in [&b, &c, &d] {
            wait(member,"group after founder left",|e|matches!(e,Output::Report(Event::State(r)) if r.members.len()==3 && r.members.values().filter(|m|m.hybrid && m.volunteer && m.links==2).count()==2)).await?;
        }
        server.abort();
        Ok(())
    }

    #[tokio::test]
    async fn volunteer_dht_two_clients_no_direct_link() -> Result<()> {
        let network = mainline::Testnet::builder(12).build()?;
        let directory = || -> Result<_> {
            let node = mainline::Dht::builder()
                .bootstrap(&network.bootstrap)
                .bind_address(Ipv4Addr::LOCALHOST)
                .port(0)
                .build()?
                .as_async();
            Ok(dht::Directory::isolated(node))
        };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = listener.local_addr()?.port();
        let (tx, mut status) = watch::channel(String::new());
        let server = tokio::spawn(run_modes(listener, Some(directory()?), tx, false));
        timeout(Duration::from_secs(30), async {
            loop {
                status.changed().await.unwrap();
                if status.borrow().contains("Oznámeno") {
                    break;
                }
            }
        })
        .await
        .context("DHT announcement")?;
        println!("Volunteer announced on isolated Mainline DHT");
        let s = Session::launch("Petr".into(), None, None, true, directory()?, false, false);
        let Output::Invite(code) = wait(&s, "invite", |e| matches!(e, Output::Invite(_))).await?
        else {
            unreachable!()
        };
        wait(
            &s,
            "host reservation",
            |e| matches!(e,Output::Volunteer(t) if t.contains("připravený")),
        )
        .await?;
        let b = Session::launch(
            "Hana".into(),
            Some(code.clone()),
            None,
            true,
            directory()?,
            false,
            false,
        );
        exercise_tunnel(&s, &b).await?;
        timeout(Duration::from_secs(3), async {
            while !status.borrow().contains("1/2") {
                status.changed().await.unwrap();
            }
        })
        .await
        .context("active pairing count")?;
        server.abort();
        let _ = server.await;
        timeout(
            Duration::from_secs(6),
            wait(
                &s,
                "odpojení uzlu",
                |ev| matches!(ev,Output::Report(Event::State(r)) if r.members.len()==1),
            ),
        )
        .await??;
        assert!(
            TcpStream::connect((Ipv4Addr::LOCALHOST, port))
                .await
                .is_err()
        );
        Ok(())
    }

    #[tokio::test]
    async fn configured_tcp_no_udp_or_dht() -> Result<()> {
        local_tcp(None).await
    }

    #[tokio::test]
    #[ignore = "DX12 AV1 rate control over a local TCP volunteer relay"]
    async fn hardware_av1_local_volunteer_rate() -> Result<()> {
        local_tcp(Some(60)).await
    }

    #[tokio::test]
    #[ignore = "Local volunteer TCP relay, 4K AV1 stress with frequent keyframes"]
    async fn hardware_av1_loaded_volunteer_rate() -> Result<()> {
        local_tcp(Some(4)).await
    }

    async fn local_tcp(key_interval: Option<u32>) -> Result<()> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let addr = listener.local_addr()?.to_string();
        let (tx, mut status) = watch::channel(String::new());
        let server = tokio::spawn(run(listener, None, tx));
        let s = Session::launch(
            "Petr".into(),
            None,
            None,
            Fallback::Tcp(addr.clone()),
            dht::Directory::without_udp(),
            true,
            false,
        );
        let Output::Invite(code) = wait(&s, "invite", |e| matches!(e, Output::Invite(_))).await?
        else {
            unreachable!()
        };
        wait(
            &s,
            "TCP ready",
            |e| matches!(e,Output::Volunteer(s) if s.contains("čekám")),
        )
        .await?;
        let b = Session::launch(
            "Hana".into(),
            Some(code),
            None,
            Fallback::Tcp(addr),
            dht::Directory::without_udp(),
            true,
            false,
        );
        exercise_tunnel(&s, &b).await?;
        timeout(Duration::from_secs(3), async {
            while !status.borrow().contains("2 TCP klientů") {
                status.changed().await.unwrap();
            }
        })
        .await?;
        assert!(status.borrow().contains("bez zveřejnění"));
        if let Some(interval) = key_interval {
            measure_relay(&s, &b, interval).await?;
        }
        server.abort();
        Ok(())
    }

    #[tokio::test]
    async fn configured_tcp_recovers_after_disconnect() -> Result<()> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let addr = listener.local_addr()?.to_string();
        let (reset, drop_pair) = oneshot::channel();
        let server = tokio::spawn(async move {
            let mut first = tokio::task::JoinSet::new();
            let pool = Arc::new(Pool::new()?);
            for _ in 0..2 {
                let socket = listener.accept().await?.0;
                let relay = pool.clone();
                first.spawn(async move { relay.serve(socket).await });
            }
            drop_pair.await?;
            first.abort_all();
            while first.join_next().await.is_some() {}
            let (tx, _) = watch::channel(String::new());
            run(listener, None, tx).await
        });
        let start = |name: &str, invite| {
            Session::launch(
                name.into(),
                invite,
                None,
                Fallback::Tcp(addr.clone()),
                dht::Directory::without_udp(),
                false,
                false,
            )
        };
        let a = start("Eva", None);
        let Output::Invite(code) = wait(&a, "invite", |e| matches!(e, Output::Invite(_))).await?
        else {
            unreachable!()
        };
        let b = start("Marek", Some(code));
        let mut signal = Some(reset);
        for n in [2, 1, 2] {
            for client in [&a, &b] {
                wait(
                    client,
                    "reconnect",
                    |e| matches!(e,Output::Report(Event::State(r)) if r.members.len()==n),
                )
                .await?;
            }
            if n == 2
                && !server.is_finished()
                && let Some(tx) = signal.take()
            {
                let _ = tx.send(());
            }
        }
        b.tx.try_send(Input::Do(Action::Chat("obnoveno".into())))
            .unwrap();
        wait(
            &a,
            "chat after reconnect",
            |o| matches!(o,Output::Post(p) if p.body=="obnoveno" && !p.historical),
        )
        .await?;
        server.abort();
        Ok(())
    }
    #[tokio::test]
    async fn configured_tcp_after_direct_timeout() -> Result<()> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let addr = listener.local_addr()?.to_string();
        let (tx, _) = watch::channel(String::new());
        let server = tokio::spawn(run(listener, None, tx));
        // Real UDP sockets, but discovery is suppressed in the volunteer
        // test fixture. Fallback must work even when bind() succeeds.
        let a = Session::configured(
            "Eva".into(),
            None,
            None,
            Fallback::Tcp(addr.clone()),
            false,
            false,
        );
        let Output::Invite(code) = wait(&a, "invite", |e| matches!(e, Output::Invite(_))).await?
        else {
            unreachable!()
        };
        let started = Instant::now();
        let b = Session::configured(
            "Adam".into(),
            Some(code),
            None,
            Fallback::Tcp(addr),
            false,
            false,
        );
        for client in [&a, &b] {
            wait(client,"tcp fallback",|e|matches!(e,Output::Report(Event::State(r)) if r.members.values().any(|m|m.volunteer&&m.hybrid))).await?;
        }
        ensure!(started.elapsed() >= Duration::from_secs(5));
        server.abort();
        Ok(())
    }
    #[tokio::test]
    async fn configured_tcp_replaces_degraded_direct_path() -> Result<()> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let addr = listener.local_addr()?.to_string();
        let server = tokio::spawn(run(listener, None, watch::channel(String::new()).0));
        let start = |name: &str, ticket| {
            Session::configured(
                name.into(),
                ticket,
                None,
                Fallback::Tcp(addr.clone()),
                true,
                false,
            )
        };
        let host = start("Petr", None);
        let Output::Invite(code) =
            wait(&host, "invite", |o| matches!(o, Output::Invite(_))).await?
        else {
            unreachable!()
        };
        let guest = start("Jan", Some(code));
        for s in [&host, &guest] {
            wait(s,"initial direct",|e|matches!(e,Output::Report(Event::State(r)) if r.members.values().any(|m|m.hybrid && !m.volunteer && m.via.is_none()))).await?;
            s.metrics
                .simulate_slow_direct
                .store(true, Ordering::Relaxed);
        }
        for s in [&host, &guest] {
            wait(s,"negotiated TCP switch",|e|matches!(e,Output::Report(Event::State(r)) if r.members.values().any(|m|m.hybrid && m.volunteer))).await?;
        }
        guest
            .tx
            .try_send(Input::Do(Action::Chat("po změně cesty".into())))
            .unwrap();
        wait(
            &host,
            "chat on new path",
            |o| matches!(o,Output::Post(p) if p.body=="po změně cesty" && !p.historical),
        )
        .await?;
        server.abort();
        Ok(())
    }
    #[tokio::test]
    async fn configured_tcp_eleven_members() -> Result<()> {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let addr = socket.local_addr()?.to_string();
        let server = tokio::spawn(run(socket, None, watch::channel(String::new()).0));
        let start = |i: usize, invite| {
            Session::launch(
                format!("Host{i}"),
                invite,
                None,
                Fallback::Tcp(addr.clone()),
                dht::Directory::without_udp(),
                false,
                false,
            )
        };
        let host = start(0, None);
        let Output::Invite(code) =
            wait(&host, "invite", |o| matches!(o, Output::Invite(_))).await?
        else {
            unreachable!()
        };
        let mut clients = vec![host];
        const MEMBERS: usize = 11;
        for i in 1..MEMBERS {
            clients.push(start(i, Some(code.clone())));
        }
        let mut links = [0; MEMBERS];
        timeout(Duration::from_secs(40), async {
            loop {
                for (n, c) in clients.iter().enumerate() {
                    while let Ok(event) = c.rx.try_recv() {
                        match event {
                            Output::Report(Event::State(r)) => {
                                links[n] = r
                                    .members
                                    .values()
                                    .filter(|m| m.volunteer && m.hybrid && m.links == MEMBERS - 1)
                                    .count()
                            }
                            Output::Failed(e) => bail!("{e}"),
                            _ => {}
                        }
                    }
                }
                if links.iter().all(|n| *n == MEMBERS - 1) {
                    return Ok::<_, anyhow::Error>(());
                }
                sleep(Duration::from_millis(30)).await;
            }
        })
        .await
        .with_context(|| format!("incomplete TCP mesh: {links:?}"))??;
        clients[0]
            .tx
            .try_send(Input::Do(Action::Chat("všem".into())))
            .unwrap();
        for c in &clients[1..] {
            wait(
                c,
                "full room chat",
                |e| matches!(e,Output::Post(p) if p.body=="všem" && !p.historical),
            )
            .await?;
        }
        server.abort();
        Ok(())
    }
    #[tokio::test]
    async fn configured_tcp_mesh_failover() -> Result<()> {
        let mut nodes = vec![];
        let mut servers = vec![];
        for _ in 0..2 {
            let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
            nodes.push(socket.local_addr()?.to_string());
            servers.push(tokio::spawn(run(
                socket,
                None,
                watch::channel(String::new()).0,
            )));
        }
        let start = |name: &str, ticket| {
            Session::launch(
                name.into(),
                ticket,
                None,
                Fallback::Tcp(nodes.join(",")),
                dht::Directory::without_udp(),
                false,
                false,
            )
        };
        let a = start("Eva", None);
        let Output::Invite(code) = wait(&a, "invite", |o| matches!(o, Output::Invite(_))).await?
        else {
            unreachable!()
        };
        let b = start("Petr", Some(code.clone()));
        let c = start("Hana", Some(code));
        for client in [&a, &b, &c] {
            wait(client,"full TCP mesh",|o|matches!(o,Output::Report(Event::State(r)) if r.members.len()==3 && r.members.values().filter(|m|m.hybrid && m.volunteer && m.links==2).count()==2)).await?;
        }
        sleep(Duration::from_secs(2)).await;
        servers[0].abort();
        sleep(Duration::from_millis(800)).await;
        for (i, sender) in [&a, &b, &c].into_iter().enumerate() {
            let msg = format!("po výpadku {i}");
            sender
                .tx
                .try_send(Input::Do(Action::Chat(msg.clone())))
                .unwrap();
            for (j, receiver) in [&a, &b, &c].into_iter().enumerate() {
                if j != i {
                    let event = wait(receiver, "delivery without reconnect", |o| {
                        matches!(o,Output::Post(p) if !p.historical && p.body==msg)
                            || matches!(o,Output::Report(Event::State(r)) if r.members.len()!=3)
                    })
                    .await?;
                    ensure!(matches!(event, Output::Post(_)));
                }
            }
        }
        a.tx.try_send(Input::Do(Action::ShareWithSound)).unwrap();
        for viewer in [&b, &c] {
            wait(
                viewer,
                "three-member sharing",
                |e| matches!(e,Output::Report(Event::State(r)) if r.sharing.is_some() && r.sound),
            )
            .await?;
        }
        let mut enc = crate::video::Compressor::new(crate::video::Quality::default())?;
        let frame = enc.encode(&crate::video::sample(640, 360), true)?;
        a.tx.try_send(Input::Screen(frame.into())).unwrap();
        timeout(Duration::from_secs(8), async {
            while b.latest.borrow().is_none() || c.latest.borrow().is_none() {
                sleep(Duration::from_millis(15)).await;
            }
        })
        .await
        .context("TCP fan-out")?;
        timeout(Duration::from_secs(7), async {
            while a
                .metrics
                .topology
                .lock()
                .unwrap()
                .iter()
                .filter(|e| e.tcp == Some(2) && e.remote.is_some())
                .count()
                != 2
            {
                sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .context("telemetry via second TCP relay")?;
        servers[1].abort();
        Ok(())
    }
    async fn measure_relay(s: &Session, b: &Session, key_interval: u32) -> Result<()> {
        use crate::{
            metrics::Rate,
            video::{Compressor, Quality, negotiation::Offer},
        };
        let q = Quality {
            height: 2160,
            kbps: 32_000,
            ..Quality::default()
        };
        let offer = Offer::new((3840, 2160), q);
        let mut moving = crate::av1::benchmark::moving_video(q)?;
        let mut enc = Compressor::new(q)?;
        let mut controller = Rate::default();
        // exercise_tunnel already decoded a small connectivity probe.
        let initial_frames = b.metrics.snapshot().frames;
        let mut high = 0;
        let mut throughput = Vec::new();
        let mut reports = 0;
        let mut sent = 0;
        let mut last = None;
        let mut cadence = tokio::time::interval(q.period());
        cadence.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(17) {
            cadence.tick().await;
            let sample = s.metrics.snapshot();
            let state = controller.update(q, offer, sample, std::time::Instant::now());
            if last != Some(state.tick) {
                last = Some(state.tick);
                if sample.link.volunteer
                    && sample.link.receivers == 1
                    && sample.link.relay_written > 0
                {
                    high = high.max(state.cap);
                    throughput.push(sample.link.received_kbps.unwrap());
                    reports += 1;
                    println!(
                        "relay t={} cap={} target={} video={:?} received={:?} fps={:?}",
                        start.elapsed().as_secs(),
                        state.cap,
                        state.target,
                        state.actual,
                        sample.link.received_kbps,
                        sample.link.received_fps
                    );
                }
            }
            if s.metrics.video.paced() {
                continue;
            }
            assert!(enc.reconfigure(Quality {
                kbps: state.target,
                ..q
            })?);
            let input = moving(sent)?;
            let frame = enc.encode(
                &input,
                sent.is_multiple_of(key_interval) || s.metrics.video.take_key(),
            )?;
            s.metrics
                .frame(offer.dimensions(), frame.len(), state.target, "test");
            s.tx.try_send(Input::Screen(frame.into())).unwrap();
            sent += 1;
        }
        // Include packets still in transit without extending the sampling window.
        let deadline = Instant::now() + Duration::from_secs(2);
        let decoded = loop {
            let received = b.metrics.snapshot().frames.saturating_sub(initial_frames);
            if received >= u64::from(sent) || Instant::now() >= deadline {
                break received;
            }
            sleep(Duration::from_millis(10)).await;
        };
        println!("sent={sent} decoded={decoded} reports={reports} highest_budget={high}");
        assert!(decoded > 300 && decoded <= u64::from(sent) && reports >= 6 && high <= q.kbps);
        assert!(
            decoded * 10 >= u64::from(sent) * 9,
            "relay delivered less than 90%"
        );
        throughput.sort_unstable();
        let median =
            (throughput[(throughput.len() - 1) / 2] + throughput[throughput.len() / 2]) / 2;
        println!("key_interval={key_interval} receiver_median_kbps={median}");
        if key_interval == 60 {
            assert!(high > 24_000);
        } else {
            assert!(median >= 12_000 && throughput.iter().filter(|v| **v >= 16_000).count() >= 3);
        }
        Ok(())
    }

    async fn exercise_tunnel(s: &Session, b: &Session) -> Result<()> {
        for client in [s, b] {
            wait(client,"tunnel",|e|matches!(e,Output::Report(Event::State(r)) if r.members.len()==2 && r.members.values().filter(|m|m.volunteer && m.hybrid).count()==1)).await?;
        }
        let message = "soukromá zpráva!".repeat(100);
        s.tx.try_send(Input::Do(Action::Chat(message.clone())))
            .unwrap();
        wait(
            b,
            "guest chat",
            |e| matches!(e,Output::Post(p) if !p.historical && p.body==message),
        )
        .await?;
        for c in [s, b] {
            c.tx.try_send(Input::Do(Action::Call {
                listening: true,
                mic: true,
            }))
            .unwrap();
        }
        let Output::Report(Event::State(room))=wait(b,"calls",|e|matches!(e,Output::Report(Event::State(r)) if r.members.values().filter(|m|m.mic).count()==2)).await? else{unreachable!()};
        let guest = room.members.values().find(|m| m.name == "Hana").unwrap().id;
        let host = room.members.values().find(|m| m.name == "Petr").unwrap().id;
        s.tx.try_send(Input::BlockDirect(guest, true)).unwrap();
        b.tx.try_send(Input::BlockDirect(host, true)).unwrap();
        b.tx.try_send(Input::Voice(vec![22; VOICE_BYTES])).unwrap();
        timeout(Duration::from_secs(4), async {
            while s.mixer.first(guest).is_none() {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .context("microphone")?;
        s.tx.try_send(Input::Do(Action::ShareWithSound)).unwrap();
        wait(
            b,
            "sharing",
            |e| matches!(e,Output::Report(Event::State(r)) if r.sharing.is_some() && r.sound),
        )
        .await?;
        s.tx.try_send(Input::Sound(
            vec![12; crate::app_sound::BYTES],
            crate::metrics::clock::micros(),
        ))
        .unwrap();
        let mut enc = crate::video::Compressor::new(crate::video::Quality::default())?;
        let raw = crate::video::sample(640, 360);
        let frame = enc.encode(&raw, true)?;
        s.tx.try_send(Input::Screen(frame.into())).unwrap();
        timeout(Duration::from_secs(8), async {
            while b.latest.borrow().is_none() || b.track.len() == 0 {
                sleep(Duration::from_millis(15)).await;
            }
        })
        .await
        .context("screen and application sound")?;
        println!(
            "Two members only, QUIC chat, voice, shared audio and video via non-member passed"
        );
        Ok(())
    }

    #[tokio::test]
    async fn volunteer_rejects_changed_pin_before_pairing() -> Result<()> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let SocketAddr::V4(addr) = listener.local_addr()? else {
            unreachable!()
        };
        let pool = Pool::new()?;
        let mut wrong = pool.tls.key;
        wrong[0] ^= 1;
        let (client, server) = tokio::join!(connect(addr, &[1; 32], Some(wrong)), async {
            pool.serve(listener.accept().await.unwrap().0).await
        });
        ensure!(client.is_err() && server.is_err() && pool.waiting.lock().unwrap().is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn reject_unknown_pair_and_invalid_sizes() -> Result<()> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let SocketAddr::V4(addr) = listener.local_addr()? else {
            unreachable!()
        };
        let pool = Pool::new()?;
        let (result, _) = tokio::join!(connect(addr, &[0; 32], Some(pool.tls.key)), async {
            pool.serve(listener.accept().await.unwrap().0).await
        });
        ensure!(result.is_err() && pool.bytes.load(Ordering::Relaxed) == 0);
        for n in [0u16, 15, 2049, 65535] {
            ensure!(recv(&mut n.to_be_bytes().as_slice()).await.is_err());
        }
        assert!(!valid("192.168.1.1:42541".parse()?));
        assert!(!valid("203.0.113.1:42541".parse()?));
        Ok(())
    }
}
