//! Room-local signed Merkle DAG. Nodes contain commitments, never message bodies.
//! Dependencies are resolved before a node may advance a device counter or a head.
use super::*;
#[path = "groups.rs"]
pub(crate) mod groups;
use std::collections::{BTreeSet, HashMap};
const DOMAIN: &[u8] = b"WaveRoom/DAG/1\0";
// An admission budget only for unresolved, untrusted dependencies.
const MAX_PENDING: usize = 16384;
pub(crate) const BLOCK: usize = 4096;
use super::segments::{Frozen, Journal, State};
pub(crate) const MAX_HEADS: usize = 128;
pub(crate) const PAGE: usize = 9;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum Action {
    Device,
    Message,
    Reply(Hash),
    Edit,
    Delete,
    Reactions,
    Revoke(Hash),
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Event {
    pub action: Action,
    pub target: Hash,
    pub revision: u64,
    pub payload: Hash,
}
#[derive(Clone, Serialize, Deserialize)]
struct Header {
    room: Hash,
    author: EndpointId,
    device: EndpointId,
    sequence: u64,
    previous: Option<Hash>,
    parents: Vec<Hash>,
    event: Event,
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Node {
    header: Header,
    author_sig: Vec<u8>,
    device_sig: Vec<u8>,
}
// An old node cannot be rewritten without invalidating every descendant.
// Transfer its exact ID under a separate hybrid signature by the archivist.
// Live DAG records always have their own hybrid signature.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Batch {
    nodes: Vec<Node>,
    witness: Vec<u8>,
    certificates: Vec<Vec<u8>>,
}
impl Batch {
    fn payload(room: Hash, nodes: &[Node]) -> Result<Vec<u8>> {
        let ids = nodes
            .iter()
            .filter(|n| !n.hybrid())
            .map(Node::id)
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return Ok(vec![]);
        }
        Ok(postcard::to_allocvec(&(
            b"BitWave/archive-dag/1",
            room,
            ids,
        ))?)
    }
    pub(super) fn new(signer: &hybrid::Signer, room: Hash, nodes: Vec<Node>) -> Result<Self> {
        ensure!(!nodes.is_empty() && nodes.len() <= PAGE);
        let data = Self::payload(room, &nodes)?;
        let witness = if data.is_empty() {
            vec![]
        } else {
            signer.sign(&data)?
        };
        let mut nodes = nodes;
        let certificates = Node::dictionary(&mut nodes)?;
        Ok(Self {
            nodes,
            witness,
            certificates,
        })
    }
    pub(crate) fn preverify(&self, room: Hash) -> Result<()> {
        ensure!(!self.nodes.is_empty() && self.nodes.len() <= PAGE);
        let mut nodes = self.nodes.clone();
        Node::undict(&mut nodes, &self.certificates)?;
        for n in &nodes {
            ensure!(n.header.room == room && n.header.parents.len() <= 10);
            n.check_author(false)?;
        }
        Ok(())
    }
    pub(crate) fn needs_trust(&self, graph: &Graph, from: Hash) -> bool {
        self.nodes.iter().any(|n| {
            n.author_sig.len() == 64 && n.header.author.as_bytes() != &from && !graph.known(&n.id())
        })
    }
    pub(crate) fn open(mut self, room: Hash, from: Hash) -> Result<Vec<Node>> {
        ensure!(!self.nodes.is_empty() && self.nodes.len() <= PAGE);
        Node::undict(&mut self.nodes, &self.certificates)?;
        let data = Self::payload(room, &self.nodes)?;
        if data.is_empty() {
            ensure!(self.witness.is_empty())
        } else {
            hybrid::verify(EndpointId::from_bytes(&from)?, &data, &self.witness)?;
        }
        Ok(self.nodes)
    }
}
type Signer = (EndpointId, EndpointId);
impl Node {
    // A backup chunk is self-contained. Only a previously included key
    // for the same author can be referenced. Signatures stay byte-exact.
    pub(super) fn backup_keys(nodes: &mut [Self], restore: bool) -> Result<()> {
        let start = hybrid::PUBLIC_END - hybrid::PK;
        let mut keys = BTreeMap::<EndpointId, Vec<u8>>::new();
        for n in nodes {
            if n.dictionary_ref() {
                continue;
            }
            let sig = &mut n.author_sig;
            if sig.len() == 64 {
                continue;
            }
            if restore && sig.len() == hybrid::LEN - hybrid::PK {
                let key = keys
                    .get(&n.header.author)
                    .context("Chybí klíč autora v záloze.")?;
                sig.splice(start..start, key.iter().copied());
            } else {
                ensure!(sig.len() == hybrid::LEN);
                let pk = &sig[start..hybrid::PUBLIC_END];
                if let Some(key) = keys.get(&n.header.author) {
                    ensure!(key == pk);
                    if !restore {
                        sig.drain(start..hybrid::PUBLIC_END);
                    }
                } else {
                    keys.insert(n.header.author, pk.to_vec());
                }
            }
        }
        Ok(())
    }
    pub fn post_target(&self) -> Option<Hash> {
        match self.header.event.action {
            Action::Device | Action::Revoke(_) => None,
            _ => Some(self.header.event.target),
        }
    }

