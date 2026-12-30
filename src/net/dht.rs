//! Encrypted BEP 44 contact records and a separate, opt-in public catalogue.
//! A live QUIC session supplies the actual roster.
mod public_catalog;
use super::*;
use mainline::{Dht, MutableItem, SigningKey, async_dht::AsyncDht};
use ring::aead;
use std::{
    net::{IpAddr, SocketAddr},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::time::{Instant, sleep};

pub(super) const PROTOCOL: &[u8] = b"ozvena/contact/1";
const EXPIRES_MS: i64 = 300_000;

#[derive(Clone, Default)]
pub(super) struct Directory(Arc<tokio::sync::Mutex<Cache>>, Option<punch::Path>);

#[derive(Default)]
struct Cache {
    generation: u64,
    node: Option<Arc<AsyncDht>>,
    #[cfg(test)]
    block_udp: bool,
}

// Keep the oz5 IP records untouched for 0.7. Each responder watches a
// separate encrypted inbox scoped to its current ephemeral endpoint ID.
const NAT_BASE: usize = 32;
const INBOX: usize = 200;
fn inbox(key: &Key, id: iroh::EndpointId) -> Key {
    let mut label = b"ozvena/nat/inbox/1".to_vec();
    label.extend_from_slice(id.as_bytes());
    continuity::tag(key, &label)[..24].try_into().unwrap()
}

fn public_node() -> Result<AsyncDht> {
    let mut builder = Dht::builder();
    builder.port(0);
    let raw = crate::net::autonet::network_env("DHT_BOOTSTRAP")
        .unwrap_or_else(|_| autonet::options().bootstrap);
    let list = autonet::bootstrap(&raw)?;
    if !list.is_empty() {
        builder.bootstrap(&list);
    }
    Ok(builder.build()?.as_async())
}

pub(super) fn millis() -> Result<i64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}

fn signer(key: &Key, slot: usize) -> SigningKey {
    let mut purpose = b"ozvena/bep44/sign/1".to_vec();
    purpose.push(slot as u8);
    SigningKey::from_bytes(&continuity::tag(key, &purpose))
}
fn cipher(key: &Key, slot: usize) -> Result<aead::LessSafeKey> {
    let mut purpose = b"ozvena/bep44/seal/1".to_vec();
    purpose.push(slot as u8);
    let unbound = aead::UnboundKey::new(&aead::CHACHA20_POLY1305, &continuity::tag(key, &purpose))
        .map_err(|_| anyhow::anyhow!("DHT key unavailable"))?;
    Ok(aead::LessSafeKey::new(unbound))
}
fn seal(key: &Key, slot: usize, contact: &impl Serialize, seq: i64) -> Result<MutableItem> {
    let mut bytes = postcard::to_allocvec(contact)?;
    let nonce: [u8; 12] = rand::random();
    cipher(key, slot)?
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(seq.to_be_bytes()),
            &mut bytes,
        )
        .map_err(|_| anyhow::anyhow!("DHT record encryption failed"))?;
    let payload = [nonce.as_slice(), &bytes].concat();
    ensure!(payload.len() <= 1000);
    Ok(MutableItem::new(signer(key, slot), &payload, seq, None))
}
fn unseal<T: DeserializeOwned>(key: &Key, slot: usize, item: &MutableItem, now: i64) -> Result<T> {
    // mainline verifies the BEP 44 signature and target before delivery.
    ensure!(item.key() == &signer(key, slot).verifying_key().to_bytes());
    ensure!((now - EXPIRES_MS..=now + 30_000).contains(&item.seq()));
    ensure!((28..=1000).contains(&item.value().len()));
    let (nonce, body) = item.value().split_at(12);
    let mut bytes = body.to_vec();
    let plain = cipher(key, slot)?
        .open_in_place(
            aead::Nonce::assume_unique_for_key(nonce.try_into()?),
            aead::Aad::from(item.seq().to_be_bytes()),
            &mut bytes,
        )
        .map_err(|_| anyhow::anyhow!("DHT record rejected"))?;
    Ok(postcard::from_bytes(plain)?)
}
fn open(key: &Key, slot: usize, item: &MutableItem, now: i64) -> Result<EndpointAddr> {
    let addr: EndpointAddr = unseal(key, slot, item, now)?;
    ensure!(
        !addr.is_empty() && addr.addrs.len() <= 12 && addr.addrs.len() == addr.ip_addrs().count()
    );
    ensure!(addr.ip_addrs().all(|a| usable(*a)));
    Ok(addr)
}

