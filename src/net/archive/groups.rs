//! Verified author checkpoints. Reversible archives have a recovery hash.
//! A zero hash denotes self-contained Merkle witnesses (no sidecar).
#[path = "inclusion.rs"]
mod inclusion;
use super::*;
use std::sync::OnceLock;
pub(crate) const WIDTH: usize = 32;
pub(crate) const PAGE_SIZE: usize = 6;
const MAGIC: &[u8] = b"BitWave/author-groups/1\0";

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Plan {
    room: Hash,
    signer: Signer,
    first: u64,
    ids: [Hash; WIDTH],
}
impl Plan {
    fn root(&self) -> Hash {
        self.tree(0).0
    }
    fn verify(&self, cert: &Certificate) -> Result<()> {
        ensure!(cert.last == self.ids[WIDTH - 1] && cert.root == self.root());
        let body = self.payload()?;
        self.signer.1.verify(
            &body,
            &Signature::from_bytes(cert.device_sig.as_slice().try_into()?),
        )?;
        hybrid::verify(self.signer.0, &body, &cert.signature)
    }
    fn member(&self, node: &Node, i: usize) -> Result<()> {
        ensure!(
            i < WIDTH
                && node.header.room == self.room
                && node.signer() == self.signer
                && node.hybrid()
                && node.post_target().is_some()
                && Some(node.header.sequence) == self.first.checked_add(i as u64)
                && (i == 0 || node.header.previous == Some(self.ids[i - 1]))
                && node.id() == self.ids[i]
        );
        Ok(())
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Certificate {
    pub last: Hash,
    root: Hash,
    signature: Vec<u8>,
    device_sig: Vec<u8>,
}
struct Window {
    plan: Plan,
    positions: [usize; WIDTH],
    grouped: usize,
}
pub(in crate::net::archive) struct Verified {
    window: Arc<Window>,
    cert: Certificate,
    recovery: OnceLock<(PathBuf, Hash)>,
}
pub(in crate::net::archive) type Snapshot = Vec<Arc<Verified>>;
#[derive(Default)]
pub(crate) struct Book {
    pending: HashMap<Signer, Vec<(Hash, usize, bool)>>,
    windows: HashMap<Hash, Arc<Window>>,
    // Walk old groups in device sequence order to keep segment writes local.
    missing: BTreeMap<Signer, BTreeSet<(u64, Hash)>>,
    verified: BTreeMap<Hash, Arc<Verified>>,
}
impl Book {
    pub(super) fn observe(&mut self, id: Hash, node: &Node, pos: usize) {
        let signer = node.signer();
        if !node.hybrid() || node.post_target().is_none() {
            self.pending.remove(&signer);
            return;
        }
        let items = self.pending.entry(signer).or_default();
        items.push((id, pos, node.grouped()));
        if items.len() != WIDTH {
            return;
        }
        let plan = Plan {
            room: node.header.room,
            signer,
            first: node.header.sequence - (WIDTH - 1) as u64,
            ids: std::array::from_fn(|i| items[i].0),
        };
        let positions = std::array::from_fn(|i| items[i].1);
        let grouped = items.iter().filter(|x| x.2).count();
        items.clear();
        self.windows.insert(
            id,
            Arc::new(Window {
                plan,
                positions,
                grouped,
            }),
        );
        self.missing
            .entry(signer)
            .or_default()
            .insert((node.header.sequence, id));
    }
    pub(in crate::net::archive) fn permanent(&self) -> usize {
        self.verified
            .values()
            .filter(|v| v.window.grouped == WIDTH)
            .count()
    }
    pub fn len(&self) -> usize {
        self.verified.len()
    }
    pub fn waiting(&self) -> usize {
        self.windows.len() - self.len()
    }
    pub(in crate::net::archive) fn snapshot(&self) -> Snapshot {
        self.verified.values().cloned().collect()
    }
    pub fn get(&self, id: &Hash) -> Option<&Certificate> {
        self.verified.get(id).map(|v| &v.cert)
    }
    pub fn certificates(&self) -> impl Iterator<Item = &Certificate> {
        self.verified.values().map(|v| &v.cert)
    }
    fn record(&mut self, cert: Certificate, disk: Option<(&Path, &Stamp)>) -> Result<bool> {
        let id = cert.last;
        let window = self
            .windows
            .get(&id)
            .context("Chybí události skupiny.")?
            .clone();
        if let Some((_, stamp)) = disk {
            ensure!(stamp.plan == window.plan);
        }
        window.plan.verify(&cert)?;
        if self.verified.contains_key(&id) {
            return Ok(false);
        }
        let recovery = OnceLock::new();
        if let Some((dir, stamp)) = disk
            && stamp.hash != [0; 32]
        {
            let _ = recovery.set((dir.to_owned(), stamp.hash));
        }
        let set = self
            .missing
            .get_mut(&window.plan.signer)
            .context("Neznámá skupina.")?;
        ensure!(set.remove(&(window.plan.first + (WIDTH - 1) as u64, id)));
        if set.is_empty() {
            self.missing.remove(&window.plan.signer);
        }
        self.verified.insert(
            id,
            Arc::new(Verified {
                window,
                cert,
                recovery,
            }),
        );
        Ok(true)
    }
    pub(in crate::net::archive) fn restore(
        &mut self,
        dir: &Path,
        stamps: Vec<Stamp>,
    ) -> Result<()> {
        for s in stamps {
            self.record(s.cert.clone(), Some((dir, &s)))?;
        }
        Ok(())
    }
    pub(in crate::net::archive) fn import(&mut self, cert: Certificate) -> Result<()> {
        ensure!(self.record(cert, None)?);
        Ok(())
    }
}
impl Graph {
    pub fn request_groups(&self, offset: usize) -> Vec<Hash> {
        let available = self
            .groups
            .missing
            .iter()
            .filter(|((a, d), _)| !self.blocked(*a, *d));
        let n = available.clone().map(|(_, set)| set.len()).sum::<usize>();
        if n == 0 {
            return vec![];
        }
        available
            .flat_map(|(_, set)| set.iter())
            .cycle()
            .skip(offset % n)
            .take(n.min(PAGE_SIZE))
            .map(|(_, id)| *id)
            .collect()
    }
    pub fn accept_group(&mut self, cert: Certificate) -> Result<bool> {
        let (a, d) = self
            .groups
            .windows
            .get(&cert.last)
            .context("Neznámá skupina.")?
            .plan
            .signer;
        ensure!(!self.blocked(a, d));
        self.groups.record(cert, None)
    }
    pub(in crate::net::archive) fn certify(
        &mut self,
        key: &hybrid::Signer,
        device: &SecretKey,
        limit: usize,
    ) -> Result<usize> {
        let signer = (key.public(), device.public());
        if self.blocked(signer.0, signer.1) {
            return Ok(0);
        }
        let mut count = 0;
        while count < limit {
            let Some(&(_, last)) = self.groups.missing.get(&signer).and_then(|set| set.first())
            else {
                break;
            };
            let plan = &self.groups.windows[&last].plan;
            let body = plan.payload()?;
            let cert = Certificate {
                last,
                root: plan.root(),
                signature: key.sign(&body)?,
                device_sig: device.sign(&body).to_bytes().to_vec(),
            };
            ensure!(self.accept_group(cert)?);
            count += 1;
        }
        Ok(count)
    }
}

#[derive(Serialize, Deserialize)]
pub(in crate::net::archive) struct Stamp {
    plan: Plan,
    cert: Certificate,
    hash: Hash,
}
fn file(dir: &Path, hash: Hash) -> PathBuf {
    dir.join(format!("{}.ml32", B64.encode(hash)))
}
fn read(dir: &Path, hash: Hash) -> Result<Vec<u8>> {
    let path = file(dir, hash);
    ensure!(path.metadata()?.len() <= (WIDTH * hybrid::ML + 65536) as u64);
    let bytes = history::protect(&std::fs::read(path)?, false)?;
    ensure!(
        bytes.len() == WIDTH * hybrid::ML && digest(&bytes) == hash,
        "Poškozené podpisy skupiny."
    );
    Ok(bytes)
}
fn write(dir: &Path, hash: Hash, bytes: &[u8]) -> Result<()> {
    ensure!(bytes.len() == WIDTH * hybrid::ML && digest(bytes) == hash);
    segments::atomic(&file(dir, hash), &history::protect(bytes, true)?)?;
    ensure!(read(dir, hash)? == bytes);
    Ok(())
}
impl Stamp {
    pub fn ids(&self) -> &[Hash] {
        &self.plan.ids
    }
    pub fn intact(&self, dir: &Path) -> bool {
        self.hash == [0; 32] || read(dir, self.hash).is_ok()
    }
    pub fn recover(&self, dir: &Path, nodes: &HashMap<Hash, Node>) -> Result<()> {
        let mut bytes = Vec::new();
        for (i, id) in self.plan.ids.iter().enumerate() {
            let n = nodes.get(id).context("Chybí uzel skupiny.")?;
            self.plan.member(n, i)?;
            n.check(&self.plan.room)?;
            bytes.extend_from_slice(&n.author_sig[hybrid::PUBLIC_END..]);
        }
        write(dir, self.hash, &bytes)
    }
}
impl Verified {
    fn persist(&self, dir: &Path, proofs: &segments::Proofs) -> Result<Hash> {
        if let Some((base, hash)) = self.recovery.get()
            && base == dir
        {
            // Never replace a checkpoint if the recovery file was lost.
            read(dir, *hash)?;
            return Ok(*hash);
        }
        let plan = &self.window.plan;
        plan.verify(&self.cert)?;
        let mut bytes = Vec::with_capacity(WIDTH * hybrid::ML);
        for (i, id) in plan.ids.iter().enumerate() {
            let n = proofs.node(id)?;
            plan.member(&n, i)?;
            n.check(&plan.room)?;
            ensure!(
                n.author_sig[64..hybrid::PUBLIC_END] == self.cert.signature[64..hybrid::PUBLIC_END]
            );
            bytes.extend_from_slice(&n.author_sig[hybrid::PUBLIC_END..]);
        }
        let hash = digest(&bytes);
        write(dir, hash, &bytes)?;
        let _ = self.recovery.set((dir.to_owned(), hash));
        Ok(hash)
    }
}
pub(in crate::net::archive) fn layout(groups: &Snapshot, sections: usize) -> Vec<Snapshot> {
    let mut result = vec![Vec::new(); sections];
    for g in groups {
        let mut previous = None;
        for pos in g.window.positions {
            if previous != Some(pos / BLOCK) {
                result[pos / BLOCK].push(g.clone());
                previous = Some(pos / BLOCK);
            }
        }
    }
    result
}
pub(in crate::net::archive) fn pack(
    dir: &Path,
    groups: &Snapshot,
    section: usize,
    nodes: &mut [Node],
    proofs: &segments::Proofs,
) -> Result<Vec<u8>> {
    if groups.is_empty() {
        return Ok(vec![]);
    }
    let mut stamps = Vec::new();
    for g in groups {
        let hash = if g.window.grouped > 0 {
            [0; 32]
        } else {
            g.persist(dir, proofs)?
        };
        let index = u16::try_from(stamps.len())?;
        for (i, pos) in g.window.positions.iter().enumerate() {
            if pos / BLOCK != section {
                continue;
            }
            let n = &mut nodes[pos % BLOCK];
            g.window.plan.member(n, i)?;
            if hash == [0; 32]
                && (!n.grouped()
                    || n.author_sig
                        != g.window
                            .plan
                            .encode_member(&g.cert, &n.author_sig[..64], i)?)
            {
                // Mixed peers may retain another valid proof or the live signature.
                continue;
            }
            n.author_sig.truncate(64);
            n.author_sig.extend(index.to_le_bytes());
            n.author_sig.push(i as u8);
        }
        stamps.push(Stamp {
            plan: g.window.plan.clone(),
            cert: g.cert.clone(),
            hash,
        });
    }
    let mut data = MAGIC.to_vec();
    data.extend(postcard::to_allocvec(&stamps)?);
    Ok(data)
}
pub(in crate::net::archive) fn split(bytes: &[u8], room: Hash) -> Result<(Vec<Stamp>, &[u8])> {
    let Some(rest) = bytes.strip_prefix(MAGIC) else {
        return Ok((vec![], bytes));
    };
    let (stamps, rest) = postcard::take_from_bytes::<Vec<Stamp>>(rest)?;
    ensure!(!stamps.is_empty() && stamps.len() <= BLOCK);
    for s in &stamps {
        ensure!(s.plan.room == room);
        s.plan.verify(&s.cert)?;
    }
    Ok((stamps, rest))
}
pub(in crate::net::archive) fn expand(
    dir: &Path,
    stamps: &[Stamp],
    nodes: &mut [Node],
) -> Result<()> {
    let mut slots = vec![vec![]; stamps.len()];
    for (pos, n) in nodes.iter().enumerate() {
        if n.author_sig.len() != 67 {
            continue;
        }
        let i = u16::from_le_bytes(n.author_sig[64..66].try_into()?) as usize;
        ensure!(i < slots.len());
        slots[i].push((pos, n.author_sig[66] as usize));
    }
    for (s, list) in stamps.iter().zip(slots) {
        ensure!(list.len() <= WIDTH && (!list.is_empty() || s.hash == [0; 32]));
        let bytes = if s.hash == [0; 32] {
            vec![]
        } else {
            read(dir, s.hash)?
        };
        for (pos, i) in list {
            ensure!(i < WIDTH);
            let n = &mut nodes[pos];
            if s.hash == [0; 32] {
                n.author_sig = s.plan.encode_member(&s.cert, &n.author_sig[..64], i)?;
                s.plan.member(n, i)?;
                continue;
            }
            n.author_sig.truncate(64);
            n.author_sig
                .extend_from_slice(&s.cert.signature[64..hybrid::PUBLIC_END]);
            n.author_sig
                .extend_from_slice(&bytes[i * hybrid::ML..(i + 1) * hybrid::ML]);
            s.plan.member(n, i)?;
        }
    }
    Ok(())
}

impl Verified {
    pub(in crate::net::archive) fn incomplete(&self) -> bool {
        self.window.grouped < WIDTH
    }
    pub(in crate::net::archive) fn convert(&self, n: &mut Node, i: usize) -> Result<()> {
        self.window.plan.member(n, i)?;
        n.check(&self.window.plan.room)?;
        let original = n.id();
        n.author_sig = self
            .window
            .plan
            .encode_member(&self.cert, &n.author_sig[..64], i)?;
        n.check(&self.window.plan.room)?;
        ensure!(n.id() == original);
        Ok(())
    }
    pub(in crate::net::archive) fn positions(&self) -> &[usize; WIDTH] {
        &self.window.positions
    }
    pub(in crate::net::archive) fn eligible(&self, g: &Graph) -> bool {
        let (author, device) = self.window.plan.signer;
        self.window.grouped < WIDTH && !g.blocked(author, device)
    }
    pub(in crate::net::archive) fn recovery_hash(&self) -> Option<Hash> {
        self.recovery.get().map(|(_, h)| *h)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn room() -> Archive {
        Archive::new(&Ticket(rand::random(), Route::Dht))
    }
    fn bytes(g: &Graph) -> Result<Vec<u8>> {
        Ok(postcard::to_allocvec(&g.range(0, g.len())?)?)
    }
    #[test]
    fn exact_boundaries_and_signed_membership() -> Result<()> {
        let mut a = room();
        for i in 1..=64 {
            let raw = a.create("Eva", &format!("zpráva {i}"), &[], None)?;
            a.insert(raw, Origin::Local)?;
            assert_eq!(a.graph.groups.len(), i / WIDTH);
        }
        let u = a.usage();
        assert_eq!(u.groups, 2);
        assert_eq!(u.active_ml, 3 * hybrid::ML as u64);
        let mut b = Graph::default();
        for n in a.graph.range(0, a.graph.len())?.into_iter().rev() {
            b.receive(&a.scope, n)?;
        }
        assert_eq!(b.groups.waiting(), 2);
        let cert = a.graph.groups.certificates().next().unwrap().clone();
        for i in 0..5 {
            let mut c = cert.clone();
            match i {
                0 => c.last[0] ^= 1,
                1 => c.root[0] ^= 1,
                2 => c.signature[0] ^= 1,
                3 => c.signature[hybrid::PUBLIC_END] ^= 1,
                _ => c.device_sig[0] ^= 1,
            }
            assert!(b.accept_group(c).is_err());
        }
        let mut plan = b.groups.windows[&cert.last].plan.clone();
        plan.ids.swap(0, 1);
        assert!(plan.verify(&cert).is_err());
        plan.ids.swap(0, 1);
        plan.room[0] ^= 1;
        assert!(plan.verify(&cert).is_err());
        assert_eq!(b.groups.len(), 0);
        assert!(b.accept_group(cert.clone())?);
        assert!(!b.accept_group(cert)?);
        assert_eq!(b.groups.waiting(), 1);
        assert_eq!(bytes(&a.graph)?, bytes(&b)?);
        Ok(())
    }
    #[test]
    fn independent_order_revocation_and_fork() -> Result<()> {
        let mut a = room();
        let mut b = room();
        b.scope = a.scope;
        a.seed(64);
        b.seed(32);
        let mut replica = Graph::default();
        for n in a.graph.range(0, 65)?.into_iter().rev() {
            replica.receive(&a.scope, n)?;
        }
        for n in b.graph.range(0, 33)? {
            replica.receive(&a.scope, n)?;
        }
        assert_eq!(replica.groups.waiting(), 3);
        assert_eq!(replica.certify(&a.secret, &b.device, 10)?, 0);
        assert_eq!(a.compact_groups(1)?, 1);
        let cert = a.graph.groups.certificates().next().unwrap().clone();
        assert!(replica.accept_group(cert.clone())?);
        let key = a.device();
        replica.append(
            a.scope,
            &a.secret,
            &b.device,
            Event {
                action: Action::Revoke(key),
                target: key,
                revision: 0,
                payload: [0; 32],
            },
        )?;
        assert_eq!(replica.certify(&a.secret, &a.device, 1)?, 0);
        assert!(replica.accept_group(cert).is_err());
        assert_eq!(replica.certify(&b.secret, &b.device, 1)?, 1);
        let mut sibling = a.graph.range(1, 1)?.remove(0).header;
        sibling.event.payload[0] ^= 1;
        let fork = Node::signed(sibling, &a.secret, &a.device)?;
        assert!(a.graph.receive(&a.scope, fork).is_err());
        assert!(a.graph.blocked(a.secret.public(), a.device.public()));
        assert_eq!(a.compact_groups(1)?, 0);
        Ok(())
    }
    #[test]
    fn migrate_restart_corruption_and_recovery() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a.dpapi");
        let mut a = room();
        a.seed(33);
        let original = bytes(&a.graph)?;
        segments::commit(&path, &[], a.graph.freeze(a.scope))?;
        let before = path.metadata()?.len();
        a.graph = load(&path, &a.scope)?.2;
        assert_eq!(a.graph.groups.len(), 0);
        assert_eq!(a.compact_groups(1)?, 1);
        // A failed sidecar write must leave the preceding generation readable.
        let dg = path.with_extension("dag");
        std::fs::write(&dg, b"unavailable")?;
        assert!(segments::commit(&path, &[], a.graph.freeze(a.scope)).is_err());
        assert_eq!(bytes(&load(&path, &a.scope)?.2)?, original);
        std::fs::remove_file(&dg)?;
        segments::commit(&path, &[], a.graph.freeze(a.scope))?;
        assert!(path.metadata()?.len() * 3 < before);
        let g = load(&path, &a.scope)?.2;
        assert_eq!(g.groups.len(), 1);
        assert_eq!(bytes(&g)?, original);
        let f = std::fs::read_dir(&dg)?.next().unwrap()?.path();
        std::fs::write(&f, b"broken")?;
        assert!(load(&path, &a.scope).is_err());
        let mut r = segments::repair::Repair::plan(&path, a.scope)?;
        assert_eq!(r.remaining(), WIDTH);
        while r.remaining() > 0 {
            let ids = r.request();
            let nodes = ids
                .iter()
                .map(|id| a.graph.proofs().node(id).map(|n| (*n).clone()))
                .collect::<Result<Vec<_>>>()?;
            r.accept(&ids, nodes)?;
        }
        for _ in 0..500 {
            if let Some((_, restored)) = r.poll()? {
                assert_eq!(bytes(&restored)?, original);
                assert_eq!(restored.groups.len(), 1);
                segments::forget(&path)?;
                assert!(!dg.exists());
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        bail!("Obnova nedokončena.")
    }
    #[test]
    fn interleaved_authors_different_journal_positions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("joined.dpapi");
        let mut a = room();
        let mut b = room();
        b.scope = a.scope;
        a.seed(32);
        b.seed(32);
        let mut replica = Graph::default();
        for (x, y) in a.graph.range(0, 33)?.into_iter().zip(b.graph.range(0, 33)?) {
            replica.receive(&a.scope, y)?;
            replica.receive(&a.scope, x)?;
        }
        let old = bytes(&replica)?;
        for source in [&mut a, &mut b] {
            assert_eq!(source.compact_groups(1)?, 1);
            let cert = source.graph.groups.certificates().next().unwrap();
            assert!(replica.accept_group(cert.clone())?);
        }
        segments::commit(&path, &[], replica.freeze(a.scope))?;
        let restored = load(&path, &a.scope)?.2;
        assert_eq!(restored.groups.len(), 2);
        assert_eq!(bytes(&restored)?, old);
        Ok(())
    }
    #[test]
    fn group_spanning_sealed_segment_and_tail() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("x.dpapi");
        let mut a = room();
        a.seed(BLOCK);
        let prefix = a.graph.prefix(a.graph.len());
        let end = a.graph.heads();
        segments::commit(&path, &[], a.graph.freeze(a.scope))?;
        a.graph = load(&path, &a.scope)?.2;
        assert_eq!(a.compact_groups(BLOCK)?, BLOCK / WIDTH);
        segments::commit(&path, &[], a.graph.freeze(a.scope))?;
        let g = load(&path, &a.scope)?.2;
        assert_eq!(g.groups.len(), BLOCK / WIDTH);
        assert_eq!(g.prefix(g.len()), prefix);
        assert_eq!(g.heads(), end);
        assert_eq!(bytes(&g)?, bytes(&a.graph)?);
        let original = g.range(0, BLOCK)?;
        assert_eq!(
            segments::prune::run(&path, a.scope, &a.secret)?,
            BLOCK / WIDTH
        );
        let migrated = load(&path, &a.scope)?.2;
        assert_eq!(migrated.prefix(migrated.len()), prefix);
        assert_eq!(migrated.heads(), end);
        assert_eq!(migrated.groups.permanent(), BLOCK / WIDTH);
        assert_eq!(storage::Footprint::read(&path)?.recovery, 0);
        let file = std::fs::read_dir(path.with_extension("dag"))?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|s| s == "seg"))
            .unwrap();
        std::fs::write(file, b"torn")?;
        let mut r = segments::repair::Repair::plan(&path, a.scope)?;
        for page in original.chunks(PAGE) {
            r.accept(&r.request(), page.to_vec())?;
        }
        for _ in 0..1000 {
            if let Some((_, g)) = r.poll()? {
                assert_eq!(g.groups.permanent(), BLOCK / WIDTH);
                assert_eq!(g.heads(), end);
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        bail!("timeout")
    }
}
