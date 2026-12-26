//! Discovery uses a separate public swarm for mode 4. Only successful
//! registrations may enter the private, short-lived room record.
use super::*;
use std::collections::BTreeSet;

pub(super) fn swarm() -> mainline::Id {
    let digest = ring::digest::digest(&ring::digest::SHA256, b"bitwave/volunteer/tls/group/1");
    mainline::Id::from_bytes(&digest.as_ref()[..20]).unwrap()
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(in crate::net) struct Node {
    pub addr: SocketAddrV4,
    pub pin: Token,
}

// Fixed length bounds decoding before allocation, even for an invalid offer.
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::net) struct Catalog(pub [Option<Node>; 3]);

impl Catalog {
    pub(in crate::net) fn validate(&self) -> Result<()> {
        let mut unique = BTreeSet::new();
        for n in self.0.iter().flatten() {
            ensure!(valid(n.addr) && unique.insert(n.addr) && n.pin != [0; 32]);
        }
        ensure!(!unique.is_empty());
        Ok(())
    }
    pub(in crate::net) fn sorted(mut self, key: &Key) -> Self {
        self.0
            .sort_by_key(|opt| opt.map_or((true, [0; 32]), |n| (false, rank(key, n.addr))));
        self
    }
}
pub(in crate::net) enum Destination {
    Manual(String),
    Public(SocketAddrV4, Option<Token>),
}

// Each room has a stable preference even if Mainline returns a different order.
fn rank(key: &Key, addr: SocketAddrV4) -> Token {
    continuity::tag(
        key,
        &[
            b"bitwave/relay/rank/1".as_slice(),
            &addr.ip().octets(),
            &addr.port().to_be_bytes(),
        ]
        .concat(),
    )
}
pub(super) async fn public_nodes(dir: &dht::Directory) -> Result<BTreeSet<SocketAddrV4>> {
    let node = dir.node().await?;
    let mut peers = node.get_peers(swarm());
    let mut found = BTreeSet::new();
    let mut until = Instant::now() + Duration::from_secs(7);
    while let Ok(Some(batch)) = timeout(
        until.saturating_duration_since(Instant::now()),
        peers.next(),
    )
    .await
    {
        let first = found.is_empty();
        for addr in batch {
            if valid(addr) {
                found.insert(addr);
            }
            if found.len() >= 32 {
                return Ok(found);
            }
        }
        if first && !found.is_empty() {
            until = until.min(Instant::now() + Duration::from_millis(650));
        }
    }
    Ok(found)
}

pub(in crate::net) struct Scan {
    pub candidates: Vec<(SocketAddrV4, Option<Token>)>,
    pub shared: Catalog,
}

pub(in crate::net) async fn discover(dir: dht::Directory, key: Key, active: Catalog) -> Scan {
    let (room, public) = tokio::join!(
        timeout(Duration::from_secs(8), dir.read_group(&key)),
        async {
            if active.0.iter().all(Option::is_some) {
                return BTreeSet::new();
            }
            timeout(Duration::from_secs(8), public_nodes(&dir))
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default()
        }
    );
    let (shared, age) = room.ok().and_then(Result::ok).unwrap_or_default();
    let mut pool = public
        .into_iter()
        .map(|a| (a, None))
        .collect::<BTreeMap<_, _>>();
    for n in shared.0.iter().flatten() {
        pool.insert(n.addr, Some(n.pin));
    }
    let mut candidates = pool.into_iter().collect::<Vec<_>>();
    candidates.sort_by_key(|&(addr, pin)| (pin.is_none(), rank(&key, addr)));
    let active = active.sorted(&key);
    // Refresh from any connected participant. A failed lookup or an empty
    // slot is never a reason to tear down a working QUIC session.
    let mut published = shared;
    // A concurrent joiner may see a different slice of the public swarm.
    // Give it time to try the pinned room list instead of replacing that
    // list with unrelated addresses before the first handshake.
    let covers = shared
        .0
        .iter()
        .flatten()
        .all(|n| active.0.contains(&Some(*n)));
    if active.validate().is_ok()
        && ((active != shared && covers) || age >= 55_000)
        && matches!(
            timeout(Duration::from_secs(10), dir.publish_group(&key, &active)).await,
            Ok(Ok(()))
        )
    {
        published = active;
    }
    Scan {
        candidates,
        shared: published,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_public_group_and_consistent_order() {
        let a = Node {
            addr: "1.2.3.4:42541".parse().unwrap(),
            pin: [1; 32],
        };
        let b = Node {
            addr: "5.6.7.8:42541".parse().unwrap(),
            pin: [2; 32],
        };
        let key = rand::random();
        assert_ne!(swarm(), super::super::swarm());
        assert!(Catalog([Some(a), Some(a), None]).validate().is_err());
        assert!(Catalog([Some(a), Some(b), None]).validate().is_ok());
        assert!(
            Catalog([Some(b), None, Some(a)]).sorted(&key)
                == Catalog([Some(a), Some(b), None]).sorted(&key)
        );
        for raw in [
            "192.168.1.1:42541",
            "10.0.0.1:42541",
            "1.2.3.4:80",
            "100.64.0.1:42541",
            "169.254.1.1:42541",
            "224.0.0.1:42541",
        ] {
            let bad = Node {
                addr: raw.parse().unwrap(),
                ..a
            };
            assert!(Catalog([Some(bad), None, None]).validate().is_err());
        }
    }
}