pub(super) fn usable(a: SocketAddr) -> bool {
    if a.port() == 0 {
        return false;
    }
    if cfg!(test) && a.ip().is_loopback() {
        return true;
    }
    match a.ip() {
        IpAddr::V4(ip) => {
            let first = ip.octets()[0];
            first != 0
                && first < 224
                && !ip.is_private()
                && !ip.is_loopback()
                && !ip.is_link_local()
                && !ip.is_documentation()
                && !autonet::shared(ip)
        }
        IpAddr::V6(ip) => {
            (ip.segments()[0] & 0xe000) == 0x2000 && ip.segments()[..2] != [0x2001, 0xdb8]
        }
    }
}

async fn endpoint(path: Option<&punch::Path>) -> Result<Endpoint> {
    let mut builder = security::endpoint(presets::Minimal)
        .relay_mode(iroh::RelayMode::Disabled)
        .alpns(vec![
            ALPN.to_vec(),
            PROTOCOL.to_vec(),
            gossip::PROTOCOL.to_vec(),
        ]);
    if !cfg!(test)
        && let Ok(raw) = crate::net::autonet::network_env("UDP_PORT")
    {
        let port = raw
            .parse::<u16>()
            .context("Neplatný port UDP v proměnných prostředí BitWave.")?;
        builder = builder.bind_addr(format!("0.0.0.0:{port}"))?;
    }
    if !cfg!(test)
        && let Ok(raw) = crate::net::autonet::network_env("PUBLIC_ADDR")
    {
        let addr = raw
            .parse::<SocketAddr>()
            .context("Neplatná veřejná adresa v proměnných prostředí BitWave.")?;
        ensure!(usable(addr), "Zadej veřejnou IP adresu a port.");
        builder = builder.external_addr(addr);
    }
    if let Some(path) = path {
        builder = builder.add_custom_transport(Arc::new(path.clone()));
    }
    Ok(builder.bind().await?)
}

