use super::*;
use socket2::{Domain, Protocol, Socket, Type};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use tokio::{net::UdpSocket, time::Instant};

const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 82, 32);
const PORT: u16 = 42539;
const MAGIC: &[u8] = b"BitWave/lan/public/3\0";
#[cfg(test)]
use super::public_rooms::Listing;
pub type Tag = [u8; 16];

pub(super) fn tag(ticket: &Ticket) -> Tag {
    continuity::tag(
        &ticket.0,
        if ticket.anchor().is_some(){
            b"BitWave/lan/members/1"
        } else if ticket.envelope().is_some() {
            b"BitWave/lan/locked/1"
        } else if ticket.listing().is_some() {
            b"BitWave/lan/public/1"
        } else {
            b"ozvena/lan/room/1"
        },
    )[..16]
        .try_into()
        .unwrap()
}
pub fn room_tag(code: &str) -> Option<Tag> {
    parse_ticket(code).ok().map(|t| tag(&t))
}
pub fn label(tag: Tag) -> String {
    format!("Místnost {:02X}{:02X}{:02X}", tag[0], tag[1], tag[2])
}

use super::gossip::{self, Announcement, Pool};
use std::sync::Mutex;
#[derive(Clone, Serialize, Deserialize)]
struct Broadcast {
    ad: Announcement,
    port: u16,
}
#[derive(Clone)]
pub struct Nearby {
    pub tag: Tag,
    pub count: usize,
    pub capacity: usize,
    ad: Announcement,
    addr: Option<EndpointAddr>,
    source: &'static str,
    expires: Instant,
    pub latency: Option<u64>,
    pub unreachable: bool,
}
impl Nearby {
    pub fn title(&self) -> &str {
        &self.ad.listing.room.title
    }
    pub fn source(&self) -> &'static str {
        self.source
    }
    pub fn live_only(&self) -> bool {
        self.ad.listing.room.live_only
    }
    pub fn full(&self) -> bool {
        self.count >= self.capacity && (self.latency.is_some() || self.source == "LAN")
    }
    fn new(ad: Announcement, addr: Option<EndpointAddr>, source: &'static str) -> Result<Self> {
        let now = dht::millis()?;
        let tag = ad.check(now)?;
        ensure!(source != "LAN" || ad.updated >= now - 4000);
        let lifetime = if source == "LAN" { 4_000 } else { gossip::TTL };
        let remaining = (ad.updated + lifetime - now).min(lifetime);
        Ok(Self {
            tag,
            count: ad.listing.count as usize,
            capacity: ad.listing.capacity.0,
            ad,
            addr,
            source,
            expires: Instant::now() + Duration::from_millis(remaining as u64),
            latency: None,
            unreachable: false,
        })
    }
    pub(super) fn join(self) -> Result<(Ticket, Option<EndpointAddr>)> {
        ensure!(!self.full(), "Místnost je plná.");
        ensure!(
            self.count > 0 && self.expires > Instant::now(),
            "Záznam vypršel. Obnov seznam."
        );
        let ticket = self.ad.listing.validated()?;
        ensure!(tag(&ticket) == self.tag);
        Ok((ticket, self.addr))
    }
}
fn decode(bytes: &[u8], mut source: SocketAddr) -> Option<Nearby> {
    if bytes.len() > 320 {
        return None;
    }
    let (b, rest) = postcard::take_from_bytes::<Broadcast>(bytes.strip_prefix(MAGIC)?).ok()?;
    if !rest.is_empty() || b.port == 0 || source.ip().is_unspecified() || source.ip().is_multicast()
    {
        return None;
    }
    source.set_port(b.port);
    let addr = EndpointAddr::new(b.ad.issuer).with_ip_addr(source);
    Nearby::new(b.ad, Some(addr), "LAN").ok()
}

