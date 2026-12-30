//! Payloads are independent DPAPI objects. A checkpoint references ordered
//! pages of metadata, never concatenated image bytes.
use super::*;
use std::collections::HashSet;
const ROWS: usize = 256;
// V2 rows carry two additional hashes and an optional evicted-object ID.
// Leave space under the 64 KiB authenticated index page limit.
const ROWS_V2: usize = 224;
pub(crate) const PAGE: usize = 24;
pub(crate) const PAGE_BYTES: usize = 4 * 1024 * 1024;
pub(crate) type Cursor = (u64, Hash);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    /// An exact local navigation target, never a request to another peer.
    At(Cursor),
    Older(Cursor),
    Newer(Cursor),
    Latest,
}
/// One bounded, local-only batch. The query stays in the UI.
pub(crate) struct Scan {
    pub before: Option<Cursor>,
    pub reply: std::sync::mpsc::Sender<Result<Page, String>>,
}
impl Scan {
    pub fn direction(&self) -> Direction {
        self.before.map_or(Direction::Latest, Direction::Older)
    }
    pub fn complete(self, result: Result<Page>) {
        let _ = self.reply.send(
            result
                .map(|mut p| {
                    for post in &mut p.posts {
                        post.image = None;
                    }
                    p
                })
                .map_err(|e| format!("Část historie se nepodařilo ověřit. {e}")),
        );
        crate::wake_background();
    }
}