impl Directory {
    #[cfg(test)]
    pub(super) fn without_udp() -> Self {
        Self(
            Arc::new(tokio::sync::Mutex::new(Cache {
                block_udp: true,
                ..Default::default()
            })),
            None,
        )
    }
    pub(super) async fn bind(&mut self) -> Result<Endpoint> {
        #[cfg(test)]
        if self.0.lock().await.block_udp {
            bail!("UDP disabled for fixture");
        }
        self.1 = punch::Path::configured().await;
        endpoint(self.1.as_ref()).await
    }
    pub(super) fn address(&self, ep: &Endpoint) -> EndpointAddr {
        let mut addr = ep.addr();
        // Iroh's address watcher may still hold the previous mapping.
        if self.1.is_some() || ep.bound_sockets().is_empty() {
            addr.addrs
                .retain(|a| !matches!(a, iroh::TransportAddr::Custom(_)));
        }
        if let Some(public) = self.1.as_ref().and_then(punch::Path::public) {
            addr.addrs.extend(punch::route(ep.id(), public).addrs);
        }
        addr
    }
    pub(super) fn refresh(&self) {
        if let Some(path) = &self.1 {
            path.refresh();
        }
    }
    pub(super) fn punch_peer(&self, peer: &EndpointAddr) {
        if let (Some(path), Some(remote)) = (&self.1, punch::mapped(peer)) {
            path.burst(remote);
        }
    }
    pub(super) async fn node(&self) -> Result<Arc<AsyncDht>> {
        let mut cache = self.0.lock().await;
        let generation = autonet::generation();
        if cache.generation == generation
            && let Some(node) = &cache.node
        {
            return Ok(node.clone());
        }
        // A new route needs fresh bootstrap peers and address observations.
        // Old in-flight requests can finish with their own handle.
        ensure!(!cfg!(test), "Veřejná síť je v běžných testech vypnutá.");
        let node = Arc::new(tokio::task::spawn_blocking(public_node).await??);
        *cache = Cache {
            generation,
            node: Some(node.clone()),
            #[cfg(test)]
            block_udp: false,
        };
        Ok(node)
    }
    #[cfg(test)]
    pub(super) fn isolated(dht: AsyncDht) -> Self {
        Self(
            Arc::new(tokio::sync::Mutex::new(Cache {
                generation: autonet::generation(),
                node: Some(Arc::new(dht)),
                block_udp: false,
            })),
            None,
        )
    }
    // Separate slot so v1 plaintext pairing clients cannot consume v2 offers.
    const RELAY_TLS_SLOT: usize = 129;
    pub(super) async fn offer(&self, key: &Key, value: &volunteer::Offer) -> Result<()> {
        self.put(key, Self::RELAY_TLS_SLOT, value).await
    }
    pub(super) async fn read_offer(&self, key: &Key) -> Result<volunteer::Offer> {
        let public = signer(key, Self::RELAY_TLS_SLOT).verifying_key().to_bytes();
        let item = self
            .node()
            .await?
            .get_mutable_most_recent(&public, None)
            .await
            .context("Chybí nabídka uzlu")?;
        let now = millis()?;
        ensure!(item.seq() >= now - 125_000);
        unseal(key, Self::RELAY_TLS_SLOT, &item, now)
    }
    // Separate from the single-use token for the legacy pair protocol.
    const GROUP_SLOT: usize = 130;
    pub(super) async fn publish_group(&self, key: &Key, group: &volunteer::Catalog) -> Result<()> {
        group.validate()?;
        self.put(key, Self::GROUP_SLOT, group).await
    }
    pub(super) async fn read_group(&self, key: &Key) -> Result<(volunteer::Catalog, u64)> {
        let public = signer(key, Self::GROUP_SLOT).verifying_key().to_bytes();
        let item = self
            .node()
            .await?
            .get_mutable_most_recent(&public, None)
            .await
            .context("Chybí nabídka skupinového uzlu")?;
        let now = millis()?;
        let group = Self::open_group(key, &item, now)?;
        Ok((group, now.saturating_sub(item.seq()).max(0) as u64))
    }
    fn open_group(key: &Key, item: &MutableItem, now: i64) -> Result<volunteer::Catalog> {
        ensure!(item.seq() >= now - 125_000);
        let group: volunteer::Catalog = unseal(key, Self::GROUP_SLOT, item, now)?;
        group.validate()?;
        Ok(group)
    }
    pub(super) async fn has_relay(&self, key: &Key) -> bool {
        let (group, pair) = tokio::join!(self.read_group(key), self.read_offer(key));
        group.is_ok() || pair.is_ok()
    }
    async fn put(&self, key: &Key, slot: usize, addr: &impl Serialize) -> Result<()> {
        let node = self.node().await?;
        let item = seal(key, slot, addr, millis()?)?;
        node.put_mutable(item, None).await?;
        Ok(())
    }
    pub(super) async fn record(&self, key: &Key, slot: usize) -> Result<(EndpointAddr, i64)> {
        let public = signer(key, slot).verifying_key().to_bytes();
        let item = self
            .node()
            .await?
            .get_mutable_most_recent(&public, None)
            .await
            .context("Chybí kontakt")?;
        Ok((open(key, slot, &item, millis()?)?, item.seq()))
    }
    async fn get(&self, ep: &Endpoint, key: &Key, slot: usize) -> Result<continuity::Roster> {
        let contact = self.record(key, slot).await?.0;
        ensure!(contact.id != ep.id());
        Self::verify_contact(ep, key, contact).await
    }

    pub(super) async fn verify_contact(
        ep: &Endpoint,
        key: &Key,
        contact: EndpointAddr,
    ) -> Result<continuity::Roster> {
        let origin = contact.id;
        let mut list = continuity::exchange(ep, contact.clone(), PROTOCOL, key).await?;
        ensure!(list.addresses[0].id == origin);
        list.addresses[0].addrs.extend(contact.addrs);
        ensure!(
            list.addresses
                .iter()
                .all(|a| a.relay_urls().next().is_none())
        );
        Ok(list)
    }

