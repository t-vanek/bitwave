//! A single outbound TLS stream per configured relay. Route changes do not
//! reset the authenticated QUIC session, its packet numbers or history.
use super::*;
use std::net::SocketAddrV4;
use volunteer::{Catalog, Circuit, Destination, Node, Notice, Scan};

#[derive(Default)]
struct Slots {
    addresses: [Option<SocketAddrV4>; 3],
    registered: Catalog,
    retry: BTreeMap<SocketAddrV4, Instant>,
    stop: [Option<oneshot::Sender<()>>; 3],
}
impl Slots {
    fn add(
        &mut self,
        candidates: Vec<(SocketAddrV4, Option<[u8; 32]>)>,
    ) -> Vec<(usize, Destination)> {
        let now = Instant::now();
        self.retry.retain(|_, when| *when > now);
        let mut new = Vec::new();
        for (addr, pin) in candidates {
            if self.addresses.contains(&Some(addr)) || self.retry.contains_key(&addr) {
                continue;
            }
            let Some(i) = self.addresses.iter().position(Option::is_none) else {
                break;
            };
            self.addresses[i] = Some(addr);
            new.push((i, Destination::Public(addr, pin)));
        }
        new
    }
    // If simultaneous hosts filled all three slots with different relays,
    // free one idle slot for a pinned room address. Keep every live route.
    fn align(&mut self, shared: Catalog, paths: &BTreeMap<Id, PathSet>) {
        if self.registered.0.contains(&None)
            || !shared.0.iter().flatten().any(|n| {
                !self.addresses.contains(&Some(n.addr)) && !self.retry.contains_key(&n.addr)
            })
        {
            return;
        }
        for (i, entry) in self.registered.0.iter().enumerate().rev() {
            if !shared.0.contains(entry)
                && !paths.values().any(|p| p.lanes.contains_key(&i))
                && let Some(stop) = self.stop[i].take()
            {
                let _ = stop.send(());
                break;
            }
        }
    }
    fn down(&mut self, i: usize) {
        self.stop[i] = None;
        self.registered.0[i] = None;
        if let Some(addr) = self.addresses[i].take() {
            self.retry.insert(
                addr,
                Instant::now() + Duration::from_secs(if cfg!(test) { 2 } else { 22 }),
            );
        }
    }
}

struct Lane {
    tx: Circuit,
    endpoint: EndpointId,
    ping: Option<(Instant, [u8; 16])>,
    cost: u64,
}
impl Lane {
    fn send(&self, kind: u8, payload: &[u8]) {
        let _ = self
            .tx
            .try_send([&[kind][..], &id(self.endpoint).to_be_bytes(), payload].concat());
    }
    fn probe(&mut self) {
        if self.ping.is_some() {
            self.cost = (self.cost + 150).min(5000);
        }
        let token = rand::random();
        self.ping = Some((Instant::now(), token));
        self.send(2, &token);
    }
    fn reply(&mut self, data: &[u8]) {
        if let Some((at, token)) = self.ping
            && token == data
        {
            let ms = at.elapsed().as_millis().min(5000) as u64;
            self.cost = (self.cost * 3 + ms) / 4;
            self.ping = None;
        }
    }
}
#[derive(Default)]
struct PathSet {
    lanes: BTreeMap<usize, Lane>,
    active: usize,
    retry: Option<Instant>,
}
impl PathSet {
    fn select(&mut self) {
        if let Some((&idx, _)) = self.lanes.iter().min_by_key(|(i, lane)| {
            lane.cost
                + if lane
                    .ping
                    .is_some_and(|(at, _)| at.elapsed() > Duration::from_secs(2))
                {
                    5000
                } else {
                    0
                }
                + if lane.tx.capacity() < 32 { 250 } else { 0 }
                + if **i == self.active { 0 } else { 15 }
        }) {
            self.active = idx;
        }
    }
}