pub(crate) struct Page {
    pub direction: Direction,
    pub posts: Vec<Post>,
    pub older: bool,
    pub newer: bool,
}
pub(super) enum Body {
    Memory(Frame),
    Disk(DiskBody),
}
#[derive(Clone)]
pub(super) struct DiskBody {
    path: PathBuf,
    proofs: segments::Proofs,
    linked: bool,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Meta {
    pub payload: Hash,
    pub node: Option<Hash>,
    #[serde(skip)]
    pub votes: Arc<[Hash]>,
    pub image: u32,
    pub cached_at: u64,
    pub missing: bool,
    pub evicted: Option<Hash>,
}
impl Meta {
    pub fn from_bundle(b: &Bundle<'_>) -> Result<Self> {
        let doc = &b.doc;
        let mut votes = Vec::new();
        for vote in b.votes.values() {
            if let Some(node) = vote.proof()? {
                votes.push(node.id());
            }
        }
        Ok(Self {
            votes: votes.into(),
            payload: doc.payload,
            node: doc.proof.as_ref().map(dag::Node::id),
            image: doc.message.image.len() as u32,
            cached_at: now(),
            missing: doc.missing_image(),
            evicted: None,
        })
    }
    pub fn detachable(&self) -> bool {
        self.node.is_some() && self.image > 0
    }
}
const INDEX: &[u8] = b"BitWave/rows/2\0";
const INDEX3: &[u8] = b"BitWave/rows/3\0";
const REFS: &[u8] = b"BitWave/proofs/1\0";

// The same encoding is used in encrypted backups and local .ref files.
// Link only byte-identical proofs; an ID alone doesn't bind ML-DSA randomness.
pub(super) fn compact(bytes: &[u8], proofs: &segments::Proofs) -> Result<Option<Vec<u8>>> {
    let (doc, mut votes) = if let Some(data) = bytes.strip_prefix(BUNDLE) {
        let (pair, tail) = postcard::take_from_bytes::<(&[u8], Vec<Vote>)>(data)?;
        ensure!(tail.is_empty() && pair.1.len() <= reactions::LIMIT);
        pair
    } else {
        (bytes, vec![])
    };
    let (link, body) = if let Some(data) = doc.strip_prefix(V4) {
        let (node, rest) = postcard::take_from_bytes::<dag::Node>(data)?;
        (Some(node.id()), rest)
    } else {
        (None, doc)
    };
    let mut changed = link.is_some();
    for vote in &mut votes {
        if let Some(n) = vote.proof()? {
            vote.signature = n.id().to_vec();
            changed = true;
        }
    }
    if !changed {
        return Ok(None);
    }
    let data = [REFS, &postcard::to_allocvec(&(link, body, votes))?].concat();
    if expand(&data, proofs)? != bytes {
        return Ok(None);
    }
    Ok(Some(data))
}
pub(super) fn expand(data: &[u8], proofs: &segments::Proofs) -> Result<Vec<u8>> {
    let data = data
        .strip_prefix(REFS)
        .context("Chybí odkazy na podpisy.")?;
    let ((link, body, mut votes), tail) =
        postcard::take_from_bytes::<(Option<Hash>, &[u8], Vec<Vote>)>(data)?;
    ensure!(tail.is_empty() && votes.len() <= reactions::LIMIT && body.len() <= MAX);
    let doc = if let Some(id) = link {
        let node = proofs.node(&id)?;
        [V4, &postcard::to_allocvec(node.as_ref())?, body].concat()
    } else {
        body.to_vec()
    };
    if votes.is_empty() {
        return Ok(doc);
    }
    for v in &mut votes {
        if v.signature.len() == 32 {
            let node = proofs.node(&v.signature.as_slice().try_into()?)?;
            v.set_proof(&node)?;
        }
    }
    let bytes = [BUNDLE, &postcard::to_allocvec(&(doc, votes))?].concat();
    ensure!(bytes.len() <= MAX);
    Ok(bytes)
}
// Rebind documents and votes to the verified compact nodes in the new
// generation. Preserve the signed message, attachment and revision verbatim.
pub(super) fn rebind(bytes: &[u8], proofs: &segments::Proofs) -> Result<Frame> {
    let (doc, mut votes) = if let Some(data) = bytes.strip_prefix(BUNDLE) {
        let (pair, tail) = postcard::take_from_bytes::<(&[u8], Vec<Vote>)>(data)?;
        ensure!(tail.is_empty() && pair.1.len() <= reactions::LIMIT);
        pair
    } else {
        (bytes, vec![])
    };
    let replacement = |n: &dag::Node| -> Result<Option<Arc<dag::Node>>> {
        if !proofs.contains(&n.id(), usize::MAX) {
            return Ok(None);
        }
        let next = proofs.node(&n.id())?;
        ensure!(next.id() == n.id());
        Ok(next.grouped().then_some(next))
    };
    let mut body = doc.to_vec();
    if let Some(data) = doc.strip_prefix(V4) {
        let (node, rest) = postcard::take_from_bytes::<dag::Node>(data)?;
        if let Some(next) = replacement(&node)? {
            body = [V4, &postcard::to_allocvec(next.as_ref())?, rest].concat();
        }
    }
    for vote in &mut votes {
        if let Some(old) = vote.proof()?
            && let Some(n) = replacement(&old)?
        {
            vote.set_proof(&n)?;
        }
    }
    if !votes.is_empty() {
        body = [BUNDLE, &postcard::to_allocvec(&(body, votes))?].concat();
    }
    ensure!(body.len() <= MAX);
    Ok(Arc::new(body))
}
impl Body {
    pub fn new(bytes: Frame) -> Arc<Mutex<Self>> {
        Arc::new(Mutex::new(Self::Memory(bytes)))
    }
}
#[derive(Serialize, Deserialize)]
struct Row {
    author: EndpointId,
    document: Hash,
    id: Hash,
    stamp: u64,
    hash: Hash,
    mine: bool,
    deleted: bool,
    size: u32,
}
pub(super) fn object(path: &Path, id: &Hash, ext: &str) -> PathBuf {
    path.with_extension("posts")
        .join(format!("{}.{ext}", B64.encode(id)))
}
fn checked(file: &Path, hash: &Hash, max: usize) -> Result<Vec<u8>> {
    ensure!(file.metadata()?.len() <= max as u64 + 65536);
    let bytes = hybrid::unpack(history::protect(&std::fs::read(file)?, false)?, max)?;
    ensure!(
        bytes.len() <= max && digest(&bytes) == *hash,
        "Nesouhlasí otisk uložené zprávy."
    );
    Ok(bytes)
}
impl Entry {
    pub(super) fn disk_path(&self) -> Result<PathBuf> {
        match &*self.raw.lock().unwrap() {
            Body::Disk(file) => Ok(file.path.clone()),
            Body::Memory(_) => bail!("Záznam ještě není na disku."),
        }
    }
    pub fn cursor(&self) -> Cursor {
        (self.stamp, self.id)
    }
    fn read_disk(&self, file: &DiskBody) -> Result<Frame> {
        let bytes = if file.linked {
            ensure!(file.path.metadata()?.len() <= MAX as u64 + 65536);
            let data = hybrid::unpack(history::protect(&std::fs::read(&file.path)?, false)?, MAX)?;
            let bytes = if data.starts_with(REFS) {
                expand(&data, &file.proofs)?
            } else {
                let ((prefix, suffix), rest) = postcard::take_from_bytes::<(&[u8], &[u8])>(&data)?;
                ensure!(rest.is_empty());
                let node = file
                    .proofs
                    .node(&self.meta.node.context("Chybí odkaz na podpis.")?)?;
                let proof = postcard::to_allocvec(node.as_ref())?;
                [prefix, &proof, suffix].concat()
            };
            ensure!(
                digest(&bytes) == self.hash,
                "Nesouhlasí otisk zprávy s podpisem z grafu."
            );
            bytes
        } else {
            checked(&file.path, &self.hash, MAX)?
        };
        ensure!(bytes.len() == self.size);
        Ok(Arc::new(bytes))
    }
    pub fn bytes(&self) -> Result<Frame> {
        let file = match &*self.raw.lock().unwrap() {
            Body::Memory(f) => return Ok(f.clone()),
            Body::Disk(file) => file.clone(),
        };
        self.read_disk(&file)
    }
    pub(super) fn persist(
        &self,
        path: &Path,
        proofs: &segments::Proofs,
        limit: usize,
    ) -> Result<(PathBuf, bool)> {
        // A body may arrive before its DAG page. Keep a self-contained copy
        // until a checkpoint can reference the exact signed node.
        let mut linked = (self.meta.node.is_some() || !self.meta.votes.is_empty())
            && self
                .meta
                .node
                .iter()
                .chain(self.meta.votes.iter())
                .all(|id| proofs.contains(id, limit));
        let mut file = object(path, &self.hash, if linked { "ref" } else { "body" });
        if let Body::Disk(p) = &*self.raw.lock().unwrap()
            && p.path == file
        {
            return Ok((file, p.linked));
        }
        let bytes = self.bytes()?;
        ensure!(digest(&bytes) == self.hash && self.size <= MAX);
        let packed = if linked {
            if let Some(compact) = compact(&bytes, proofs)? {
                hybrid::pack(&compact)?
            } else {
                linked = false;
                file.set_extension("body");
                hybrid::pack(&bytes)?
            }
        } else {
            hybrid::pack(&bytes)?
        };
        segments::atomic(&file, &history::protect(&packed, true)?)?;
        let disk = DiskBody {
            path: file.clone(),
            proofs: proofs.clone(),
            linked,
        };
        self.read_disk(&disk)?;
        *self.raw.lock().unwrap() = Body::Disk(disk);
        Ok((file, linked))
    }
    pub fn post(&self, scope: &Hash, me: EndpointId, legacy: Option<EndpointId>) -> Result<Post> {
        let bytes = self.bytes()?;
        self.post_from(scope, me, legacy, &bytes)
    }
    pub(super) fn post_from(
        &self,
        scope: &Hash,
        me: EndpointId,
        legacy: Option<EndpointId>,
        bytes: &[u8],
    ) -> Result<Post> {
        let b = Bundle::parse(scope, bytes)?;
        let m = &b.doc.message;
        ensure!(
            b.doc.id == self.id
                && m.author == self.author
                && m.stamp == self.stamp
                && b.doc.revision.deleted == self.deleted
                && digest(b.raw) == self.document
        );
        let details = b.details(me, legacy);
        Ok(Post {
            mine: details.editable || (b.doc.legacy && self.mine),
            details,
            key: *m.author.as_bytes(),
            stamp: m.stamp,
            name: m.name.to_owned(),
            body: b
                .doc
                .file()
                .map_or(m.text, |(_, caption)| caption)
                .to_owned(),
            historical: true,
            image: (!m.image.is_empty()).then(|| Arc::new(m.image.to_vec())),
        })
    }
}
#[derive(Default)]
pub(super) struct Files(Option<HashSet<PathBuf>>);
impl Files {
    pub(in crate::net::archive) fn list(path: &Path) -> Result<HashSet<PathBuf>> {
        let dir = path.with_extension("posts");
        let mut files = HashSet::new();
        if dir.try_exists()? {
            for entry in std::fs::read_dir(dir)? {
                let entry = entry?;
                let p = entry.path();
                if entry.file_type()?.is_file()
                    && matches!(
                        p.extension().and_then(|v| v.to_str()),
                        Some("body" | "ref" | "list")
                    )
                    && p.file_stem()
                        .and_then(|v| v.to_str())
                        .is_some_and(|s| s.len() == 43 && B64.decode(s).is_ok())
                {
                    files.insert(p);
                }
            }
        }
        Ok(files)
    }
    pub fn retire(&mut self, path: &Path, live: HashSet<PathBuf>) -> Result<()> {
        let old = match self.0.take() {
            Some(files) => files,
            None => Self::list(path)?,
        };
        for file in old.difference(&live) {
            if file.try_exists()? {
                std::fs::remove_file(file)?;
            }
        }
        self.0 = Some(live);
        Ok(())
    }
}
pub(super) fn forget(path: &Path) -> Result<()> {
    Files::default().retire(path, HashSet::new())?;
    let dir = path.with_extension("posts");
    if dir.try_exists()? {
        std::fs::remove_dir(dir)?;
    }
    Ok(())
}
pub(super) fn store(
    path: &Path,
    room: Hash,
    entries: &[Entry],
    proofs: &segments::Proofs,
    limit: usize,
) -> Result<(Vec<Hash>, HashSet<PathBuf>)> {
    let mut pages = vec![];
    let mut live = HashSet::new();
    let mut remaining = entries;
    while !remaining.is_empty() {
        // Bound index pages even when every post has 32 reactions.
        let mut budget = 0;
        let n = remaining
            .iter()
            .take(ROWS_V2)
            .take_while(|e| {
                budget += 280 + 32 * e.meta.votes.len();
                budget <= 65000
            })
            .count();
        ensure!(n > 0);
        let (group, rest) = remaining.split_at(n);
        remaining = rest;
        let mut rows = Vec::with_capacity(group.len());
        for e in group {
            let (file, linked) = e.persist(path, proofs, limit)?;
            live.insert(file);
            rows.push((
                Row {
                    author: e.author,
                    document: e.document,
                    id: e.id,
                    stamp: e.stamp,
                    hash: e.hash,
                    mine: e.mine,
                    deleted: e.deleted,
                    size: e.size.try_into()?,
                },
                &e.meta,
                linked,
                e.meta.votes.as_ref(),
            ));
        }
        let bytes = [INDEX3, &postcard::to_allocvec(&(room, rows))?].concat();
        ensure!(bytes.len() <= 65536);
        let hash = digest(&bytes);
        let file = object(path, &hash, "list");
        if !file.try_exists()? {
            segments::atomic(&file, &history::protect(&bytes, true)?)?;
            checked(&file, &hash, 65536)?;
        }
        live.insert(file);
        pages.push(hash);
    }
    Ok((pages, live))
}
pub(super) fn open(
    path: &Path,
    scope: &Hash,
    pages: segments::Records<'_>,
    proofs: segments::Proofs,
) -> Result<Snapshot> {
    let mut entries: Snapshot = vec![];
    let mut seen = HashSet::new();
    for (_, h) in pages {
        let hash: Hash = h.try_into()?;
        let bytes = checked(&object(path, &hash, "list"), &hash, 65536)?;
        let ((room, rows), tail) = if let Some(data) = bytes.strip_prefix(INDEX3) {
            let ((room, rows), tail) =
                postcard::take_from_bytes::<(Hash, Vec<(Row, Meta, bool, Vec<Hash>)>)>(data)?;
            let mut mapped = Vec::new();
            for (r, mut meta, linked, votes) in rows {
                ensure!(votes.len() <= reactions::LIMIT);
                meta.votes = votes.into();
                mapped.push((r, meta, linked));
            }
            ((room, mapped), tail)
        } else if let Some(data) = bytes.strip_prefix(INDEX) {
            postcard::take_from_bytes::<(Hash, Vec<(Row, Meta, bool)>)>(data)?
        } else {
            let ((room, rows), tail) = postcard::take_from_bytes::<(Hash, Vec<Row>)>(&bytes)?;
            (
                (
                    room,
                    rows.into_iter()
                        .map(|r| {
                            let meta = Meta {
                                payload: r.document,
                                node: None,
                                votes: Default::default(),
                                image: 0,
                                cached_at: 0,
                                missing: false,
                                evicted: None,
                            };
                            (r, meta, false)
                        })
                        .collect(),
                ),
                tail,
            )
        };
        ensure!(tail.is_empty() && room == *scope && rows.len() <= ROWS);
        for (r, meta, linked) in rows {
            ensure!(r.size as usize <= MAX && seen.insert(r.id));
            ensure!(entries.last().is_none_or(|e| e.cursor() < (r.stamp, r.id)));
            let file = object(path, &r.hash, if linked { "ref" } else { "body" });
            entries.push(Entry {
                deleted: r.deleted,
                author: r.author,
                document: r.document,
                meta,
                id: r.id,
                stamp: r.stamp,
                hash: r.hash,
                mine: r.mine,
                size: r.size as usize,
                raw: Arc::new(Mutex::new(Body::Disk(DiskBody {
                    path: file,
                    proofs: proofs.clone(),
                    linked,
                }))),
            });
        }
    }
    Ok(entries)
}

pub(crate) struct Selection {
    room: Hash,
    me: EndpointId,
    legacy: Option<EndpointId>,
    rows: Snapshot,
    dir: Direction,
    older: bool,
    newer: bool,
}
impl Selection {
    pub fn read(self) -> Result<Page> {
        if let Direction::At(c) = self.dir {
            ensure!(
                self.rows.iter().any(|e| e.cursor() == c),
                "Zpráva už není v místní historii."
            );
        }
        let posts = self
            .rows
            .iter()
            .map(|e| e.post(&self.room, self.me, self.legacy))
            .collect::<Result<Vec<_>>>()?;
        Ok(Page {
            direction: self.dir,
            posts,
            older: self.older,
            newer: self.newer,
        })
    }
    pub fn ids(&self) -> Vec<Hash> {
        self.rows.iter().rev().map(|e| e.hash).collect()
    }
    pub fn offers(&self) -> Vec<(Cursor, Hash, u32)> {
        self.rows
            .iter()
            .rev()
            .map(|e| (e.cursor(), e.hash, e.size as u32))
            .collect()
    }
    pub fn more(&self) -> bool {
        if matches!(self.dir, Direction::Newer(_)) {
            self.newer
        } else {
            self.older
        }
    }
}
impl Archive {
    pub fn attachment(&self, id: Hash,board:&custom::Board) -> Option<(Cursor, Hash, u32)> {
        let e = self
            .entries
            .iter()
            .find(|e| e.id == id && e.meta.detachable() && !board.hidden(*e.author.as_bytes(),id))?;
        Some((e.cursor(), e.hash, e.size as u32))
    }
    pub fn visible_post(&self,author:Hash,id:Hash)->Option<Post>{
        self.entries.iter().find(|e|e.id==id && *e.author.as_bytes()==author)?
            .post(&self.scope,self.secret.public(),self.legacy.as_ref().map(hybrid::Signer::public)).ok()
    }
    pub fn missing_at(&self, id: Hash) -> Option<Cursor> {
        self.entries
            .iter()
            .find(|e| e.id == id && e.meta.missing)
            .map(Entry::cursor)
    }
    pub fn select(&self, dir: Direction) -> Selection {
        self.select_visible(dir,&custom::Board::default())
    }
    pub fn select_visible(&self,dir:Direction,board:&custom::Board)->Selection{
        let hidden=board.active(now()).filter_map(|o|match o.action{
            custom::moderation::Action::Hide(id)=>Some((o.target,id)),_=>None
        }).collect::<std::collections::BTreeSet<_>>();
        let visible=|e:&Entry|!hidden.contains(&(*e.author.as_bytes(),e.id));
        let len = self.entries.len();
        let around = matches!(dir, Direction::At(_));
        let pivot = match dir {
            Direction::Latest => len,
            Direction::At(c) => self.entries.partition_point(|e| e.cursor() < c),
            Direction::Older(c) => self.entries.partition_point(|e| e.cursor() < c),
            Direction::Newer(c) => self.entries.partition_point(|e| e.cursor() <= c),
        };
        let (mut lo, mut hi, mut bytes) = (pivot, pivot, 0);
        let mut count=0;
        while count < PAGE {
            // Start with the target, then alternate sides within the normal byte budget.
            let forward = matches!(dir, Direction::Newer(_))
                || around && hi < len && (lo == 0 || hi - pivot <= pivot - lo);
            let i = if forward {
                hi
            } else if lo > 0 {
                lo - 1
            } else {
                break;
            };
            let Some(e) = self.entries.get(i) else {
                break;
            };
            if visible(e){
                if bytes + e.size > PAGE_BYTES && count>0 {break;}
                bytes+=e.size;
                count+=1;
            }
            if forward {
                hi += 1;
            } else {
                lo -= 1;
            }
        }
        Selection {
            room: self.scope,
            me: self.secret.public(),
            legacy: self.legacy.as_ref().map(hybrid::Signer::public),
            rows: self.entries[lo..hi].iter().filter(|e|visible(e)).cloned().collect(),
            dir,
            older: lo > 0,
            newer: hi < len,
        }
    }
    pub(super) fn install_records(&mut self, entries: Snapshot) -> Result<Vec<Post>> {
        self.entries = entries;
        self.entries
            .retain(|e| e.deleted || self.graph.deleted(e.author, e.id).is_none());
        Ok(self.select(Direction::Latest).read()?.posts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn large_history_lazy_pages_cold_edits_and_cleanup() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("chat.dpapi");
        let ticket = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&ticket);
        let (events, _rx) = stdq::sync_channel(32);
        a.writer = Some(Writer::new(file.clone(), events)?);
        let mut picture = crate::picture::fixture(false);
        picture.resize(2_200_000, 0);
        for n in 0..305 {
            let raw = a.create(
                "Eva",
                &format!("příspěvek {n}"),
                if n % 39 == 0 { &picture } else { &[] },
                None,
            )?;
            a.insert(raw, Origin::Local)?;
        }
        assert!(a.entries.iter().map(|e| e.size).sum::<usize>() > BUDGET);
        let expected = a.entries.iter().map(|e| e.id).collect::<Vec<_>>();
        drop(a.writer.take());
        let mut files = Files::default();
        segments::write_checkpoint(
            &file,
            &a.entries,
            a.graph.freeze(a.scope),
            &mut files,
            &a.secret,
        )?;
        assert!(
            a.entries
                .iter()
                .all(|e| matches!(*e.raw.lock().unwrap(), Body::Disk(_)))
        );
        let (_, entries, graph) = load(&file, &a.scope)?;
        let mut b = Archive::new(&ticket);
        b.secret = a.secret.clone();
        b.device = a.device.clone();
        b.graph = graph;
        let initial = b.install_records(entries)?;
        assert!(initial.len() <= PAGE);
        let mut dir = Direction::Latest;
        let mut seen = vec![];
        loop {
            let pg = b.select(dir).read()?;
            assert!(!pg.posts.is_empty() && pg.posts.len() <= PAGE);
            assert!(
                pg.posts
                    .iter()
                    .filter_map(|p| p.image.as_ref())
                    .map(|b| b.len())
                    .sum::<usize>()
                    <= PAGE_BYTES
            );
            let first = pg.posts.first().unwrap();
            dir = Direction::Older((first.stamp, first.details.id));
            seen.extend(pg.posts.iter().rev().map(|p| p.details.id));
            if !pg.older {
                break;
            }
        }
        seen.reverse();
        assert_eq!(seen, expected);
        let first = b.entries[0].cursor();
        assert_eq!(
            b.select(Direction::Newer(first)).read()?.posts[0]
                .details
                .id,
            expected[1]
        );
        let old = object(&file, &b.entries[0].hash, "ref");
        let (events, _rx) = stdq::sync_channel(32);
        b.writer = Some(Writer::new(file.clone(), events)?);
        let edit = b.revise(first.1, Some("po restartu"))?;
        b.insert(edit, Origin::Local)?;
        let gone = b.revise(first.1, None)?;
        b.insert(gone, Origin::Local)?;
        drop(b.writer.take());
        segments::write_checkpoint(
            &file,
            &b.entries,
            b.graph.freeze(b.scope),
            &mut files,
            &b.secret,
        )?;
        assert!(!old.exists());
        let (_, entries, _) = load(&file, &b.scope)?;
        assert!(
            entries[0]
                .post(&b.scope, b.secret.public(), None)?
                .details
                .deleted
        );
        let corrupt = object(&file, &entries[1].hash, "ref");
        std::fs::write(&corrupt, b"invalid")?;
        let (_, entries, _) = load(&file, &b.scope)?;
        assert!(
            b.install_records(entries).is_ok(),
            "unseen bodies must not be loaded on open"
        );
        assert!(b.select(Direction::Newer(first)).read().is_err());
        segments::forget(&file)?;
        assert!(!file.with_extension("posts").exists());
        Ok(())
    }
}