    pub(super) async fn has_nat_record(&self, key: &Key) -> bool {
        let (a, b) = tokio::join!(self.record(key, NAT_BASE), self.record(key, NAT_BASE + 1));
        a.is_ok() || b.is_ok()
    }
    // Only an explicit join writes an invitation-protected return address.
    // The browser never creates a reverse connection request.
    async fn rendezvous(
        &self,
        ep: &Endpoint,
        key: &Key,
        slot: usize,
    ) -> Result<continuity::Roster> {
        let path = self.1.as_ref().context("STUN vypnut")?;
        let (contact, _) = self.record(key, NAT_BASE + slot).await?;
        let remote = *contact
            .ip_addrs()
            .find(|a| a.is_ipv4())
            .context("Chybí IPv4")?;
        ensure!(contact.id != ep.id());
        let local = timeout(Duration::from_secs(5), async {
            loop {
                if let Some(addr) = path.public() {
                    return addr;
                }
                sleep(Duration::from_millis(100)).await;
            }
        })
        .await?;
        let callback = EndpointAddr::new(ep.id()).with_ip_addr(local);
        let target = inbox(key, contact.id);
        let offer = async {
            // A concurrent arrival can replace this short-lived request.
            // Reannounce once with jitter while the direct dial is pending.
            for _ in 0..2 {
                let sent = Instant::now();
                let _ = timeout(Duration::from_secs(9), self.put(&target, INBOX, &callback)).await;
                tokio::time::sleep_until(
                    sent + Duration::from_millis(rand::random_range(9600..=12400)),
                )
                .await;
            }
        };
        let dial = async {
            for _ in 0..5 {
                path.burst(remote);
                if let Ok(Ok(list)) = timeout(
                    Duration::from_secs(4),
                    Self::verify_contact(ep, key, punch::route(contact.id, remote)),
                )
                .await
                {
                    return Ok(list);
                }
                sleep(Duration::from_millis(150)).await;
            }
            bail!("Přímé UDP spojení přes NAT selhalo.")
        };
        tokio::pin!(dial);
        tokio::select! { ()=offer=>dial.await, result=&mut dial=>result }
    }
    async fn serve_nat(
        &self,
        ep: &Endpoint,
        key: &Key,
        mut roster: watch::Receiver<continuity::Roster>,
        events: &stdq::SyncSender<Output>,
    ) {
        let Some(path) = &self.1 else { return };
        let mailbox = inbox(key, ep.id());
        let mut last = 0;
        let mut previous = None;
        let mut due = Instant::now();
        loop {
            if roster.has_changed().is_err() {
                return;
            }
            let rank = roster.borrow_and_update().rank();
            if rank >= continuity::DISCOVERY_SLOTS {
                if roster.changed().await.is_err() {
                    return;
                }
                continue;
            }
            if let Some(public) = path.public() {
                if previous != Some((rank, public)) || Instant::now() >= due {
                    let addr = EndpointAddr::new(ep.id()).with_ip_addr(public);
                    let ok = matches!(
                        timeout(
                            Duration::from_secs(12),
                            self.put(key, NAT_BASE + rank, &addr)
                        )
                        .await,
                        Ok(Ok(()))
                    );
                    previous = Some((rank, public));
                    due = Instant::now() + Duration::from_secs(if ok { 90 } else { 12 });
                    if path.public() == Some(public) {
                        let mapping = if path.translated(public) {
                            "STUN · překlad UDP portu"
                        } else {
                            "STUN · UDP port zachován"
                        };
                        let state = if ok {
                            "kontakt v DHT"
                        } else {
                            "zápis do DHT zopakuji"
                        };
                        let _ = events.try_send(Output::Nat(format!("{mapping} · {state}")));
                    }
                }
                if let Ok(Ok((guest, seq))) =
                    timeout(Duration::from_secs(8), self.record(&mailbox, INBOX)).await
                    && seq > last
                    && guest.id != ep.id()
                    && millis().is_ok_and(|now| (now - 25_000..=now + 10_000).contains(&seq))
                    && let Some(remote) = guest.ip_addrs().find(|a| a.is_ipv4())
                {
                    last = seq;
                    path.burst(*remote);
                }
                sleep(Duration::from_secs(4)).await;
            } else {
                previous = None;
                let _ = events.try_send(Output::Nat("Zjišťuji mapování UDP přes STUN…".into()));
                sleep(Duration::from_secs(2)).await;
            }
        }
    }