    fn payload(h: &Header) -> Result<Vec<u8>> {
        Ok(postcard::to_allocvec(&(DOMAIN, h))?)
    }
    // Keep the old 64-byte field byte-for-byte. The extended encoding
    // commits the epoch in BOTH signatures, including compact group leaves.
    fn marked(h: &Header, epoch: Option<Hash>) -> Result<Vec<u8>> {
        if let Some(id) = epoch {
            Ok(postcard::to_allocvec(&(b"BitWave/DAG/epoch/1", id, h))?)
        } else {
            Self::payload(h)
        }
    }
    fn marker(&self) -> Result<Option<Hash>> {
        match self.device_sig.len() {
            64 => Ok(None),
            96 => Ok(Some(self.device_sig[64..].try_into()?)),
            _ => bail!("Neplatná délka podpisu zařízení."),
        }
    }
    #[cfg(test)]
    fn signed(header: Header, root: &hybrid::Signer, device: &SecretKey) -> Result<Self> {
        Self::sign_in(header, root, device, None)
    }
    fn sign_in(
        header: Header,
        root: &hybrid::Signer,
        device: &SecretKey,
        epoch: Option<Hash>,
    ) -> Result<Self> {
        root.remember()?;
        let bytes = Self::marked(&header, epoch)?;
        let mut device_sig = device.sign(&bytes).to_bytes().to_vec();
        if let Some(epoch) = epoch {
            device_sig.extend(epoch);
        }
        Ok(Self {
            header,
            author_sig: root.sign(&bytes)?,
            device_sig,
        })
    }
    pub fn id(&self) -> Hash {
        // Preserve the v1 commitment byte-for-byte. The v2 commitment binds
        // both keys and the deterministic signatures. The randomized ML-DSA
        // proof is verified separately, including on duplicate delivery.
        if self.hybrid() {
            return digest(
                &postcard::to_allocvec(&(
                    b"BitWave/DAG/2",
                    &self.header,
                    &self.author_sig[..hybrid::PUBLIC_END],
                    &self.device_sig,
                ))
                .expect("fixed DAG schema"),
            );
        }
        digest(&postcard::to_allocvec(self).expect("fixed DAG schema"))
    }
    pub(crate) fn hybrid(&self) -> bool {
        self.author_sig.len() == hybrid::LEN || self.grouped()
    }
    pub(super) fn disk_ref(&self) -> Option<[u8; 3]> {
        self.author_sig.get(64..)?.try_into().ok()
    }
    pub(super) fn set_disk_ref(&mut self, reference: [u8; 3]) -> Result<()> {
        ensure!(self.hybrid());
        self.author_sig.truncate(64);
        self.author_sig.extend(reference);
        Ok(())
    }
    pub(super) fn signer(&self) -> Signer {
        (self.header.author, self.header.device)
    }
    pub(crate) fn dependencies(&self) -> impl Iterator<Item = Hash> + '_ {
        self.header
            .previous
            .iter()
            .chain(self.header.parents.iter())
            .copied()
    }
    pub(super) fn verify_document(
        &self,
        room: &Hash,
        author: EndpointId,
        event: &Event,
    ) -> Result<()> {
        ensure!(self.hybrid() && self.header.author == author && &self.header.event == event);
        self.check(room)
    }
    pub(super) fn check(&self, room: &Hash) -> Result<()> {
        let h = &self.header;
        ensure!(&h.room == room && h.author != h.device && h.sequence > 0);
        ensure!(h.parents.len() <= 10 && h.parents.windows(2).all(|p| p[0] < p[1]));
        ensure!(h.previous.is_none_or(|v| !h.parents.contains(&v)));
        ensure!((h.sequence == 1) == h.previous.is_none());
        ensure!((h.event.action == Action::Device) == (h.sequence == 1));
        let e = &h.event;
        match e.action {
            Action::Device => {
                ensure!(e.target == *h.device.as_bytes() && e.revision == 0 && e.payload == [0; 32])
            }
            Action::Revoke(key) => {
                ensure!(e.target == key && e.revision == 0 && e.payload == [0; 32])
            }
            Action::Message | Action::Reply(_) => ensure!(e.revision == 0),
            Action::Delete | Action::Edit | Action::Reactions => ensure!(e.revision > 0),
        }
        let data = Self::marked(h, self.marker()?)?;
        self.check_author(true)?;
        h.device.verify(
            &data,
            &Signature::from_bytes(self.device_sig[..64].try_into()?),
        )?;
        Ok(())
    }
}
#[derive(Default)]
pub(crate) struct Graph {
    pub(in crate::net) fence: Option<epoch::Fence>,
    generations: BTreeMap<Hash, Vec<usize>>,
    pub(super) names: names::Names,
    pub groups: groups::Book,
    journal: Journal,
    classical: BTreeSet<Hash>,
    hybrid_docs: BTreeSet<(EndpointId, Hash)>,
    hybrid_votes: BTreeSet<(EndpointId, Hash)>,
    proof: BTreeMap<Signer, Arc<Node>>,
    reactions: BTreeMap<(EndpointId, Hash), (u64, Hash)>,
    tips: BTreeSet<Hash>,
    last: BTreeMap<Signer, (u64, Hash)>,
    pending: HashMap<Hash, Node>,
    waiting: HashMap<Hash, Vec<Hash>>,
    missing: BTreeSet<Hash>,
    conflicts: BTreeSet<Signer>,
    revoked: BTreeSet<Signer>,
    versions: BTreeMap<(EndpointId, Hash), (bool, u64, Hash)>,
    edit_conflicts: BTreeSet<(EndpointId, Hash)>,
    receipts: BTreeSet<(EndpointId, Hash)>,
}
impl Graph {
    pub(super) fn for_ticket(ticket: &Ticket) -> Self {
        Self {
            fence: epoch::Fence::from_ticket(ticket),
            ..Default::default()
        }
    }
    pub(super) fn set_epoch(&mut self, f: Option<epoch::Fence>) -> Result<()> {
        if let Some(policy) = &f {
            let current = self
                .generations
                .get(&policy.id)
                .map(Vec::as_slice)
                .unwrap_or_default();
            policy.restore(self.journal.sorted_ids(current))?;
        }
        self.fence = f;
        Ok(())
    }
    pub(super) fn check_epoch(&self, n: &Node) -> Result<()> {
        if let Some(f) = &self.fence {
            ensure!(
                f.allows(n.marker()?, n.id()),
                "Událost není součástí ověřené epochy."
            );
        } else {
            ensure!(n.marker()?.is_none(), "Jiná epocha místnosti.");
        }
        Ok(())
    }
    pub(super) fn snapshot_ids(&self) -> Vec<Hash> {
        self.journal.sorted_ids(&[])
    }