pub(super) struct Advert {
    task: tokio::task::JoinHandle<()>,
    pub server: gossip::Server,
    stop: watch::Sender<bool>,
}
impl Drop for Advert {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Advert {
    pub(super) async fn withdraw(&mut self) {
        self.server.stop.send_replace(true);
        self.stop.send_replace(true);
        let _ = timeout(Duration::from_millis(350), &mut self.task).await;
    }
    pub(super) fn start(
        room: PublicRoom,
        mut roster: watch::Receiver<continuity::Roster>,
        ep: Endpoint,
        directory: dht::Directory,
        events: stdq::SyncSender<Output>,
    ) -> Self {
        let source = gossip::Source::new(ep.clone(), room, roster.clone());
        let server = gossip::Server::new(source.clone());
        let (stop, mut leaving) = watch::channel(false);
        let mut lan_stop = leaving.clone();
        let task = tokio::spawn(async move {
            let lan = async {
                if let Err(e) = announce(&source, &mut lan_stop, &ep).await {
                    let _ =
                        events.try_send(Output::LanError(format!("Zveřejnění v LAN selhalo. {e}")));
                }
            };
            let internet = async {
                loop {
                    let state =
                        |r: &continuity::Roster| (r.addresses.len(), r.rank() == 0, r.capacity);
                    let current = state(&roster.borrow_and_update());
                    let started = Instant::now();
                    if current.1 {
                        let Ok(ad) = source.sign(false) else {
                            return;
                        };
                        let success = tokio::select! {
                            _=leaving.changed()=>break,
                            r=timeout(Duration::from_secs(38),directory.publish_public(ad))=>matches!(r,Ok(Ok(()))),
                        };
                        let _ = events.try_send(Output::PublicStatus(if success {
                            "Nabídka v DHT byla zveřejněna."
                        } else {
                            "Zápis do veřejného seznamu DHT selhal. Zkusím to znovu."
                        }));
                    } else {
                        let _ = events
                            .try_send(Output::PublicStatus("Nabídku v DHT obnovuje jiný člen."));
                    }
                    // Coalesce bursts. Roster refreshes with no change of
                    // publisher or occupancy must not trigger writes.
                    loop {
                        tokio::select! {
                            _=leaving.changed()=>break,
                            _=tokio::time::sleep_until(started+Duration::from_secs(24))=>break,
                            r=roster.changed()=>{
                                if r.is_err(){return;}
                                if state(&roster.borrow())!=current{break;}
                            }
                        }
                    }
                    if *leaving.borrow() {
                        break;
                    }
                    tokio::select! {
                        _=leaving.changed()=>break,
                        _=tokio::time::sleep_until(started+Duration::from_secs(3))=>{}
                    }
                }
                if roster.borrow().addresses.len() == 1
                    && let Ok(ad) = source.sign(true)
                {
                    let _ = directory.publish_public(ad).await;
                }
            };
            tokio::join!(lan, internet);
        });
        Self { task, server, stop }
    }
}

async fn announce(
    source: &gossip::Source,
    stop: &mut watch::Receiver<bool>,
    ep: &Endpoint,
) -> Result<()> {
    let port = ep
        .bound_sockets()
        .into_iter()
        .find(|a| a.is_ipv4())
        .context("Chybí IPv4")?
        .port();
    let sender = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    sender.set_nonblocking(true)?;
    if cfg!(test) {
        sender.set_multicast_if_v4(&Ipv4Addr::LOCALHOST)?;
    }
    sender.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0).into())?;
    let socket = UdpSocket::from_std(sender.into())?;
    socket.set_multicast_ttl_v4(1)?;
    socket.set_multicast_loop_v4(true)?;
    let dest = GROUP;
    let mut tick = tokio::time::interval(Duration::from_millis(800));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        let leaving = tokio::select! {_=tick.tick()=>false,_=stop.changed()=>true};
        let packet = Broadcast {
            ad: source.sign(leaving)?,
            port,
        };
        let mut data = MAGIC.to_vec();
        data.extend(postcard::to_allocvec(&packet)?);
        let _ = socket.send_to(&data, (dest, PORT)).await;
        if leaving {
            return Ok(());
        }
    }
}

fn merge_public(snapshot: &mut Snapshot, ad: Announcement, source: &'static str) {
    if let Ok(room) = Nearby::new(ad, None, source)
        && snapshot
            .internet
            .get(&room.tag)
            .is_none_or(|old| room.ad.newer(&old.ad))
    {
        snapshot.internet.insert(room.tag, room);
    }
}

