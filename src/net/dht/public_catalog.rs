//! A public prefix trie. A page is only a routing hint. Each occupant
//! authenticates its own announcement separately from the shared BEP44 key.
use super::*;
use crate::net::{
    gossip::{Announcement, TTL},
    nearby::Tag,
};
use std::collections::VecDeque;

const ROOT_BITS: u8 = 3;
const PERIOD: i64 = 900_000;
const PAGE: usize = 3;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Prefix {
    bits: u8,
    value: u128,
}
impl Prefix {
    fn of(tag: Tag, bits: u8) -> Self {
        Self {
            bits,
            value: u128::from_be_bytes(tag) >> (128 - bits),
        }
    }
    fn child(self, bit: u8) -> Self {
        Self {
            bits: self.bits + 1,
            value: (self.value << 1) | bit as u128,
        }
    }
    fn key(self, epoch: i64) -> Key {
        let input = [
            b"BitWave/public-index/v3".as_slice(),
            &epoch.to_be_bytes(),
            &[self.bits],
            &self.value.to_be_bytes(),
        ]
        .concat();
        ring::digest::digest(&ring::digest::SHA256, &input).as_ref()[..24]
            .try_into()
            .unwrap()
    }
}
#[derive(Default, Serialize, Deserialize)]
struct Page {
    children: u8,
    entries: [Option<Announcement>; PAGE],
}
#[derive(Debug, PartialEq, Eq)]
enum Placement {
    Current,
    Store,
    Descend(Prefix),
}

impl Page {
    fn unpack(item: &MutableItem, key: &Key, path: Prefix, now: i64) -> Result<Self> {
        ensure!(item.key() == &signer(key, 0).verifying_key().to_bytes());
        ensure!(item.value().len() <= 990 && item.seq() <= now + 10_000);
        let (mut page, rest) = postcard::take_from_bytes::<Self>(item.value())?;
        ensure!(rest.is_empty() && page.children <= 3 && (path.bits < 128 || page.children == 0));
        for entry in &mut page.entries {
            if let Some(ad) = entry
                && !ad
                    .check(now)
                    .is_ok_and(|tag| Prefix::of(tag, path.bits) == path)
            {
                *entry = None;
            }
        }
        Ok(page)
    }
    // Existing rooms stay reachable during a split, even if the publisher
    // disconnects before the first child is written. Branches expire by epoch.
    fn place(&mut self, path: Prefix, tag: Tag, ad: &Announcement) -> Result<Placement> {
        let existing = self
            .entries
            .iter_mut()
            .flatten()
            .find(|e| e.listing.room == ad.listing.room);
        if let Some(entry) = existing {
            // Some replicas may have committed the previous PUT even when
            // the caller saw an error. Both records have passed validation.
            // Only an exact signed match is a successful no-op. Never renew
            // its timestamp, rewrite the page or accept a stale replacement.
            if entry == ad {
                return Ok(Placement::Current);
            }
            ensure!(ad.newer(entry), "Starší nebo souběžná nabídka.");
            *entry = ad.clone();
            return Ok(Placement::Store);
        }
        if let Some(free) = self.entries.iter_mut().find(|a| a.is_none())
            && ad.listing.count > 0
        {
            *free = Some(ad.clone());
            return Ok(Placement::Store);
        }
        ensure!(path.bits < 128);
        let next = Prefix::of(tag, path.bits + 1);
        let flag = 1 << (next.value & 1);
        ensure!(ad.listing.count > 0 || self.children & flag != 0);
        self.children |= flag;
        Ok(Placement::Descend(next))
    }
    fn branches(&self, p: Prefix) -> impl Iterator<Item = Prefix> + '_ {
        (0..2)
            .filter(move |bit| self.children & (1 << bit) != 0)
            .map(move |bit| p.child(bit))
    }
}
async fn read_page(node: &AsyncDht, epoch: i64, path: Prefix) -> Result<(Page, Option<i64>)> {
    let key = path.key(epoch);
    let public = signer(&key, 0).verifying_key().to_bytes();
    let Some(item) = node.get_mutable_most_recent(&public, None).await else {
        return Ok((Page::default(), None));
    };
    Ok((
        Page::unpack(&item, &key, path, millis()?)?,
        Some(item.seq()),
    ))
}
impl Directory {
    async fn catalog_node(&self) -> Result<Arc<AsyncDht>> {
        let node = self.node().await?;
        ensure!(
            matches!(
                timeout(Duration::from_secs(12), node.bootstrapped()).await,
                Ok(true)
            ),
            "DHT není k dispozici."
        );
        Ok(node)
    }
    pub(in crate::net) async fn publish_public(&self, ad: Announcement) -> Result<()> {
        let tag = ad.check(millis()?)?;
        let node = self.catalog_node().await?;
        let epoch = millis()? / PERIOD;
        let mut path = Prefix::of(tag, ROOT_BITS);
        loop {
            for attempt in 0..3 {
                let (mut page, previous) = read_page(&node, epoch, path).await?;
                let before = page.children;
                let next = match page.place(path, tag, &ad)? {
                    Placement::Current => return Ok(()),
                    Placement::Store => None,
                    Placement::Descend(child) => Some(child),
                };
                if next.is_none() || page.children != before {
                    let bytes = postcard::to_allocvec(&page)?;
                    ensure!(bytes.len() <= 990);
                    let seq = millis()?.max(previous.unwrap_or(0) + 1);
                    let item = MutableItem::new(signer(&path.key(epoch), 0), &bytes, seq, None);
                    if let Err(e) = node.put_mutable(item, previous).await {
                        if attempt == 2 {
                            return Err(e.into());
                        }
                        sleep(Duration::from_millis(rand::random_range(80..350))).await;
                        continue;
                    }
                }
                let Some(child) = next else {
                    return Ok(());
                };
                path = child;
                break;
            }
        }
    }