pub(in crate::net::mesh) async fn run(
    net: Network,
    events: stdq::SyncSender<Output>,
    connected: watch::Receiver<BTreeSet<Id>>,
    available: watch::Sender<bool>,
) -> Result<()> {
    let manual = net.tcp.as_deref();
    if let Some(raw) = manual {
        ensure!(volunteer::valid_target(raw));
    }
    let me = net.ep.id();
    let (send, mut outbound) = mpsc::channel(512);
    let (ep, hub) = bind_protocol(net.ep.secret_key().clone(), send, volunteer::TUNNEL).await?;
    let (bus, mut notices) = mpsc::channel(1024);
    let mut tasks = tokio::task::JoinSet::new();
    for (index, addr) in manual
        .into_iter()
        .flat_map(|raw| raw.split(','))
        .enumerate()
    {
        let (addr, bus, key) = (addr.to_owned(), bus.clone(), net.ticket.0);
        tasks.spawn(async move {
            let destination = Destination::Manual(addr);
            loop {
                let _ = volunteer::connect_mesh(&destination, key, me, index, bus.clone()).await;
                if bus.send((index, Notice::Down)).await.is_err() {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        });
    }
    let mut paths = BTreeMap::<Id, PathSet>::new();
    let mut live = BTreeMap::<Id, Connection>::new();
    let mut handshakes = tokio::task::JoinSet::new();
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut monitor = autonet::Monitor::start();
    let mut ready = BTreeSet::new();
    let mut slots = Slots::default();
    let mut scans = tokio::task::JoinSet::<Scan>::new();
    let mut refresh = Instant::now();
    let udp = !net.ep.bound_sockets().is_empty();
    let mut pending = Vec::new();
    let mut pins = BTreeMap::new();
    let mut preferred = Catalog::default();
    let mut referrals = BTreeSet::new();
    let mut asked = [None::<Instant>; 3];
    let mut retry_at = Instant::now();
    if manual.is_none() {
        let mut initial = vec![];
        for n in net.seeds.initial.0.iter().flatten() {
            initial.push((n.addr, Some(n.pin)));
            pins.insert(n.addr, n.pin);
        }
        pending.extend(slots.add(initial));
        let status = if !pending.is_empty() {
            "Připojuji se ke známým TCP uzlům…"
        } else if udp {
            "Hledám skupinové TCP uzly v DHT…"
        } else {
            "Chybí první TCP kontakt. Požádej člena o novou pozvánku s TCP uzlem."
        };
        let _ = events.try_send(Output::Volunteer(status.into()));
    }
    loop {
        for (index, target) in pending.drain(..) {
            let (key, bus) = (net.ticket.0, bus.clone());
            let (stop, cancel) = oneshot::channel();
            slots.stop[index] = Some(stop);
            tasks.spawn(async move {
                tokio::select! {
                    _=cancel=>{},
                    _=volunteer::connect_mesh(&target,key,me,index,bus.clone())=>{}
                }
                let _ = bus.send((index, Notice::Down)).await;
            });
        }
        tokio::select! {
            _=monitor.changed()=>{
                // Forget route-specific backoff, not trusted pins or live tunnels.
                slots.retry.clear();
                scans.abort_all();
                refresh = Instant::now();
                retry_at = refresh;
                for path in paths.values_mut() {
                    path.retry = None;
                }
            }
            Some(_)=tasks.join_next()=>{}
            Some(result)=scans.join_next()=>{
                let Ok(scan)=result else{continue};
                let active=slots.registered.sorted(&net.ticket.0);
                if scan.shared==active && !ready.is_empty(){
                    let _=events.try_send(Output::Volunteer(format!("Skupinový TCP relay je připravený · dostupných uzlů {}.",ready.len())));
                }
                preferred=scan.shared;
                slots.align(preferred,&paths);
                let new=slots.add(scan.candidates.into_iter().map(|(addr,pin)|(addr,pins.get(&addr).copied().or(pin))).collect());
                if ready.is_empty() && new.is_empty(){
                    let _=events.try_send(Output::Volunteer("TCP uzel zatím nenalezen. Při blokování UDP požádej člena o novou pozvánku s TCP uzlem.".into()));
                }
                pending.extend(new);
            }
            Some((index,notice))=notices.recv()=>match notice{
                Notice::Neighbors(list)=>{
                    if manual.is_some() || slots.addresses[index].is_none() || asked[index].is_some_and(|t|t.elapsed()<Duration::from_secs(45)){continue;}
                    asked[index]=Some(Instant::now());
                    // Limit the number of untrusted referral targets per room session.
                    for addr in list{
                        if referrals.len()<6 && !slots.addresses.contains(&Some(addr)) && !pins.contains_key(&addr){referrals.insert(addr);}
                    }
                    retry_at=Instant::now();
                }
                Notice::Packet(packet)=>{
                    let who=Id::from_be_bytes(packet[1..5].try_into()?);
                    let Some(lane)=paths.get_mut(&who).and_then(|p|p.lanes.get_mut(&index)) else{continue};
                    match packet[0]{
                        1=>{let _=hub.tx.try_send((who,packet[5..].to_vec()));}
                        2 if packet.len()==21=>lane.send(3,&packet[5..]),
                        3=>lane.reply(&packet[5..]),
                        _=>{}
                    }
                }
                event=>{
                    let mut seen=BTreeSet::new();
                    if let Notice::Roster(tx,others,pin)=event{
                        if ready.insert(index){
                            if let Some(addr)=slots.addresses[index]{
                                slots.registered.0[index]=Some(Node{addr,pin});
                                pins.insert(addr,pin);
                                net.seeds.remember(slots.registered.sorted(&net.ticket.0));
                                refresh=Instant::now()+Duration::from_millis(500);
                                available.send_replace(true);
                            }
                            let label=if manual.is_some(){"TCP uzel"}else{"Automatický TCP uzel"};
                            let _=events.try_send(Output::Volunteer(format!("{label} {} je dostupný · čekám na členy…",index+1)));
                        }
                        for other in others{
                            let who=id(other);
                            if who==id(me){continue;}
                            let set=paths.entry(who).or_default();
                            if set.lanes.values().any(|l|l.endpoint!=other){continue;}
                            seen.insert(who);
                            set.lanes.entry(index).or_insert_with(||Lane{tx:tx.clone(),endpoint:other,ping:None,cost:100}).probe();
                        }
                    }else{
                        ready.remove(&index);
                        if manual.is_none(){
                            slots.down(index);
                            asked[index]=None;
                            retry_at=Instant::now();
                            net.seeds.active.set(slots.registered.sorted(&net.ticket.0));
                            available.send_replace(!ready.is_empty());
                            refresh=Instant::now()+Duration::from_secs(2);
                        }
                        if ready.is_empty(){let _=events.try_send(Output::Volunteer("TCP uzly jsou nedostupné. Připojení zopakuji…".into()));}
                    }
                    paths.retain(|who,set|{
                        if !seen.contains(who){set.lanes.remove(&index);}
                        set.select();
                        !set.lanes.is_empty()
                    });
                }
            },
            Some(Traffic::Inner(who,bytes))=outbound.recv()=>{
                if let Some(set)=paths.get(&who) && let Some(lane)=set.lanes.get(&set.active){
                    lane.send(1,&bytes);
                }
            }
            Some(incoming)=ep.accept()=>{
                if handshakes.len()<CAPACITY*2 {
                    let net=net.clone();
                    handshakes.spawn(async move{
                        timeout(Duration::from_secs(12),async{
                            let conn=incoming.await?;
                            ensure!(me>conn.remote_id());
                            net.handshake(conn.clone(),false,true).await?;
                            Ok::<_,anyhow::Error>(conn)
                        }).await.ok()?.ok()
                    });
                }
            }
            Some(result)=handshakes.join_next()=>{
                if let Ok(Some(conn))=result{
                    let who=id(conn.remote_id());
                    if let Some(set)=paths.get_mut(&who){set.retry=None;}
                    live.insert(who,conn);
                }
            }
            _=tick.tick()=>{
                if manual.is_none() && Instant::now()>=retry_at{
                    retry_at=Instant::now()+Duration::from_secs(3);
                    let room=preferred.0.iter().flatten().map(|n|(n.addr,Some(pins.get(&n.addr).copied().unwrap_or(n.pin))));
                    let known=pins.iter().map(|(&addr,&pin)|(addr,Some(pin)));
                    let others=referrals.iter().filter(|a|!pins.contains_key(*a)).map(|&addr|(addr,None));
                    pending.extend(slots.add(room.chain(known).chain(others).collect()));
                }
                if manual.is_none() && udp && scans.is_empty() && Instant::now()>=refresh{
                    refresh=Instant::now()+Duration::from_secs(if cfg!(test){5}else if ready.is_empty(){10}else{28});
                    scans.spawn(volunteer::discover(net.directory.clone(),net.ticket.0,slots.registered));
                }
                for set in paths.values_mut(){set.select();}
                *net.tcp_routes.lock().unwrap()=paths.iter().map(|(who,set)|(*who,(set.active+1,set.lanes[&set.active].cost as u32))).collect();
                live.retain(|who,conn|{
                    if !paths.contains_key(who){conn.close(0u32.into(),b"relay left");return false;}
                    conn.close_reason().is_none()
                });
                for (&who,set) in &mut paths{
                    let other=set.lanes[&set.active].endpoint;
                    if me>=other || live.contains_key(&who) || connected.borrow().contains(&who)
                     || set.retry.is_some_and(|t|t>Instant::now()) || handshakes.len()>=CAPACITY*2{continue;}
                    set.retry=Some(Instant::now()+Duration::from_secs(13));
                    let (ep,net)=(ep.clone(),net.clone());
                    handshakes.spawn(async move{
                        timeout(Duration::from_secs(12),async{
                            let target=EndpointAddr::from_parts(other,[TransportAddr::Custom(addr(who))]);
                            let conn=ep.connect(target,volunteer::TUNNEL).await?;
                            ensure!(conn.remote_id()==other);
                            net.handshake(conn.clone(),true,true).await?;
                            Ok::<_,anyhow::Error>(conn)
                        }).await.ok()?.ok()
                    });
                }
            }
        }
    }
}

#[test]
fn route_penalizes_stalls_and_avoids_flapping() {
    let mut set = PathSet::default();
    let endpoint = iroh::SecretKey::from_bytes(&rand::random()).public();
    let (tx, _rx) = mpsc::channel(256);
    for (i, cost) in [(0, 85), (1, 25)] {
        set.lanes.insert(
            i,
            Lane {
                endpoint,
                tx: tx.clone(),
                cost,
                ping: None,
            },
        );
    }
    set.select();
    assert_eq!(set.active, 1);
    set.lanes.get_mut(&0).unwrap().cost = 20;
    set.select();
    assert_eq!(set.active, 1);
    set.lanes.get_mut(&1).unwrap().ping = Some((Instant::now() - Duration::from_secs(4), [0; 16]));
    set.select();
    assert_eq!(set.active, 0);
    set.lanes.remove(&0);
    set.select();
    assert_eq!(set.active, 1);
}

#[test]
fn prefer_room_contact_when_public_sets_differ() {
    let mut s = Slots::default();
    let node = |i: u8| Node {
        addr: SocketAddrV4::new([1, 2, 3, i].into(), 42541),
        pin: [i; 32],
    };
    let mut cancelled = vec![];
    for i in 0..3 {
        let n = node(i as u8 + 1);
        s.addresses[i] = Some(n.addr);
        s.registered.0[i] = Some(n);
        let (stop, rx) = oneshot::channel();
        s.stop[i] = Some(stop);
        cancelled.push(rx);
    }
    let mut paths = BTreeMap::new();
    let mut used = PathSet::default();
    let (tx, _) = mpsc::channel(8);
    used.lanes.insert(
        2,
        Lane {
            tx,
            endpoint: iroh::SecretKey::from_bytes(&rand::random()).public(),
            cost: 5,
            ping: None,
        },
    );
    paths.insert(1, used);
    let common = node(7);
    s.align(Catalog([Some(common), None, None]), &paths);
    assert!(cancelled[1].try_recv().is_ok());
    assert!(cancelled[2].try_recv().is_err());
    s.down(1);
    let launch = s.add(vec![(common.addr, Some(common.pin)), (node(2).addr, None)]);
    assert!(
        matches!(launch.as_slice(),[(1,Destination::Public(a,Some(p)))] if *a==common.addr && *p==common.pin)
    );
}