async fn public_lookup(
    tx: &watch::Sender<Snapshot>,
    mut demand: watch::Receiver<usize>,
    focus: watch::Receiver<Vec<Tag>>,
) {
    let directory = dht::Directory::default();
    let pool = Arc::new(Mutex::new(Pool::default()));
    let scan = async {
        loop {
            demand.borrow_and_update();
            let result = directory
                .scan_public(demand.clone(), |ad| {
                    if let Ok(now) = dht::millis() {
                        pool.lock().unwrap().accept(ad.clone(), now);
                    }
                    tx.send_modify(|s| {
                        s.catalog_error = None;
                        merge_public(s, ad, "DHT");
                    });
                })
                .await;
            tx.send_modify(|s| {
                s.catalog_error = (result.is_err() && !cfg!(test)).then(|| {
                    "Veřejný seznam DHT není dostupný. Vyhledávání v LAN pokračuje.".into()
                })
            });
            tokio::select! {
                _=tokio::time::sleep(Duration::from_secs(18))=>{},
                _=demand.changed()=>{}
            }
        }
    };
    tokio::join!(scan, live_checks(tx, focus, &directory, pool.clone()));
}

#[derive(Clone)]
struct Check {
    last: Instant,
    live: Option<(Instant, usize, u64, EndpointAddr, usize)>,
    failures: u8,
}
impl Check {
    fn apply(&self, r: &mut Nearby) {
        if let Some((at, count, ms, addr, capacity)) = &self.live
            && at.elapsed() < Duration::from_secs(15)
        {
            if r.source != "LAN" {
                r.count = *count;
                r.capacity = *capacity;
                r.addr = Some(addr.clone());
            }
            r.latency = Some(*ms);
        } else if self.failures >= 2
            && self.last.elapsed() < Duration::from_secs(25)
            && r.source != "LAN"
        {
            r.unreachable = true;
        }
    }
}

async fn listen_for_change(
    conn: Connection,
    tag: Tag,
    since: i64,
    observer: watch::Sender<Snapshot>,
    pool: Arc<Mutex<Pool>>,
) {
    let Ok(Ok(ad)) = timeout(Duration::from_secs(7), gossip::change(&conn, tag, since)).await
    else {
        return;
    };
    if let Ok(now) = dht::millis() {
        pool.lock().unwrap().accept(ad.clone(), now);
    }
    observer.send_modify(|s| {
        if let Some(check) = s.checks.get_mut(&tag)
            && let Some((at, count, _, addr, capacity)) = &mut check.live
            && addr.id == ad.issuer
        {
            *count = ad.listing.count as usize;
            *capacity = ad.listing.capacity.0;
            *at = Instant::now();
            if *count == 0 {
                check.live = None;
            }
        }
        if s.internet.contains_key(&tag) {
            merge_public(s, ad, "QUIC");
        }
    });
}