    #[cfg(test)]
    pub fn snapshot(&self) -> Vec<Arc<Node>> {
        (0..self.len())
            .map(|i| self.journal.get(i).unwrap())
            .collect()
    }
    pub(super) fn freeze(&self, room: Hash) -> Frozen {
        self.journal.freeze(
            State {
                room,
                heads: self.heads(),
                last: self.last.iter().map(|(k, v)| (*k, *v)).collect(),
                revoked: self.revoked.iter().copied().collect(),
                events: self.len() as u64,
                chain: self.journal.chain(),
                versions: self.versions.len() as u64,
                reactions: self.reactions.len() as u64,
                edits: self.edit_conflicts.len() as u64,
            },
            self.proof.values().cloned().collect(),
            self.names.clone(),
            self.groups.snapshot(),
        )
    }
    pub(super) fn restore_conflict(&mut self, room: &Hash, node: Node) -> Result<()> {
        node.check(room)?;
        self.record_fork(node)
    }
    // A revocation can postdate the fork. Check the original evidence
    // without re-admitting the fork into the authoritative graph.
    fn record_fork(&mut self, node: Node) -> Result<()> {
        let signer = node.signer();
        let h = &node.header;
        ensure!(node.dependencies().all(|h| self.journal.contains(&h)));
        ensure!(!self.journal.contains(&node.id()) && !self.conflicts.contains(&signer));
        ensure!(
            self.last
                .get(&signer)
                .is_some_and(|(sequence, _)| *sequence >= h.sequence)
        );
        // A fork must refer to a real, correctly sequenced parent.
        if let Some(prev) = h.previous {
            let pos = self
                .journal
                .position(&prev)
                .context("Chybí předchozí podpis.")?;
            let parent = self.journal.get(pos)?;
            ensure!(
                parent.signer() == signer
                    && parent.header.sequence.checked_add(1) == Some(h.sequence)
            );
        }
        self.conflicts.insert(signer);
        self.proof.insert(signer, Arc::new(node));
        Ok(())
    }
    pub(super) fn proofs(&self) -> segments::Proofs {
        self.journal.proofs.clone()
    }
    pub(super) fn journal_mut(&mut self) -> &mut Journal {
        &mut self.journal
    }
    pub fn archived(&self) -> usize {
        self.journal.archived()
    }
    pub fn prefix(&self, n: usize) -> Option<Hash> {
        self.journal.prefix(n)
    }
    pub fn range(&self, start: usize, count: usize) -> Result<Vec<Node>> {
        let end = self.len().min(start.saturating_add(count));
        (start..end)
            .map(|i| self.journal.get(i).map(|n| (*n).clone()))
            .collect()
    }
    pub fn known(&self, h: &Hash) -> bool {
        self.journal.contains(h)
    }
    pub fn heads(&self) -> Vec<Hash> {
        self.tips.iter().copied().collect()
    }
    pub fn len(&self) -> usize {
        self.journal.len()
    }
    pub fn conflicts(&self) -> usize {
        self.conflicts.len()
    }
    pub fn outstanding(&self) -> usize {
        self.pending.len() + self.missing.len()
    }
    pub(super) fn classical_count(&self) -> usize {
        self.classical.len()
    }
    pub fn confirmed(&self, key: EndpointId, hash: Hash) -> bool {
        self.receipts.contains(&(key, hash))
    }
    pub fn deleted(&self, key: EndpointId, id: Hash) -> Option<u64> {
        self.versions
            .get(&(key, id))
            .and_then(|&(deleted, n, _)| deleted.then_some(n))
    }
    pub fn edit_conflicts(&self) -> usize {
        self.edit_conflicts.len()
    }
    pub fn stale_vote(&self, key: EndpointId, id: Hash, version: u64) -> bool {
        self.reactions
            .get(&(key, id))
            .is_some_and(|(n, _)| *n > version)
    }
    pub fn stale(&self, key: EndpointId, id: Hash, revision: u64) -> bool {
        self.versions
            .get(&(key, id))
            .is_some_and(|(deleted, r, _)| *deleted || *r > revision)
    }
    pub fn devices(&self, key: EndpointId) -> Vec<(Hash, bool)> {
        self.last
            .keys()
            .filter(|(k, _)| *k == key)
            .map(|p| (*p.1.as_bytes(), self.revoked.contains(p)))
            .collect()
    }
    pub fn blocked(&self, key: EndpointId, device: EndpointId) -> bool {
        self.revoked.contains(&(key, device)) || self.conflicts.contains(&(key, device))
    }
    pub fn request(&self, heads: &[Hash]) -> Vec<Hash> {
        heads
            .iter()
            .chain(self.missing.iter())
            .filter(|h| !self.journal.contains(h) && !self.pending.contains_key(*h))
            .take(PAGE)
            .copied()
            .collect()
    }
    pub fn page(&self, ids: Vec<Hash>) -> Vec<Node> {
        let mut todo = VecDeque::from(ids);
        let mut seen = BTreeSet::new();
        let mut out = vec![];
        while let Some(h) = todo.pop_front() {
            if !seen.insert(h) {
                continue;
            }
            if let Some(pos) = self.journal.position(&h)
                && let Ok(node) = self.journal.get(pos)
            {
                todo.extend(node.dependencies());
                out.push((*node).clone());
                if out.len() == PAGE {
                    break;
                }
            }
        }
        out
    }
    pub(super) fn append(
        &mut self,
        room: Hash,
        root: &hybrid::Signer,
        device: &SecretKey,
        event: Event,
    ) -> Result<()> {
        let node = self.prepare(room, root, device, event)?;
        self.integrate(node.id(), node)
    }
    pub(super) fn commit_document(&mut self, node: Node, device: EndpointId) -> Result<()> {
        ensure!(node.signer().1 == device && node.dependencies().all(|h| self.known(&h)));
        ensure!(self.last.get(&node.signer()).map(|(_, id)| *id) == node.header.previous);
        self.integrate(node.id(), node)
    }
    pub(super) fn prepare(
        &mut self,
        room: Hash,
        root: &hybrid::Signer,
        device: &SecretKey,
        event: Event,
    ) -> Result<Node> {
        let signer = (root.public(), device.public());
        if !self.last.contains_key(&signer) && event.action != Action::Device {
            self.append(
                room,
                root,
                device,
                Event {
                    action: Action::Device,
                    target: *device.public().as_bytes(),
                    revision: 0,
                    payload: [0; 32],
                },
            )?;
        }
        let (seq, previous) = self
            .last
            .get(&signer)
            .map_or((0, None), |(n, h)| (*n, Some(*h)));
        let mut parents: Vec<Hash> = self
            .tips
            .iter()
            .copied()
            .filter(|h| Some(*h) != previous)
            .take(10)
            .collect();
        if let Action::Revoke(key) = event.action
            && let Some((_, id)) = self
                .last
                .get(&(root.public(), EndpointId::from_bytes(&key)?))
            && !parents.contains(id)
        {
            parents.truncate(9);
            parents.push(*id);
            parents.sort_unstable();
        }
        let header = Header {
            room,
            author: signer.0,
            device: signer.1,
            sequence: seq + 1,
            previous,
            parents,
            event,
        };
        Node::sign_in(header, root, device, self.fence.as_ref().map(|f| f.id))
    }
    fn integrate(&mut self, id: Hash, node: Node) -> Result<()> {
        let h = &node.header;
        let signer = node.signer();
        ensure!(
            !self.blocked(h.author, h.device),
            "Klíč zařízení byl pozastaven."
        );
        // An Ed-only record must belong to a strictly pre-migration branch.
        // It cannot extend a hybrid device chain or affect a hybrid document.
        if !node.hybrid() {
            ensure!(node.dependencies().all(|h| self.classical.contains(&h)));
        }
        let expected = self.last.get(&signer).copied();
        if expected.map(|(_, hash)| hash) != h.previous {
            self.record_fork(node)?;
            bail!("Zařízení podepsalo dvě odlišné větve se stejným pořadím.")
        }
        ensure!(expected.map_or(h.sequence == 1, |(n, _)| n.checked_add(1)
            == Some(h.sequence)));
        ensure!(
            self.tips.len() < MAX_HEADS || node.dependencies().any(|d| self.tips.contains(&d)),
            "Limit větví."
        );
        node.check_position(&self.groups)?;
        let event = &h.event;
        match event.action {
            Action::Revoke(key) => {
                let other = EndpointId::from_bytes(&key)?;
                ensure!(other != h.device);
                self.revoked.insert((h.author, other));
            }
            // Preserve a concurrent old branch even if its hybrid revision
            // arrived first. It cannot change the effective new state.
            Action::Delete | Action::Edit | Action::Message | Action::Reply(_)
                if !node.hybrid() && self.hybrid_docs.contains(&(h.author, event.target)) =>
            {
                self.receipts.insert((h.author, event.payload));
            }
            Action::Reactions
                if !node.hybrid() && self.hybrid_votes.contains(&(h.author, event.target)) => {}
            Action::Delete | Action::Edit | Action::Message | Action::Reply(_) => {
                let key = (h.author, event.target);
                if node.hybrid() && self.hybrid_docs.insert(key) {
                    self.versions.remove(&key);
                    self.edit_conflicts.remove(&key);
                }
                let next = (
                    event.action == Action::Delete,
                    event.revision,
                    event.payload,
                );
                if let Some(old) = self.versions.get(&key) {
                    if next.0 || next.1 > old.1 {
                        self.edit_conflicts.remove(&key);
                    } else if !old.0 && next.1 == old.1 && next.2 != old.2 {
                        self.edit_conflicts.insert(key);
                    }
                }
                let item = self.versions.entry(key).or_default();
                *item = (*item).max(next);
                self.receipts.insert((h.author, event.payload));
            }
            Action::Reactions => {
                if node.hybrid() && self.hybrid_votes.insert((h.author, event.target)) {
                    self.reactions.remove(&(h.author, event.target));
                }
                let item = self.reactions.entry((h.author, event.target)).or_default();
                *item = (*item).max((event.revision, event.payload));
            }
            Action::Device => {}
        }
        for parent in node.dependencies() {
            self.tips.remove(&parent);
        }
        self.tips.insert(id);
        self.last.insert(signer, (h.sequence, id));
        if !node.hybrid() {
            self.classical.insert(id);
        }
        self.groups.observe(id, &node, self.len());
        if let Some(generation) = node.marker()? {
            let pos = self.len();
            self.generations.entry(generation).or_default().push(pos);
        }
        self.journal.push(id, Arc::new(node));
        Ok(())
    }
    pub fn receive(&mut self, room: &Hash, node: Node) -> Result<()> {
        node.check(room)?;
        if self.fence.is_some() {
            self.check_epoch(&node)?;
        }
        let id = node.id();
        if self.journal.contains(&id) || self.pending.contains_key(&id) {
            return Ok(());
        }
        if node.dependencies().any(|d| !self.journal.contains(&d)) {
            ensure!(
                self.pending.len() < MAX_PENDING
                    && self.missing.len() + node.dependencies().count() <= MAX_PENDING
            );
        }
        self.missing.remove(&id);
        let mut blocked = false;
        for parent in node.dependencies().filter(|k| !self.journal.contains(k)) {
            if !self.pending.contains_key(&parent) {
                self.missing.insert(parent);
            }
            self.waiting.entry(parent).or_default().push(id);
            blocked = true;
        }
        if blocked {
            self.pending.insert(id, node);
            return Ok(());
        }
        let mut failure = None;
        let mut ready = vec![(id, node)];
        while let Some((hash, n)) = ready.pop() {
            if let Err(error) = self.integrate(hash, n) {
                failure = Some(error);
                continue;
            }
            for k in self.waiting.remove(&hash).unwrap_or_default() {
                if self.pending.get(&k).is_some_and(|candidate| {
                    candidate.dependencies().all(|p| self.journal.contains(&p))
                }) {
                    ready.push((k, self.pending.remove(&k).unwrap()));
                }
            }
        }
        failure.map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key() -> SecretKey {
        SecretKey::from_bytes(&rand::random())
    }
    fn message(n: u8) -> Event {
        Event {
            action: Action::Message,
            target: [n; 32],
            revision: 0,
            payload: [n; 32],
        }
    }
    fn sync(room: Hash, src: &Graph, dst: &mut Graph) -> Result<()> {
        for _ in 0..50 {
            let ids = dst.request(&src.heads());
            if ids.is_empty() {
                return Ok(());
            }
            let page = src.page(ids);
            ensure!(!page.is_empty());
            for n in page {
                dst.receive(&room, n)?;
            }
        }
        bail!("graphs did not converge")
    }
    #[test]
    fn migration_preserves_classic_id_and_prevents_unsigned_extension() -> Result<()> {
        let room = rand::random();
        let seed = rand::random();
        let ed = SecretKey::from_bytes(&seed);
        let signer = hybrid::Signer::from_seeds(&seed, &rand::random())?;
        let device = key();
        let legacy = |header: Header| -> Result<Node> {
            let data = Node::payload(&header)?;
            Ok(Node {
                header,
                author_sig: ed.sign(&data).to_bytes().to_vec(),
                device_sig: device.sign(&data).to_bytes().to_vec(),
            })
        };
        let init = legacy(Header {
            room,
            author: ed.public(),
            device: device.public(),
            sequence: 1,
            previous: None,
            parents: vec![],
            event: Event {
                action: Action::Device,
                target: *device.public().as_bytes(),
                revision: 0,
                payload: [0; 32],
            },
        })?;
        let id = digest(&postcard::to_allocvec(&init)?);
        let author = *ed.public().as_bytes();
        let mut g = Graph::default();
        let mut batch = Batch::new(&signer, room, vec![init.clone()])?;
        assert!(batch.needs_trust(&g, [0; 32]));
        assert!(!batch.needs_trust(&g, author));
        assert!(batch.clone().open([0; 32], author).is_err());
        let record = batch.clone().open(room, author)?.remove(0);
        batch.witness.clear();
        assert!(batch.open(room, author).is_err());
        g.receive(&room, record)?;
        assert_eq!(g.heads(), vec![id]);
        g.append(room, &signer, &device, message(1))?;
        let new = g.heads()[0];
        let late = legacy(Header {
            sequence: 3,
            previous: Some(new),
            event: message(2),
            ..init.header
        })?;
        assert!(g.receive(&room, late).is_err());
        assert_eq!(g.classical_count(), 1);
        assert_eq!(g.range(0, 1)?[0].id(), id);
        assert_eq!(g.heads(), vec![new]);
        Ok(())
    }
    #[test]
    fn branches_missing_parents_and_revocation() -> Result<()> {
        let room = rand::random();
        let (root, a, b) = (hybrid::Signer::fresh(), key(), key());
        let (mut x, mut y) = (Graph::default(), Graph::default());
        for i in 1..25 {
            x.append(room, &root, &a, message(i))?;
        }
        sync(room, &x, &mut y)?;
        x.append(room, &root, &a, message(26))?;
        y.append(room, &root, &b, message(28))?;
        sync(room, &x, &mut y)?;
        sync(room, &y, &mut x)?;
        assert_eq!(x.heads(), y.heads());
        assert_eq!(x.heads().len(), 2);
        assert!(x.confirmed(root.public(), [28; 32]));
        let device = *b.public().as_bytes();
        x.append(
            room,
            &root,
            &a,
            Event {
                action: Action::Revoke(device),
                target: device,
                ..message(0)
            },
        )?;
        let mut z = Graph::default();
        for n in x.snapshot().iter().rev() {
            z.receive(&room, (**n).clone())?;
        }
        assert_eq!(z.outstanding(), 0);
        assert_eq!(z.heads(), x.heads());
        assert!(z.blocked(root.public(), b.public()));
        assert!(z.append(room, &root, &b, message(29)).is_err());
        assert_eq!(z.heads().len(), 1);
        Ok(())
    }
    #[test]
    fn signature_room_replay_and_fork() -> Result<()> {
        let room = rand::random();
        let (root, a) = (hybrid::Signer::fresh(), key());
        let (mut x, mut y) = (Graph::default(), Graph::default());
        x.append(room, &root, &a, message(1))?;
        y.append(room, &root, &a, message(2))?;
        assert_eq!(x.prefix(1), y.prefix(1));
        let mut dup = (*x.snapshot()[0]).clone();
        *dup.author_sig.last_mut().unwrap() ^= 1;
        assert!(y.receive(&room, dup).is_err());
        let mut n = (*x.snapshot()[1]).clone();
        assert!(y.receive(&[44; 32], n.clone()).is_err());
        n.author_sig[0] ^= 1;
        assert!(y.receive(&room, n.clone()).is_err());
        n.author_sig[0] ^= 1;
        n.device_sig[0] ^= 1;
        assert!(y.receive(&room, n.clone()).is_err());
        n.device_sig[0] ^= 1;
        x.receive(&room, n.clone())?;
        assert_eq!(x.len(), 2);
        assert!(y.receive(&room, n).is_err());
        assert_eq!(y.conflicts(), 1);
        x.append(
            room,
            &root,
            &a,
            Event {
                action: Action::Delete,
                revision: 1,
                ..message(1)
            },
        )?;
        assert!(x.stale(root.public(), [1; 32], 999));
        Ok(())
    }
}
