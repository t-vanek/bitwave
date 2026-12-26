//! Only detached media can be reclaimed. Never trust a remote creation
//! timestamp or a backup's ownership hint to decide what may be discarded.
use super::*;

const DAY: u64 = 86_400_000;
pub const GIB: u64 = 1 << 30;
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Policy {
    pub automatic: bool,
    pub permanent_groups: bool,
    pub days: u16,
    pub gib: u16,
}
const DEFAULT: Policy = Policy {
    automatic: true,
    permanent_groups: false,
    days: 90,
    gib: 5,
};
impl Default for Policy {
    fn default() -> Self {
        DEFAULT
    }
}
impl Policy {
    pub fn valid(mut self) -> Self {
        self.days = self.days.clamp(1, 3650);
        self.gib = self.gib.clamp(1, 1000);
        self
    }
}
static POLICY: Mutex<Policy> = Mutex::new(DEFAULT);
pub(super) fn permanent_enabled() -> bool {
    POLICY.lock().is_ok_and(|p| p.permanent_groups)
}
pub fn configure(policy: Policy) {
    *POLICY.lock().unwrap() = policy.valid();
}

#[derive(Default)]
pub struct Footprint {
    pub posts: u64,
    pub dag: u64,
    pub recovery: u64,
    pub disk: Option<(u64, u64)>,
    pub postponed: bool,
    pub last_compaction: Option<(u64, u64)>,
    pub checkpoints: u64,
}
impl Footprint {
    // Includes staging, an uncompressed block and two published manifests.
    // The final check uses actual byte counts immediately before publication.
    pub(super) fn estimate(bytes: u64) -> u64 {
        bytes.saturating_mul(2).saturating_add(64 * durable::MIB)
    }
    pub(super) fn total(path: &Path) -> Result<u64> {
        let s = Self::read(path)?;
        Ok(s.posts + s.dag + s.checkpoints)
    }
    pub(super) fn report(path: &Path, result: Option<(u64, u64)>) -> Result<()> {
        segments::atomic(
            &path.with_extension("savings"),
            &history::protect(&postcard::to_allocvec(&result)?, true)?,
        )
    }
    fn last(path: &Path) -> Option<(u64, u64)> {
        let f = path.with_extension("savings");
        if f.metadata().ok()?.len() > 4096 {
            return None;
        }
        let b = history::protect(&std::fs::read(f).ok()?, false).ok()?;
        postcard::from_bytes(&b).ok()?
    }
    pub fn measure(code: &str) -> Result<Self> {
        Self::read(&path(&parse_ticket(code)?).context("Chybí cesta k archivu.")?)
    }
    pub(super) fn read(path: &Path) -> Result<Self> {
        use std::{fs, io::ErrorKind};
        fn directory(dir: &Path) -> std::io::Result<(u64, u64)> {
            let mut recovery = 0;
            let mut size = 0;
            if dir.try_exists()? {
                for item in fs::read_dir(dir)? {
                    let item = item?;
                    match item.metadata() {
                        Ok(m) if m.is_file() => {
                            size += m.len();
                            if item.path().extension().is_some_and(|s| s == "ml32") {
                                recovery += m.len();
                            }
                        }
                        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
                        _ => {}
                    }
                }
            }
            Ok((size, recovery))
        }
        let mut checkpoints = 0;
        for ext in ["dpapi", "mirror", "pin", "pin2", "resume", "dirty", "prune"] {
            match fs::metadata(path.with_extension(ext)) {
                Ok(m) => checkpoints += m.len(),
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        let (dag, recovery) = directory(&path.with_extension("dag"))?;
        let posts = directory(&path.with_extension("posts"))?.0;
        let disk = path
            .parent()
            .and_then(|p| durable::available(p).ok())
            .map(|free| (free, Self::estimate(posts + dag + checkpoints)));
        let last_compaction = Self::last(path);
        Ok(Self {
            posts,
            disk,
            dag,
            recovery,
            postponed: path.with_extension("savings").exists() && last_compaction.is_none(),
            last_compaction,
            checkpoints,
        })
    }
}
#[derive(Default, PartialEq, Clone, Copy)]
pub struct Traffic {
    pub batches: u64,
    pub objects: u64,
    pub bytes: u64,
    pub avoided: u64,
    pub elapsed: Duration,
}
impl Traffic {
    pub(crate) fn record(&mut self, rows: &[Option<Frame>], elapsed: Duration) {
        let n = rows.iter().flatten().count() as u64;
        self.batches += 1;
        self.objects += n;
        self.bytes += rows.iter().flatten().map(|r| r.len() as u64).sum::<u64>();
        self.elapsed += elapsed;
        self.avoided += n.saturating_sub(1) * hybrid::LEN as u64;
    }
}
#[derive(Default, PartialEq, Clone)]
pub struct Usage {
    pub groups: usize,
    pub permanent: usize,
    pub waiting: usize,
    pub active_ml: u64,
    pub ml_bytes: u64,
    pub ed_bytes: u64,
    pub vote_proofs: usize,
    pub traffic: Traffic,
    pub received: u64,
    pub owned: u64,
    pub missing: usize,
    pub bodies: u64,
    pub cleaning: bool,
    pub released: u64,
    pub runs: u64,
}
#[derive(Default)]
pub(super) struct Cleanup {
    last: Option<(Instant, Policy)>,
    pending: Option<stdq::Receiver<Result<Entry>>>,
    released: u64,
    runs: u64,
    manual: bool,
}
impl Entry {
    fn detach(mut self, room: Hash) -> Result<Self> {
        let bytes = self.bytes()?;
        let mut b = Bundle::parse(&room, &bytes)?;
        let m = &b.doc.message;
        ensure!(
            !self.mine
                && b.doc.id == self.id
                && m.author == self.author
                && self.meta.detachable()
                && b.doc.attachment.is_some()
                && self.meta.image as usize == m.image.len()
                && b.doc.payload == self.meta.payload
                && digest(b.raw) == self.document
        );
        b.raw = &b.raw[..b.raw.len() - m.image.len()];
        let packed = b.pack()?;
        let restored = Bundle::parse(&room, &packed)?;
        ensure!(restored.doc.missing_image() && restored.doc.payload == self.meta.payload);
        self.meta.evicted = Some(self.hash);
        self.meta.image = 0;
        self.meta.missing = true;
        self.document = digest(b.raw);
        self.hash = digest(&packed);
        self.size = packed.len();
        self.raw = Body::new(packed);
        Ok(self)
    }
}
impl Archive {
    fn owned(&self, e: &Entry) -> bool {
        e.mine || self.signing_key(e.author).is_some()
    }
    pub(super) fn usage(&self) -> Usage {
        let groups = self.graph.groups.len();
        let mut usage = Usage {
            groups,
            permanent: self.graph.groups.permanent(),
            waiting: self.graph.groups.waiting(),
            active_ml: (self.graph.len()
                - self.graph.classical_count()
                - groups * (dag::groups::WIDTH - 1)) as u64
                * hybrid::ML as u64,
            // Logical signature bytes once per accepted event. Excludes keys,
            // profile records, fork evidence, local checkpoints and mirrors.
            ml_bytes: (self.graph.len() - self.graph.classical_count()) as u64 * hybrid::ML as u64,
            ed_bytes: self.graph.len() as u64 * 128,
            cleaning: self.cleanup.pending.is_some() || self.cleanup.manual,
            released: self.cleanup.released,
            runs: self.cleanup.runs,
            ..Default::default()
        };
        for e in &self.entries {
            usage.bodies += e.size as u64;
            usage.vote_proofs += e.meta.votes.len();
            usage.missing += usize::from(e.meta.missing);
            if e.meta.detachable() {
                if self.owned(e) {
                    usage.owned += e.meta.image as u64;
                } else {
                    usage.received += e.meta.image as u64;
                }
            }
        }
        usage
    }
    fn candidates(&self, time: u64, age: u64, limit: u64) -> Snapshot {
        let mut items: Vec<_> = self
            .entries
            .iter()
            .filter(|e| e.meta.detachable() && !self.owned(e))
            .collect();
        let mut bytes = items.iter().map(|e| e.meta.image as u64).sum::<u64>();
        items.sort_unstable_by_key(|e| (e.meta.cached_at, e.id));
        items
            .into_iter()
            .take_while(|e| {
                let remove = bytes > limit || time.saturating_sub(e.meta.cached_at) >= age;
                bytes -= e.meta.image as u64;
                remove
            })
            .cloned()
            .collect()
    }
    pub fn optimize(&mut self) {
        if self.cleanup.pending.is_none() {
            self.cleanup.manual = true;
        }
    }
    fn replace_cached(&mut self, next: Entry) -> Option<Hash> {
        let i = self
            .entries
            .binary_search_by_key(&next.cursor(), Entry::cursor)
            .ok()?;
        let old = &self.entries[i];
        if next.meta.evicted != Some(old.hash)
            || self.owned(old)
            || old.meta.payload != next.meta.payload
        {
            return None;
        }
        self.cleanup.released += old.meta.image as u64;
        let id = old.id;
        self.entries[i] = next;
        Some(id)
    }
    pub fn maintain(&mut self) -> (Vec<Hash>, bool) {
        let mut changed = vec![];
        if self.writer.is_none() || !self.writable() {
            return (changed, false);
        }
        let mut failed = false;
        let policy = *POLICY.lock().unwrap();
        if self.cleanup.pending.is_some() {
            // A change in the rules cancels queued, uncommitted evictions.
            if self.cleanup.last.is_none_or(|(_, p)| p != policy) {
                self.cleanup.pending = None;
                self.cleanup.last = None;
            }
            for _ in 0..16 {
                let Some(rx) = &self.cleanup.pending else {
                    break;
                };
                match rx.try_recv() {
                    Ok(Ok(e)) => {
                        if let Some(id) = self.replace_cached(e) {
                            changed.push(id)
                        }
                    }
                    Ok(Err(_)) => {
                        failed = true;
                        self.cleanup.pending = None;
                        break;
                    }
                    Err(stdq::TryRecvError::Empty) => break,
                    Err(stdq::TryRecvError::Disconnected) => {
                        self.cleanup.pending = None;
                        self.cleanup.runs += 1;
                        break;
                    }
                }
            }
            if !changed.is_empty() {
                self.checkpoint();
            }
            return (changed, failed);
        }
        if !self.cleanup.manual
            && (!policy.automatic
                || self
                    .cleanup
                    .last
                    .is_some_and(|(t, p)| p == policy && t.elapsed() < Duration::from_secs(30)))
        {
            return (changed, false);
        }
        let manual = std::mem::take(&mut self.cleanup.manual);
        self.cleanup.last = Some((Instant::now(), policy));
        self.cleanup.released = 0;
        let items = self.candidates(now(), policy.days as u64 * DAY, policy.gib as u64 * GIB);
        if manual {
            self.checkpoint();
        }
        if items.is_empty() {
            self.cleanup.runs += 1;
            return (changed, false);
        }
        let (tx, rx) = stdq::sync_channel(4);
        self.cleanup.pending = Some(rx);
        let room = self.scope;
        tokio::task::spawn_blocking(move || {
            for e in items {
                if tx.send(e.detach(room)).is_err() {
                    break;
                }
            }
        });
        (changed, false)
    }
}

#[cfg(test)]
impl Archive {
    pub fn test_cleanup(&mut self) -> Result<Vec<Hash>> {
        let mut ids = Vec::new();
        for e in self.candidates(now() + 91 * DAY, 90 * DAY, 5 * GIB) {
            let next = e.detach(self.scope)?;
            ids.extend(self.replace_cached(next));
        }
        Ok(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pair() -> (Archive, Archive) {
        let t = Ticket(rand::random(), Route::Dht);
        (Archive::new(&t), Archive::new(&t))
    }
    #[test]
    fn one_proof_binds_text_file_and_node_and_links_after_catchup() -> Result<()> {
        let (mut a, mut b) = pair();
        let image = crate::picture::fixture(true);
        let raw = a.create("Eva", "popisek", &image, None)?;
        a.insert(raw.clone(), Origin::Local)?;
        assert_eq!(a.graph.len(), 2);
        let node = postcard::to_allocvec(a.graph.snapshot()[1].as_ref())?;
        assert!(raw[V4.len()..].starts_with(&node));
        for index in [
            V4.len() + node.len() - 1,
            V4.len() + node.len() - 100,
            raw.len() - 1,
            raw.len() - image.len() - 2,
            raw.windows(7).position(|w| w == b"popisek").unwrap(),
        ] {
            let mut bad = (*raw).clone();
            bad[index] ^= 1;
            assert!(verify(&a.scope, &bad).is_err());
        }
        let mut partial = (*raw).clone();
        partial.pop();
        assert!(verify(&a.scope, &partial).is_err());
        assert!(verify(&rand::random(), &raw).is_err());
        b.insert(raw.clone(), Origin::History)?;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("test.dpapi");
        let body = content::object(&path, &digest(&raw), "body");
        let linked = body.with_extension("ref");
        segments::commit(&path, &b.entries, b.graph.freeze(b.scope))?;
        let original = body.metadata()?.len();
        assert_eq!(b.status(vec![]).confirmed, 0);
        for n in a.graph.snapshot() {
            b.graph.receive(&b.scope, (*n).clone())?;
        }
        segments::commit(&path, &b.entries, b.graph.freeze(b.scope))?;
        let compact = linked.metadata()?.len();
        let usage = Footprint::read(&path)?;
        assert!(usage.posts >= compact && usage.checkpoints > 0);
        eprintln!("DPAPI message body before {original} after {compact}");
        assert!(original > compact + 3000 && !body.exists());
        assert_eq!(b.status(vec![]).confirmed, 1);
        let (_, rows, graph) = load(&path, &b.scope)?;
        assert_eq!(graph.heads(), a.graph.heads());
        assert_eq!(rows[0].bytes()?, raw);
        Ok(())
    }
    #[tokio::test]
    async fn automatic_worker_checkpoints_before_retirement() -> Result<()> {
        let (mut a, mut b) = pair();
        let image = crate::picture::fixture(false);
        let remote = a.create("Eva", "starý obrázek", &image, None)?;
        let id = b.insert(remote, Origin::History)?.unwrap().details.id;
        let local = b.create("Jan", "moje", &image, None)?;
        b.insert(local, Origin::Local)?;
        for e in &mut b.entries {
            e.meta.cached_at = 1;
        }
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("archive.dpapi");
        segments::commit(&path, &b.entries, b.graph.freeze(b.scope))?;
        let (tx, _rx) = stdq::sync_channel(4);
        b.writer = Some(Writer::new(path.clone(), tx)?);
        let mut removed = vec![];
        for _ in 0..250 {
            let (changed, failed) = b.maintain();
            assert!(!failed);
            removed.extend(changed);
            if b.cleanup.runs > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(removed, [id]);
        drop(b.writer.take());
        let (_, rows, graph) = load(&path, &b.scope)?;
        b.graph = graph;
        let posts = b.install_records(rows)?;
        assert!(
            posts
                .iter()
                .any(|p| p.mine && p.image.as_deref() == Some(&image))
        );
        assert!(
            posts
                .iter()
                .any(|p| !p.mine && p.details.missing_image && p.body == "starý obrázek")
        );
        Ok(())
    }
    #[test]
    fn linked_message_survives_segment_rotation() -> Result<()> {
        let (mut a, _) = pair();
        let raw = a.create("Eva", "začátek", &[], None)?;
        a.insert(raw.clone(), Origin::Local)?;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("archive.dpapi");
        segments::commit(&path, &a.entries, a.graph.freeze(a.scope))?;
        a.seed(dag::BLOCK);
        segments::commit(&path, &a.entries, a.graph.freeze(a.scope))?;
        assert_eq!(a.graph.archived(), dag::BLOCK);
        assert_eq!(a.entries[0].bytes()?, raw);
        let (_, rows, g) = load(&path, &a.scope)?;
        assert_eq!(g.heads(), a.graph.heads());
        assert_eq!(rows[0].bytes()?, raw);
        Ok(())
    }
    #[test]
    fn limits_are_inclusive_and_never_target_local_or_legacy_images() -> Result<()> {
        let (mut a, mut b) = pair();
        let image = crate::picture::fixture(false);
        let raw = b.create("Jan", "moje", &image, None)?;
        b.insert(raw, Origin::Local)?;
        let raw = a.create("Eva", "přijatá", &image, None)?;
        let id = b.insert(raw, Origin::History)?.unwrap().details.id;
        let old = sign(
            b.scope,
            &a.secret,
            &Message {
                author: a.secret.public(),
                nonce: rand::random(),
                stamp: now(),
                name: "Eva",
                text: "starší",
                image: &image,
            },
            Revision::default(),
        )?;
        b.insert(old, Origin::History)?;
        let e = b.entries.iter().find(|e| e.id == id).unwrap().clone();
        let t = e.meta.cached_at;
        assert!(b.candidates(t + 90 * DAY - 1, 90 * DAY, 5 * GIB).is_empty());
        assert_eq!(b.candidates(t + 90 * DAY, 90 * DAY, 5 * GIB).len(), 1);
        assert_eq!(b.candidates(t, 0, 0)[0].id, id);
        assert_eq!(b.candidates(t, 0, 0).len(), 1);
        // Model the quota with metadata only, without allocating 5 GiB.
        b.entries.clear();
        for n in 0..2560 {
            let mut item = e.clone();
            item.meta.image = 2 << 20;
            item.meta.cached_at = t + n;
            b.entries.push(item);
        }
        assert!(b.candidates(t + 3000, 90 * DAY, 5 * GIB).is_empty());
        b.entries[30].meta.image += 1;
        let c = b.candidates(t + 3000, 90 * DAY, 5 * GIB);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].meta.cached_at, t);
        Ok(())
    }
    #[test]
    fn eviction_keeps_votes_and_receipt_across_restart_and_refetch() -> Result<()> {
        let (mut a, mut b) = pair();
        let image = crate::picture::fixture(true);
        let raw = a.create("Eva", "popisek", &image, None)?;
        a.insert(raw.clone(), Origin::Local)?;
        let id = b.insert(raw.clone(), Origin::History)?.unwrap().details.id;
        for n in a.graph.snapshot() {
            b.graph.receive(&b.scope, (*n).clone())?;
        }
        let obsolete = b.entries[0].clone().detach(b.scope)?;
        let vote = b.toggle(id, "👍")?;
        b.react(&vote, b.public())?;
        assert!(b.replace_cached(obsolete).is_none());
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("test.dpapi");
        let heads = b.graph.heads();
        segments::commit(&path, &b.entries, b.graph.freeze(b.scope))?;
        let full = b.entries[0].bytes()?;
        let old = content::object(&path, &digest(&full), "ref");
        assert!(old.exists());
        assert_eq!(b.test_cleanup()?, [id]);
        segments::commit(&path, &b.entries, b.graph.freeze(b.scope))?;
        assert!(!old.exists());
        let (_, rows, graph) = load(&path, &b.scope)?;
        b.graph = graph;
        b.recent.clear();
        let p = b.install_records(rows)?.remove(0);
        assert!(p.details.missing_image && p.image.is_none() && p.body == "popisek");
        assert_eq!(p.details.counts[16], 1);
        assert_eq!(b.status(vec![]).confirmed, 1);
        assert!(b.has(&digest(&full)) && !b.stored(&digest(&full)));
        assert!(b.insert(raw.clone(), Origin::History)?.is_none());
        assert_eq!(b.usage().missing, 1);
        let p = b.insert(raw, Origin::Page)?.unwrap();
        assert_eq!(p.image.unwrap().as_ref(), &image);
        assert_eq!(p.details.counts[16], 1);
        assert_eq!(b.graph.heads(), heads);
        assert_eq!(b.entries[0].bytes()?, full);
        Ok(())
    }
}