async fn live_checks(
    tx: &watch::Sender<Snapshot>,
    mut focus: watch::Receiver<Vec<Tag>>,
    directory: &dht::Directory,
    pool: Arc<Mutex<Pool>>,
) {
    let Ok(ep) = security::endpoint(presets::Minimal)
        .relay_mode(iroh::RelayMode::Disabled)
        .bind()
        .await
    else {
        return;
    };
    let mut pending = std::collections::BTreeSet::new();
    let mut jobs = tokio::task::JoinSet::new();
    let mut pushes = tokio::task::JoinSet::new();
    let mut tick = tokio::time::interval(Duration::from_millis(350));
    loop {
        tokio::select! {
            _=tick.tick()=>{},
            r=focus.changed()=>if r.is_err(){return;},
            Some(_)=pushes.join_next()=>{}
            Some(result)=jobs.join_next()=>{
                let Ok((tag,result))=result else{continue;};
                pending.remove(&tag);
                tx.send_modify(|s|{
                    let check=s.checks.entry(tag).or_insert(Check{last:Instant::now(),live:None,failures:0});
                    check.last=Instant::now();
                    if let Ok(Ok(gossip::Observation{current,changes,contact,latency,conn}))=result{
                        if pushes.len()<16{
                            pushes.spawn(listen_for_change(conn,tag,current.updated,tx.clone(),pool.clone()));
                        }
                        check.live=Some((Instant::now(),current.listing.count as usize,latency.as_millis().max(1) as u64,contact,current.listing.capacity.0));
                        check.failures=0;
                        if s.internet.contains_key(&tag){merge_public(s,current,"QUIC");}
                        for ad in changes{merge_public(s,ad,"Gossip");}
                    }else{check.failures=check.failures.saturating_add(1);}
                });
            }
        }
        let visible = focus.borrow().clone();
        for tag in visible {
            if jobs.len() >= 4 {
                break;
            }
            if pending.contains(&tag) {
                continue;
            }
            let (room, cached) = {
                let s = tx.borrow();
                let Some(room) = s
                    .rooms
                    .get(&tag)
                    .filter(|v| v.count > 0)
                    .or_else(|| s.internet.get(&tag))
                else {
                    continue;
                };
                if room.count == 0 || room.expires <= Instant::now() {
                    continue;
                }
                let check = s.checks.get(&tag);
                if check.is_some_and(|c| c.last.elapsed() < Duration::from_secs(6)) {
                    continue;
                }
                let cached = check
                    .filter(|c| c.failures == 0)
                    .and_then(|c| c.live.as_ref())
                    .map(|r| r.3.clone());
                (room.clone(), cached)
            };
            pending.insert(tag);
            let (ep, d, pool) = (ep.clone(), directory.clone(), pool.clone());
            jobs.spawn(async move {
                let task = async {
                    let addr = if let Some(contact) = room.addr.or(cached) {
                        contact
                    } else {
                        // Deltas never carry IPs. Resolve a contact separately
                        // and apply the existing public-address policy.
                        let (contact, _) = d.record(&room.ad.listing.validated()?.0, 0).await?;
                        ensure!(contact.id == room.ad.issuer);
                        contact
                    };
                    timeout(Duration::from_secs(3), gossip::probe(&ep, addr, tag, pool)).await?
                };
                (tag, timeout(Duration::from_secs(8), task).await)
            });
        }
    }
}

fn listen() -> Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.set_nonblocking(true)?;
    let ip = if cfg!(test) {
        Ipv4Addr::LOCALHOST
    } else {
        Ipv4Addr::UNSPECIFIED
    };
    socket.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PORT).into())?;
    socket.join_multicast_v4(&GROUP, &ip)?;
    Ok(UdpSocket::from_std(socket.into())?)
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub rooms: BTreeMap<Tag, Nearby>,
    internet: BTreeMap<Tag, Nearby>,
    checks: BTreeMap<Tag, Check>,
    pub known: BTreeMap<Tag, Option<(usize, usize)>>,
    pub nat: std::collections::BTreeSet<Tag>,
    pub volunteers: std::collections::BTreeSet<Tag>,
    pub error: Option<String>,
    probe_error: Option<String>,
    catalog_error: Option<String>,
}
pub struct Browser {
    demand: watch::Sender<usize>,
    focus: watch::Sender<Vec<Tag>>,
    rx: watch::Receiver<Snapshot>,
    stop: Option<oneshot::Sender<()>>,
}
impl Drop for Browser {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}
impl Browser {
    pub fn visible(&self, tags: Vec<Tag>, requested: usize) {
        self.focus.send_if_modified(|old| {
            if *old != tags {
                *old = tags;
                true
            } else {
                false
            }
        });
        self.demand.send_if_modified(|n| {
            if *n < requested {
                *n = requested;
                true
            } else {
                false
            }
        });
    }
    pub fn snapshot(&self) -> Snapshot {
        let mut snapshot = self.rx.borrow().clone();
        let now = Instant::now();
        snapshot.rooms.retain(|_, r| r.expires > now && r.count > 0);
        for (tag, room) in std::mem::take(&mut snapshot.internet) {
            if room.expires > now && room.count > 0 {
                snapshot.rooms.entry(tag).or_insert(room);
            }
        }
        for (tag, room) in &mut snapshot.rooms {
            if let Some(check) = snapshot.checks.get(tag) {
                check.apply(room);
            }
        }
        snapshot.error = snapshot
            .error
            .or(snapshot.probe_error.take())
            .or(snapshot.catalog_error.take());
        snapshot
    }
    #[cfg(test)]
    pub fn start(entries: Vec<history::Saved>) -> Self {
        Self::configured(entries, false)
    }
    pub fn configured(entries: Vec<history::Saved>, volunteers: bool) -> Self {
        let (tx, rx) = watch::channel(Snapshot::default());
        let (cancel, stop) = oneshot::channel();
        let (demand, limit) = watch::channel(24);
        let (focus, visible) = watch::channel(Vec::new());
        std::thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(anyhow::Error::from)
                .and_then(|rt| {
                    rt.block_on(async {
                        tokio::select! {
                            _=stop=>Ok(()),
                            _=public_lookup(&tx,limit,visible)=>Ok(()),
                            r=browse(&tx,entries,volunteers)=>r
                        }
                    })
                });
            if let Err(e) = result {
                tx.send_modify(|s| s.error = Some(format!("Vyhledávání se nezdařilo. {e}")));
            }
        });
        Self {
            rx,
            stop: Some(cancel),
            demand,
            focus,
        }
    }
}