    // Try the LAN first. A room with one member always occupies slot zero.
    // Joining also checks other slots in case the first member is unreachable.
    pub(super) async fn find(
        &self,
        ep: &Endpoint,
        ticket: Arc<Ticket>,
        joining: bool,
    ) -> Result<continuity::Roster> {
        self.find_other(ep, ticket, joining, &[]).await
    }
    pub(super) async fn find_other(
        &self,
        ep: &Endpoint,
        ticket: Arc<Ticket>,
        joining: bool,
        known: &[iroh::EndpointId],
    ) -> Result<continuity::Roster> {
        ensure!(ticket.direct());
        let mut tasks = tokio::task::JoinSet::new();
        let n = if joining {
            continuity::DISCOVERY_SLOTS
        } else {
            1
        };
        for index in 0..n {
            let (ep, ticket) = (ep.clone(), ticket.clone());
            let skip = known.to_vec();
            let sweep = !known.is_empty();
            tasks.spawn(async move {
                for attempt in 0..3 {
                    if let Ok(Ok(list)) = timeout(
                        Duration::from_secs(2),
                        continuity::lookup(
                            ep.clone(),
                            ticket.clone(),
                            index,
                            false,
                            if ticket.anchor().is_some() && sweep {
                                skip.iter().copied().filter(|id| *id != ep.id()).nth(attempt)
                                    .or_else(|| skip.iter().copied().find(|id| *id != ep.id()))
                            } else {
                                (sweep && attempt > 0).then(|| ep.id())
                            },
                        ),
                    )
                    .await
                        && (!sweep || (!list.addresses.iter().any(|a| a.id == ep.id())
                            && list.addresses.iter().any(|a| !skip.contains(&a.id))))
                    {
                        return Some(list);
                    }
                    sleep(Duration::from_millis(220)).await;
                }
                None
            });
        }
        if joining && self.1.is_some() {
            for slot in 0..2 {
                let (d, ep, ticket) = (self.clone(), ep.clone(), ticket.clone());
                tasks.spawn(async move {
                    sleep(Duration::from_millis(900 + slot * 3500)).await;
                    timeout(
                        Duration::from_secs(30),
                        d.rendezvous(&ep, &ticket.0, slot as usize),
                    )
                    .await
                    .ok()?
                    .ok()
                });
            }
        }
        let count = if joining {
            continuity::DISCOVERY_SLOTS
        } else {
            2
        };
        for index in 0..count {
            let (d, ep, ticket) = (self.clone(), ep.clone(), ticket.clone());
            tasks.spawn(async move {
                sleep(Duration::from_millis(500 + index as u64 * 550)).await;
                let rounds = if joining { 2 } else { 1 };
                for _ in 0..rounds {
                    if let Ok(Ok(list)) =
                        timeout(Duration::from_secs(9), d.get(&ep, &ticket.0, index)).await
                    {
                        return Some(list);
                    }
                    if !joining || cfg!(test) {
                        break;
                    }
                    sleep(Duration::from_secs(3)).await;
                }
                None
            });
        }
        while let Some(answer) = tasks.join_next().await {
            if let Ok(Some(mut list)) = answer
                && list.addresses.iter().any(|a| !known.contains(&a.id))
                && list
                    .addresses
                    .iter()
                    .all(|a| a.relay_urls().next().is_none())
            {
                if ticket.anchor().is_some() {
                    list.addresses.retain(|a| !known.contains(&a.id));
                }
                return Ok(list);
            }
        }
        bail!("Místnost neodpovídá přímo. Zkontroluj pozvánku, UDP a dostupnost členů za NAT.")
    }