    /// Fetch roots first, then only advertised branches. Demand comes from
    /// scrolling, never from an untrusted count or an arbitrary network URL.
    pub(in crate::net) async fn scan_public(
        &self,
        mut demand: watch::Receiver<usize>,
        mut found: impl FnMut(Announcement),
    ) -> Result<()> {
        let node = self.catalog_node().await?;
        let now = millis()?;
        let epoch = now / PERIOD;
        let mut pages = VecDeque::new();
        for bucket in (epoch - i64::from(now % PERIOD < TTL)..=epoch).rev() {
            for value in 0..1 << ROOT_BITS {
                pages.push_back((
                    bucket,
                    Prefix {
                        bits: ROOT_BITS,
                        value,
                    },
                ));
            }
        }
        let roots = pages.len();
        let mut jobs = tokio::task::JoinSet::new();
        let mut latest: BTreeMap<Tag, Announcement> = BTreeMap::new();
        let mut requests = 0;
        let mut live = 0usize;
        loop {
            let goal = *demand.borrow_and_update();
            let budget = roots.saturating_add(goal.saturating_mul(2));
            while jobs.len() < 4
                && requests < budget
                && (requests < roots || live < goal)
                && let Some((bucket, path)) = pages.pop_front()
            {
                let node = node.clone();
                requests += 1;
                jobs.spawn(async move {
                    (
                        bucket,
                        path,
                        timeout(Duration::from_secs(16), read_page(&node, bucket, path)).await,
                    )
                });
            }
            let Some(result) = jobs.join_next().await else {
                if !pages.is_empty()
                    && matches!(
                        timeout(Duration::from_secs(10), demand.changed()).await,
                        Ok(Ok(()))
                    )
                {
                    continue;
                }
                break;
            };
            if let Ok((bucket, path, Ok(Ok((page, _))))) = result {
                pages.extend(page.branches(path).map(|child| (bucket, child)));
                for ad in page.entries.into_iter().flatten() {
                    let tag = nearby::tag(&ad.listing.room.ticket()?);
                    if latest.get(&tag).is_none_or(|old| ad.newer(old)) {
                        if latest.get(&tag).is_some_and(|old| old.listing.count > 0) {
                            live -= 1;
                        }
                        live += usize::from(ad.listing.count > 0);
                        latest.insert(tag, ad.clone());
                        found(ad);
                    }
                }
            }
        }
        Ok(())
    }
    #[cfg(test)]
    pub(in crate::net) async fn public_list(&self) -> Result<Vec<public_rooms::Listing>> {
        let mut rooms = BTreeMap::new();
        self.scan_public(watch::channel(24).1, |ad| {
            if let Ok(tag) = ad.check(millis().unwrap()) {
                rooms.insert(tag, ad.listing);
            }
        })
        .await?;
        Ok(rooms.into_values().collect())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::public_rooms::Listing;
    fn example() -> Listing {
        Listing {
            room: PublicRoom {
                id: rand::random(),
                title: "Klub".into(),
                live_only: true,
            },
            count: 3,
            capacity: RoomCapacity(16),
        }
    }
    #[test]
    fn already_published_is_idempotent_without_replacing_newer_occupancy() -> Result<()> {
        let key = iroh::SecretKey::from_bytes(&rand::random());
        let now = millis()?;
        let mut room = example();
        let initial = Announcement::new(&key, room.clone(), now)?;
        let tag = initial.check(now)?;
        let path = Prefix::of(tag, ROOT_BITS);
        let mut page = Page::default();
        assert_eq!(page.place(path, tag, &initial)?, Placement::Store);
        let saved = postcard::to_allocvec(&page)?;
        let retry = postcard::from_bytes(&postcard::to_allocvec(&initial)?)?;
        assert_eq!(page.place(path, tag, &retry)?, Placement::Current);
        room.count = 9;
        let conflict = Announcement::new(&key, room.clone(), now)?;
        assert!(page.place(path, tag, &conflict).is_err());
        assert_eq!(postcard::to_allocvec(&page)?, saved);
        let updated = Announcement::new(&key, room, now + 1)?;
        assert_eq!(page.place(path, tag, &updated)?, Placement::Store);
        assert!(page.place(path, tag, &initial).is_err());
        assert_eq!(page.entries[0].as_ref(), Some(&updated));
        Ok(())
    }

    #[test]
    fn splits_roundtrip_1024_public_rooms() -> Result<()> {
        let key = iroh::SecretKey::from_bytes(&rand::random());
        let now = millis()?;
        let mut tree = BTreeMap::<Prefix, Page>::new();
        let mut tags = std::collections::BTreeSet::new();
        for _ in 0..1024 {
            let mut l = example();
            l.room.title = "💬".repeat(24);
            let ad = Announcement::new(&key, l, now)?;
            let tag = ad.check(now)?;
            tags.insert(tag);
            let mut path = Prefix::of(tag, ROOT_BITS);
            while let Placement::Descend(next) =
                tree.entry(path).or_default().place(path, tag, &ad)?
            {
                path = next;
            }
        }
        let mut todo: Vec<_> = (0..1 << ROOT_BITS)
            .map(|value| Prefix {
                value,
                bits: ROOT_BITS,
            })
            .collect();
        while let Some(path) = todo.pop() {
            let bytes = postcard::to_allocvec(&tree[&path])?;
            assert!(bytes.len() <= 990);
            let k = path.key(1);
            let item = MutableItem::new(signer(&k, 0), &bytes, now, None);
            let page = Page::unpack(&item, &k, path, now)?;
            todo.extend(page.branches(path));
            for ad in page.entries.into_iter().flatten() {
                assert!(tags.remove(&ad.check(now)?));
            }
            assert!(
                Page::unpack(&item, &k, path, now + TTL)?
                    .entries
                    .iter()
                    .all(Option::is_none)
            );
        }
        assert!(tags.is_empty());
        Ok(())
    }
    #[tokio::test]
    async fn discovery_between_two_isolated_nodes() -> Result<()> {
        let network = mainline::Testnet::builder(10).build()?;
        let client = || -> Result<Directory> {
            Ok(Directory::isolated(
                Dht::builder()
                    .bootstrap(&network.bootstrap)
                    .bind_address(std::net::Ipv4Addr::LOCALHOST)
                    .port(0)
                    .build()?
                    .as_async(),
            ))
        };
        let writer = client()?;
        let reader = client()?;
        let listing = example();
        writer
            .publish_public(Announcement::new(
                &iroh::SecretKey::from_bytes(&rand::random()),
                listing.clone(),
                millis()?,
            )?)
            .await?;
        let rooms = reader.public_list().await?;
        assert_eq!(rooms.len(), 1);
        assert_eq!(rooms[0], listing);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "exercises multiple serial writes on ten isolated DHT nodes"]
    async fn split_and_refresh_on_loopback_dht() -> Result<()> {
        let network = mainline::Testnet::builder(10).build()?;
        let client = || -> Result<Directory> {
            Ok(Directory::isolated(
                Dht::builder()
                    .bootstrap(&network.bootstrap)
                    .bind_address(std::net::Ipv4Addr::LOCALHOST)
                    .port(0)
                    .build()?
                    .as_async(),
            ))
        };
        let writer = client()?;
        let reader = client()?;
        let key = iroh::SecretKey::from_bytes(&rand::random());
        let mut entries = Vec::new();
        while entries.len() < 4 {
            let l = example();
            if Prefix::of(nearby::tag(&l.validated()?), ROOT_BITS).value == 1 {
                entries.push(l);
            }
        }
        // Match Source::sign even when two local writes finish in one tick.
        let mut last = 0;
        for l in &entries {
            last = millis()?.max(last + 1);
            writer
                .publish_public(Announcement::new(&key, l.clone(), last)?)
                .await?;
        }
        entries[3].count = 9;
        let updated = Announcement::new(&key, entries[3].clone(), millis()?.max(last + 1))?;
        writer.publish_public(updated.clone()).await?;
        writer.publish_public(updated).await?;
        let found = reader.public_list().await?;
        assert_eq!(found.len(), entries.len());
        for l in entries {
            assert!(found.contains(&l), "{found:?}");
        }
        Ok(())
    }
}