async fn browse(
    tx: &watch::Sender<Snapshot>,
    entries: Vec<history::Saved>,
    volunteers: bool,
) -> Result<()> {
    let mut changes = autonet::Monitor::start();
    let mut udp: Option<UdpSocket> = None;
    let mut retry = Instant::now();
    let mut probes = tokio::task::JoinSet::new();
    let mut recheck = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut buf = vec![0; 321];
    let mut lan_rate = BTreeMap::<std::net::IpAddr, (Instant, u8)>::new();
    loop {
        tokio::select! {
            _=changes.changed()=>{
                udp=None;
                retry=Instant::now();
                probes.abort_all();
                recheck=Instant::now();
                tx.send_replace(Snapshot::default());
            }
            Some(result)=probes.join_next()=>{
                if let Ok(Err(e))=result{
                    tx.send_modify(|s|s.probe_error=Some(format!("Kontrolu uložených místností zopakuji. {e}")));
                    recheck=Instant::now()+Duration::from_secs(10);
                }
            }
            _=tick.tick()=>{
                if !entries.is_empty() && probes.is_empty() && Instant::now()>=recheck{
                    let updates=tx.clone();
                    let rooms=entries.clone();
                    probes.spawn(async move{probe_saved(rooms,&updates,volunteers).await});
                }
                if udp.is_none() && Instant::now()>=retry{
                    match listen(){
                        Ok(socket)=>{
                            udp=Some(socket);
                            tx.send_modify(|s|s.error=None);
                        }
                        Err(e)=>{
                            retry=Instant::now()+Duration::from_secs(5);
                            tx.send_modify(|s|s.error=Some(format!("LAN není dostupná. Pokus zopakuji. {e}")));
                        }
                    }
                }
                tx.send_if_modified(|s|{
                    let len=s.rooms.len()+s.internet.len();
                    s.rooms.retain(|_,r|r.expires>Instant::now());
                    s.internet.retain(|_,r|r.expires>Instant::now());
                    s.checks.retain(|_,c|c.last.elapsed()<Duration::from_secs(60));
                    s.rooms.len()+s.internet.len()!=len
                });
            }
            result=async{udp.as_ref().unwrap().recv_from(&mut buf).await}, if udp.is_some()=>{
                let Ok((n,from))=result else{udp=None;retry=Instant::now()+Duration::from_secs(2);continue;};
                lan_rate.retain(|_,(t,_)|t.elapsed()<Duration::from_secs(1));
                if lan_rate.len()>=256 && !lan_rate.contains_key(&from.ip()){continue;}
                let rate=lan_rate.entry(from.ip()).or_insert((Instant::now(),0));
                if rate.1>=24{continue;}
                rate.1+=1;
                if let Some(room)=decode(&buf[..n],from){
                    tx.send_modify(|s|{
                        if s.rooms.get(&room.tag).is_none_or(|old|room.ad.newer(&old.ad)){s.rooms.insert(room.tag,room);}
                    });
                }
            }
        };
    }
}