    pub(super) async fn publish(
        self,
        ep: Endpoint,
        ticket: Arc<Ticket>,
        roster: watch::Receiver<continuity::Roster>,
        events: stdq::SyncSender<Output>,
    ) {
        if self.1.is_none() && !cfg!(test) {
            let _ = events.try_send(Output::Nat(
                "UDP hole punching je vypnutý nebo nedostupný.".into(),
            ));
        }
        let mut monitor = autonet::Monitor::start();
        let mut guessed = None;
        loop {
            let publish_nat = async {
                if self.1.is_some() {
                    self.serve_nat(&ep, &ticket.0, roster.clone(), &events)
                        .await;
                } else {
                    std::future::pending::<()>().await;
                }
            };
            tokio::select! {
                _=publish_nat=>return,
                _=self.publish_direct(&ep,&ticket,roster.clone(),&events,&mut guessed)=>return,
                _=monitor.changed()=>{
                    if let Some(old)=guessed.take(){ep.remove_external_addr(&old).await;}
                    let _=events.try_send(Output::Directory("Síť se změnila · obnovuji kontakt v DHT…".into()));
                }
            }
        }
    }

    async fn publish_direct(
        &self,
        ep: &Endpoint,
        ticket: &Ticket,
        mut roster: watch::Receiver<continuity::Roster>,
        events: &stdq::SyncSender<Output>,
        guessed: &mut Option<SocketAddr>,
    ) {
        let status = |s: &str| {
            let _ = events.try_send(Output::Directory(s.to_owned()));
        };
        let mut previous = None;
        let mut due = Instant::now();
        loop {
            if roster.has_changed().is_err() {
                return;
            }
            let rank = roster.borrow_and_update().rank();
            // Higher ranks would overlap the NAT slots and are never probed.
            if rank >= continuity::DISCOVERY_SLOTS {
                if roster.changed().await.is_err() {
                    return;
                }
                continue;
            }
            let Ok(node) = self.node().await else {
                status("DHT není k dispozici. Místní síť dál funguje.");
                sleep(Duration::from_secs(25)).await;
                continue;
            };
            if previous.is_none()
                && !matches!(
                    timeout(Duration::from_secs(12), node.bootstrapped()).await,
                    Ok(true)
                )
            {
                status("Čekám na uzly DHT. Ověř dostupnost UDP.");
                sleep(Duration::from_secs(15)).await;
                continue;
            }
            // The Mainline socket is distinct from QUIC. Its observed IPv4
            // may suggest an IP but must never supply the QUIC port.
            let observed = node.info().await.public_address();
            // The mapping from the dedicated NAT socket is fresher than
            // Mainline's cached observation after a route change. Never mix ports.
            let observed_ip = self
                .1
                .as_ref()
                .and_then(punch::Path::public)
                .map(|s| s.ip())
                .or_else(|| observed.map(|s| IpAddr::V4(*s.ip())));
            let known = ep
                .addr()
                .ip_addrs()
                .any(|a| a.is_ipv4() && usable(*a) && Some(*a) != *guessed);
            let candidate = if !known
                && let Some(ip) = observed_ip
                && let Some(bound) = ep.bound_sockets().into_iter().find(|a| a.is_ipv4())
            {
                Some(SocketAddr::new(ip, bound.port())).filter(|a| usable(*a))
            } else {
                None
            };
            if *guessed != candidate {
                if let Some(old) = *guessed {
                    ep.remove_external_addr(&old).await;
                }
                if let Some(addr) = candidate {
                    ep.add_external_addr(addr).await;
                }
                *guessed = candidate;
            }
            let mut addr = EndpointAddr::new(ep.id());
            for a in ep.addr().ip_addrs().filter(|a| usable(**a)).take(12) {
                addr = addr.with_ip_addr(*a);
            }
            if let Some(a) = candidate
                && addr.addrs.len() < 12
            {
                addr = addr.with_ip_addr(a);
            }
            if addr.is_empty() {
                status("Běžná přímá trasa zatím nemá veřejnou adresu.");
            } else if Instant::now() >= due
                || previous
                    .as_ref()
                    .is_none_or(|(s, a)| *s != rank || *a != addr)
            {
                let result =
                    timeout(Duration::from_secs(16), self.put(&ticket.0, rank, &addr)).await;
                previous = Some((rank, addr));
                if matches!(result, Ok(Ok(()))) {
                    status(if candidate.is_some() {
                        "DHT · port běžné IPv4 trasy je odhadnutý."
                    } else {
                        "Kontakt je v DHT. Přímou dostupnost ověří připojující se člen."
                    });
                    due = Instant::now() + Duration::from_secs(100);
                } else {
                    status("Zápis do DHT se nezdařil. Pokus zopakuji.");
                    due = Instant::now() + Duration::from_secs(25);
                }
            }
            tokio::select! {_=sleep(Duration::from_secs(8))=>{},r=roster.changed()=>{if r.is_err(){return;}}}
        }
    }
}