async fn probe_saved(
    mut entries: Vec<history::Saved>,
    tx: &watch::Sender<Snapshot>,
    volunteers: bool,
) -> Result<()> {
    let ep = security::endpoint(presets::Minimal)
        .relay_mode(iroh::RelayMode::Disabled)
        .bind()
        .await?;
    tx.send_if_modified(|s| s.probe_error.take().is_some());
    let directory = dht::Directory::default();
    entries.sort_by_key(|e| !e.pinned);
    loop {
        let mut probes = tokio::task::JoinSet::new();
        for entry in entries.iter().take(10) {
            let Ok(ticket) = parse_ticket(&entry.code) else {
                continue;
            };
            if !ticket.direct() || epoch::check(&ticket).is_err() {
                continue;
            }
            let ep = ep.clone();
            let directory = directory.clone();
            probes.spawn(async move {
                let key = tag(&ticket);
                let secret = ticket.0;
                let count = timeout(
                    Duration::from_secs(12),
                    directory.find(&ep, Arc::new(ticket), false),
                )
                .await
                .ok()
                .and_then(Result::ok)
                .map(|r| (r.addresses.len(), r.capacity.0));
                let (nat, offer) = tokio::join!(
                    async {
                        count.is_none()
                            && timeout(Duration::from_secs(6), directory.has_nat_record(&secret))
                                .await
                                .unwrap_or(false)
                    },
                    async {
                        volunteers
                            && count.is_none()
                            && timeout(Duration::from_secs(7), directory.has_relay(&secret))
                                .await
                                .unwrap_or(false)
                    }
                );
                (key, count, nat, offer)
            });
        }
        if entries.len() > 10 {
            entries.rotate_left(10);
        }
        while let Some(Ok((key, count, nat, offer))) = probes.join_next().await {
            tx.send_modify(|s| {
                s.known.insert(key, count);
                if offer {
                    s.volunteers.insert(key);
                } else {
                    s.volunteers.remove(&key);
                }
                if nat {
                    s.nat.insert(key);
                } else {
                    s.nat.remove(&key);
                }
            });
        }
        tokio::time::sleep(Duration::from_secs(25)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_advert_roundtrip_limits_and_lan_preference() -> Result<()> {
        let room = PublicRoom {
            id: rand::random(),
            title: "Hry".into(),
            live_only: true,
        };
        let key = iroh::SecretKey::from_bytes(&rand::random());
        let ad = Announcement::new(
            &key,
            Listing {
                room: room.clone(),
                count: 3,
                capacity: RoomCapacity(17),
            },
            dht::millis()?,
        )?;
        let packet = Broadcast { ad, port: 12345 };
        let mut bytes = MAGIC.to_vec();
        bytes.extend(postcard::to_allocvec(&packet)?);
        let ticket = room.ticket()?;
        assert!(!bytes.windows(ticket.0.len()).any(|w| w == ticket.0));
        let src = "127.0.0.1:123".parse()?;
        let lan = decode(&bytes, src).unwrap();
        assert_eq!(lan.capacity, 17);
        let mut snapshot = Snapshot::default();
        snapshot.rooms.insert(lan.tag, lan.clone());
        merge_public(&mut snapshot, packet.ad.clone(), "DHT");
        let (tx, rx) = watch::channel(snapshot);
        let browser = Browser {
            rx,
            stop: None,
            demand: watch::channel(24).0,
            focus: watch::channel(vec![]).0,
        };
        assert_eq!(browser.snapshot().rooms.len(), 1);
        assert_eq!(browser.snapshot().rooms[&lan.tag].source(), "LAN");
        tx.send_modify(|s| s.rooms.clear());
        assert_eq!(browser.snapshot().rooms[&lan.tag].source(), "DHT");
        let (joined, hint) = lan.join()?;
        assert_eq!(joined.0, ticket.0);
        assert_eq!(hint.unwrap().ip_addrs().next().unwrap().port(), 12345);
        bytes.push(0);
        assert!(decode(&bytes, src).is_none());
        for count in [0, 17, CAPACITY as u8, CAPACITY as u8 + 1] {
            let found = Nearby::new(
                Announcement::new(
                    &key,
                    Listing {
                        room: room.clone(),
                        count,
                        capacity: RoomCapacity(17),
                    },
                    dht::millis()?,
                )?,
                None,
                "LAN",
            );
            assert!(found.and_then(Nearby::join).is_err());
        }
        Ok(())
    }
}