#[cfg(test)]
#[path = "nat_tests.rs"]
mod nat_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn protected_and_fresh() -> Result<()> {
        let key: Key = rand::random();
        let addr = EndpointAddr::new(iroh::SecretKey::from_bytes(&rand::random()).public())
            .with_ip_addr("127.0.0.1:51312".parse()?);
        let seq = millis()?;
        let item = seal(&key, 2, &addr, seq)?;
        assert_eq!(open(&key, 2, &item, seq)?, addr);
        assert!(open(&key, 1, &item, seq).is_err());
        assert!(open(&[0; 24], 2, &item, seq).is_err());
        assert!(open(&key, 2, &item, seq + EXPIRES_MS + 1).is_err());
        assert!(open(&key, 2, &item, seq - 30_001).is_err());
        assert!(!item.value().windows(32).any(|s| s == addr.id.as_bytes()));
        let mut damaged = item.value().to_vec();
        *damaged.last_mut().unwrap() ^= 1;
        let altered = MutableItem::new(signer(&key, 2), &damaged, seq, None);
        assert!(open(&key, 2, &altered, seq).is_err());
        assert!(!usable("10.4.3.2:19201".parse()?));
        Ok(())
    }

    #[test]
    fn protected_group_catalog_is_room_and_time_bound() -> Result<()> {
        let key = rand::random();
        let now = millis()?;
        let node = volunteer::Node {
            addr: "1.2.3.4:42541".parse()?,
            pin: [8; 32],
        };
        let record = volunteer::Catalog([Some(node), None, None]);
        let item = seal(&key, Directory::GROUP_SLOT, &record, now)?;
        ensure!(Directory::open_group(&key, &item, now)? == record);
        ensure!(Directory::open_group(&rand::random(), &item, now).is_err());
        ensure!(Directory::open_group(&key, &item, now + 125_001).is_err());
        ensure!(Directory::open_group(&key, &item, now - 30_001).is_err());
        let legacy = seal(&key, Directory::RELAY_TLS_SLOT, &record, now)?;
        ensure!(Directory::open_group(&key, &legacy, now).is_err());
        let bad = volunteer::Catalog([Some(node), Some(node), None]);
        ensure!(
            Directory::open_group(&key, &seal(&key, Directory::GROUP_SLOT, &bad, now)?, now)
                .is_err()
        );
        Ok(())
    }
    #[test]
    fn invitation_preserves_legacy_route() -> Result<()> {
        let key: Key = rand::random();
        let relay: iroh::RelayUrl = "https://example.org".parse()?;
        for hint in [None, Some(relay)] {
            let code = format!("oz4-{}", B64.encode(postcard::to_allocvec(&(key, hint))?));
            let old = parse_ticket(&code)?;
            assert!(!old.direct());
            assert_eq!(old.code()?, code);
            assert!(parse_ticket(&code.replace("oz4-", "oz5-")).is_err());
        }
        let current = Ticket(key, Route::Dht).code()?;
        assert!(parse_ticket(&current)?.direct());
        assert!(parse_ticket(&current.replace("oz5-", "oz4-")).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn bep44_to_direct_quic_without_lan_or_relay() -> Result<()> {
        direct_quic(RoomOptions::from(false)).await
    }
    #[tokio::test]
    async fn public_catalog_to_direct_quic_without_invite_or_lan() -> Result<()> {
        direct_quic(RoomOptions::Public {
            capacity: Default::default(),
            title: "Hry".into(),
            live_only: true,
        })
        .await
    }
    async fn direct_quic(options: RoomOptions) -> Result<()> {
        let network = mainline::Testnet::builder(10).build()?;
        let client = || -> Result<Directory> {
            let node = Dht::builder()
                .bootstrap(&network.bootstrap)
                .bind_address(Ipv4Addr::LOCALHOST)
                .port(0)
                .build()?
                .as_async();
            Ok(Directory::isolated(node))
        };
        let writer = client()?;
        let reader = client()?;
        let source = security::endpoint(presets::Minimal)
            .relay_mode(iroh::RelayMode::Disabled)
            .bind_addr("127.0.0.1:0")?
            .alpns(vec![PROTOCOL.to_vec()])
            .bind()
            .await?;
        let visitor = endpoint(None).await?;
        assert_eq!(visitor.addr().relay_urls().count(), 0);
        let ticket = Arc::new(options.ticket()?);
        let key = ticket.0;
        let lookup_key = if let Some(room) = ticket.listing() {
            writer
                .publish_public(gossip::Announcement::new(
                    source.secret_key(),
                    crate::net::public_rooms::Listing {
                        room: room.clone(),
                        count: 1,
                        capacity: RoomCapacity(16),
                    },
                    millis()?,
                )?)
                .await?;
            let found = reader.public_list().await?;
            ensure!(found.len() == 1);
            found[0].validated()?.0
        } else {
            key
        };
        let mut contact = source.addr();
        let local = source
            .bound_sockets()
            .into_iter()
            .find(|a| a.is_ipv4())
            .unwrap();
        contact = contact.with_ip_addr(local);
        source.add_external_addr(local).await;
        let roster = continuity::Roster {
            addresses: vec![contact.clone()],
            capacity: RoomCapacity(16),
        };
        let (_tx, rx) = watch::channel(roster.clone());
        let (events, progress) = stdq::sync_channel(8);
        let publisher = tokio::spawn(writer.publish(source.clone(), ticket, rx, events));
        let published =
            tokio::task::spawn_blocking(move || progress.recv_timeout(Duration::from_secs(22)))
                .await??;
        let Output::Directory(status) = published else {
            unreachable!()
        };
        assert!(status.contains("Kontakt je v DHT"), "{status}");
        let accept = async {
            let conn = source.accept().await.context("closed")?.await?;
            ensure!(conn.alpn() == PROTOCOL);
            continuity::answer(conn, key, roster).await
        };
        // Query Mainline only, deliberately skipping all local multicast hints.
        let (reply, received) = timeout(Duration::from_secs(15), async {
            tokio::join!(accept, reader.get(&visitor, &lookup_key, 0))
        })
        .await?;
        reply?;
        let received = received?;
        assert_eq!(received.capacity.0, 16);
        let received = received.addresses;
        assert_eq!(received[0].id, source.id());
        assert_eq!(received[0].relay_urls().count(), 0);
        println!(
            "BEP44: 10 local DHT nodes, separate writer and reader, live QUIC reply, zero relays"
        );
        publisher.abort();
        source.close().await;
        visitor.close().await;
        Ok(())
    }

    #[tokio::test]
    #[ignore = "read-only connectivity check against public Mainline nodes"]
    async fn public_bootstrap_only() -> Result<()> {
        let node = tokio::task::spawn_blocking(public_node).await??;
        ensure!(
            timeout(Duration::from_secs(25), node.bootstrapped()).await?,
            "Mainline bootstrap unavailable"
        );
        let routes = node.to_bootstrap().await;
        println!(
            "Mainline bootstrap reached {} routing contacts, no room published",
            routes.len()
        );
        ensure!(!routes.is_empty());
        Ok(())
    }
}
