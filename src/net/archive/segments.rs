//! Immutable, local-only storage. Logical IDs always refer to the original
//! signed nodes, regardless of where a peer cut its segments.
use super::*;
use crate::vault::checkpoint_digest;
#[path = "prune.rs"]
pub(super) mod prune;
#[path = "repair.rs"]
pub(super) mod repair;
use dag::{BLOCK, Node, groups};
use repair::read_index;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering as MemoryOrder};

const SIGNED: &[u8] = b"BitWave/checkpoint/6\0";
fn seal_checkpoint(signer: &hybrid::Signer, room: Hash, plain: &[u8]) -> Result<Vec<u8>> {
    signer.remember()?;
    let body = postcard::to_allocvec(&(SIGNED, room, digest(plain)))?;
    let signature = signer.sign(&body)?;
    hybrid::pack(&[SIGNED, signer.public().as_bytes(), &signature, plain].concat())
}
fn open_checkpoint(room: Hash, plain: Vec<u8>) -> Result<Vec<u8>> {
    let plain = hybrid::unpack(plain, BUDGET + 64 * 1024 * 1024)?;
    let Some(rest) = plain.strip_prefix(SIGNED) else {
        return Ok(plain);
    };
    ensure!(rest.len() > 32 + hybrid::LEN);
    let id = EndpointId::from_bytes(rest[..32].try_into()?)?;
    let (sig, data) = rest[32..].split_at(hybrid::LEN);
    ensure!(data.starts_with(MAGIC));
    hybrid::verify(
        id,
        &postcard::to_allocvec(&(SIGNED, room, digest(data)))?,
        sig,
    )?;
    Ok(data.to_vec())
}

const OLD: &[u8] = b"WaveRoom/store/v4\0";
const MAGIC: &[u8] = b"WaveRoom/store/v5\0";
fn manifest_bytes(plain: &[u8]) -> Option<&[u8]> {
    plain
        .strip_prefix(MAGIC)
        .or_else(|| plain.strip_prefix(OLD))
}
const SEG: &[u8] = b"WaveRoom/segment/v1\0";
const BLOCK_BYTES: u64 = 26 * 1024 * 1024;
const CHECKPOINT_ON_DISK: usize = BUDGET + 64 * 1024 * 1024 + crate::vault::OVERHEAD;
type Nodes = Vec<Arc<Node>>;
type CachedBlock = Option<(usize, Arc<Nodes>)>;
type Signer = (EndpointId, EndpointId);

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct State {
    pub room: Hash,
    pub heads: Vec<Hash>,
    pub last: Vec<(Signer, (u64, Hash))>,
    pub revoked: Vec<Signer>,
    pub events: u64,
    pub chain: Hash,
    pub versions: u64,
    pub edits: u64,
    pub reactions: u64,
}
#[derive(Clone, Serialize, Deserialize)]
struct Descriptor {
    index_hash: Hash,
    hash: Hash,
    bytes: u64,
    end: Hash,
}
struct Disk {
    path: PathBuf,
    desc: Descriptor,
}
struct Block {
    packed: AtomicUsize,
    end: Hash,
    disk: OnceLock<Disk>,
    // Retain unsigned-in-storage data until the worker has checked the
    // persisted copy. A second snapshot can reference the same block.
    memory: Mutex<Option<Arc<Nodes>>>,
}
impl Block {
    fn nodes(&self) -> Result<Arc<Nodes>> {
        if let Some(data) = self.memory.lock().unwrap().as_ref() {
            return Ok(data.clone());
        }
        let disk = self.disk.get().context("Chybí segment.")?;
        Ok(Arc::new(read_segment(&disk.path, &disk.desc)?))
    }
    fn attach(&self, disk: Disk) {
        self.disk.get_or_init(|| disk);
        self.memory.lock().unwrap().take();
    }
    fn store(&self, path: &Path, room: Hash, index: usize) -> Result<Descriptor> {
        if let Some(disk) = self.disk.get() {
            return Ok(disk.desc.clone());
        }
        let nodes = self.nodes()?;
        let mut bytes = SEG.to_vec();
        // Array index is the persisted offset within this block.
        let rows: Vec<_> = nodes.iter().map(|n| (n.id(), n.as_ref())).collect();
        bytes.extend(postcard::to_allocvec(&(room, index as u64, &rows))?);
        ensure!(bytes.len() as u64 <= BLOCK_BYTES);
        let keys = postcard::to_allocvec(&rows.iter().map(|(h, _)| *h).collect::<Vec<_>>())?;
        let desc = Descriptor {
            index_hash: digest(&keys),
            hash: digest(&bytes),
            bytes: bytes.len() as u64,
            end: self.end,
        };
        let file = block_path(path, &desc);
        atomic(&file.with_extension("idx"), &history::protect(&keys, true)?)?;
        ensure!(read_index(&file, &desc)?.len() == BLOCK);
        atomic(&file, &history::protect(&hybrid::pack(&bytes)?, true)?)?;
        ensure!(read_segment(&file, &desc)?.len() == BLOCK);
        self.attach(Disk {
            path: file,
            desc: desc.clone(),
        });
        Ok(desc)
    }
}
fn block_path(path: &Path, desc: &Descriptor) -> PathBuf {
    path.with_extension("dag")
        .join(format!("{}.seg", B64.encode(desc.hash)))
}
fn read_segment(file: &Path, desc: &Descriptor) -> Result<Nodes> {
    Ok(read_grouped(file, desc)?.0)
}
fn read_grouped(file: &Path, desc: &Descriptor) -> Result<(Nodes, Vec<groups::Stamp>)> {
    ensure!(desc.bytes <= BLOCK_BYTES && file.metadata()?.len() <= BLOCK_BYTES + 65536);
    let bytes = hybrid::unpack(
        history::protect(&std::fs::read(file)?, false)?,
        BLOCK_BYTES as usize,
    )?;
    decode_segment(file, desc, bytes)
}
const COMPACT: &[u8] = b"BitWave/segment/2\0";
fn decode_segment(
    file: &Path,
    desc: &Descriptor,
    bytes: Vec<u8>,
) -> Result<(Nodes, Vec<groups::Stamp>)> {
    if let Some(data) = bytes.strip_prefix(COMPACT) {
        let ((room, index, mut nodes), tail) =
            postcard::take_from_bytes::<(Hash, u64, Vec<Node>)>(data)?;
        ensure!(nodes.len() == BLOCK);
        let (stamps, end) = groups::split(tail, room)?;
        ensure!(end.is_empty() && !stamps.is_empty());
        groups::expand(file.parent().context("Chybí složka.")?, &stamps, &mut nodes)?;
        let rows: Vec<_> = nodes.iter().map(|n| (n.id(), n)).collect();
        let mut original = SEG.to_vec();
        original.extend(postcard::to_allocvec(&(room, index, rows))?);
        ensure!(original.len() as u64 == desc.bytes && digest(&original) == desc.hash);
        return Ok((nodes.into_iter().map(Arc::new).collect(), stamps));
    }
    ensure!(
        bytes.len() as u64 == desc.bytes && digest(&bytes) == desc.hash,
        "Nesouhlasí otisk segmentu."
    );
    let data = bytes.strip_prefix(SEG).context("Neplatný segment.")?;
    let ((_, _, rows), rest) = postcard::take_from_bytes::<(Hash, u64, Vec<(Hash, Node)>)>(data)?;
    ensure!(rest.is_empty() && rows.len() == BLOCK);
    let ids = rows.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    ensure!(digest(&postcard::to_allocvec(&ids)?) == desc.index_hash);
    let nodes = rows
        .into_iter()
        .map(|(id, n)| {
            ensure!(id == n.id());
            Ok(Arc::new(n))
        })
        .collect::<Result<_>>()?;
    Ok((nodes, vec![]))
}

impl Block {
    fn compact(
        &self,
        room: Hash,
        index: usize,
        groups: &groups::Snapshot,
        proofs: &Proofs,
    ) -> Result<()> {
        if self.packed.load(MemoryOrder::Relaxed) >= groups.len() {
            return Ok(());
        }
        let disk = self.disk.get().context("Chybí segment.")?;
        let dir = disk.path.parent().context("Chybí složka.")?;
        let mut nodes: Vec<_> = self.nodes()?.iter().map(|n| (**n).clone()).collect();
        let stamps = groups::pack(dir, groups, index, &mut nodes, proofs)?;
        if groups.iter().any(|g| !g.incomplete()) {
            repair::save_hint(&disk.path, &disk.desc, &nodes, &stamps)?;
        }
        let mut bytes = COMPACT.to_vec();
        bytes.extend(postcard::to_allocvec(&(room, index as u64, nodes))?);
        bytes.extend(stamps);
        // Pathological interleaving may need more metadata than the original segment.
        if bytes.len() as u64 > BLOCK_BYTES {
            return Ok(());
        }
        let sealed = history::protect(&hybrid::pack(&bytes)?, true)?;
        let check = hybrid::unpack(history::protect(&sealed, false)?, BLOCK_BYTES as usize)?;
        decode_segment(&disk.path, &disk.desc, check)?;
        atomic(&disk.path, &sealed)?;
        self.packed.store(groups.len(), MemoryOrder::Relaxed);
        Ok(())
    }
}

#[derive(Default)]
struct Index {
    positions: HashMap<Hash, usize>,
    blocks: Vec<Arc<Block>>,
    active: Nodes,
}
#[derive(Clone, Default)]
pub(super) struct Proofs {
    index: Arc<Mutex<Index>>,
    cache: Arc<Mutex<CachedBlock>>,
}
#[derive(Default)]
pub(super) struct Journal {
    pub(super) proofs: Proofs,
    // Prefix commitments allow resuming a transfer without assuming
    // that two independently ordered DAGs have identical positions.
    prefixes: Vec<Hash>,
}
impl Journal {
    pub fn sorted_ids(&self, exclude: &[usize]) -> Vec<Hash> {
        let mut ids: Vec<_> = self
            .proofs
            .index
            .lock()
            .unwrap()
            .positions
            .iter()
            .filter(|(_, pos)| exclude.binary_search(pos).is_err())
            .map(|(id, _)| *id)
            .collect();
        ids.sort_unstable();
        ids
    }
    pub fn contains(&self, id: &Hash) -> bool {
        self.proofs.index.lock().unwrap().positions.contains_key(id)
    }
    pub fn position(&self, id: &Hash) -> Option<usize> {
        self.proofs.index.lock().unwrap().positions.get(id).copied()
    }
    pub fn len(&self) -> usize {
        self.prefixes.len()
    }
    pub fn archived(&self) -> usize {
        self.len() / BLOCK * BLOCK
    }
    pub fn prefix(&self, n: usize) -> Option<Hash> {
        if n == 0 {
            Some([0; 32])
        } else {
            self.prefixes.get(n - 1).copied()
        }
    }
    pub fn chain(&self) -> Hash {
        self.prefixes.last().copied().unwrap_or_default()
    }
    pub fn push(&mut self, id: Hash, node: Arc<Node>) {
        let next = digest(&[self.chain(), id].concat());
        let mut index = self.proofs.index.lock().unwrap();
        index.positions.insert(id, self.len());
        self.prefixes.push(next);
        index.active.push(node);
        if index.active.len() == BLOCK {
            let nodes = std::mem::take(&mut index.active);
            index.blocks.push(Arc::new(Block {
                packed: AtomicUsize::new(0),
                end: next,
                disk: OnceLock::new(),
                memory: Mutex::new(Some(Arc::new(nodes))),
            }));
        }
    }
    pub fn get(&self, i: usize) -> Result<Arc<Node>> {
        ensure!(i < self.len());
        self.proofs.at(i)
    }
}
impl Proofs {
    pub fn contains(&self, id: &Hash, limit: usize) -> bool {
        self.index
            .lock()
            .unwrap()
            .positions
            .get(id)
            .is_some_and(|&i| i < limit)
    }
    pub fn node(&self, id: &Hash) -> Result<Arc<Node>> {
        let i = self
            .index
            .lock()
            .unwrap()
            .positions
            .get(id)
            .copied()
            .context("Chybí podpis v grafu.")?;
        self.at(i)
    }
    fn at(&self, i: usize) -> Result<Arc<Node>> {
        let index = i / BLOCK;
        let offset = i % BLOCK;
        let block = {
            let data = self.index.lock().unwrap();
            let Some(b) = data.blocks.get(index) else {
                return data.active.get(offset).cloned().context("Chybí uzel.");
            };
            b.clone()
        };
        let mut cache = self.cache.lock().unwrap();
        if let Some((cached, data)) = cache.as_ref()
            && *cached == index
        {
            return Ok(data[offset].clone());
        }
        let data = block.nodes()?;
        let node = data[offset].clone();
        *cache = Some((index, data));
        Ok(node)
    }
}
impl Journal {
    pub fn freeze(
        &self,
        state: State,
        proof: Nodes,
        names: names::Names,
        groups: groups::Snapshot,
    ) -> Frozen {
        let data = self.proofs.index.lock().unwrap();
        Frozen {
            groups,
            proofs: self.proofs.clone(),
            state,
            proof,
            names,
            tail: data.active.clone(),
            blocks: data.blocks.clone(),
        }
    }
}
pub(super) struct Frozen {
    groups: groups::Snapshot,
    proofs: Proofs,
    names: names::Names,
    pub(super) state: State,
    blocks: Vec<Arc<Block>>,
    tail: Nodes,
    pub(super) proof: Nodes,
}
impl Frozen {
    pub(super) fn can_prune(&self) -> bool {
        self.groups.iter().any(|g| g.incomplete())
    }
    pub(super) fn room(&self) -> Hash {
        self.state.room
    }
}
#[derive(Serialize, Deserialize)]
struct Manifest {
    generation: u64,
    previous: Hash,
    state: State,
    blocks: Vec<Descriptor>,
    tail: Vec<Node>,
    proof: Vec<Node>,
}
#[derive(Serialize, Deserialize, Clone, Copy, Default)]
struct Pin {
    room: Hash,
    generation: u64,
    hash: Hash,
}

pub(super) use crate::net::durable::atomic;
fn read_pin(file: &Path, room: Hash) -> Result<Option<Pin>> {
    if !file.try_exists()? {
        return Ok(None);
    }
    ensure!(file.metadata()?.len() < 65536);
    let bytes = history::protect(&std::fs::read(file)?, false)?;
    let (p, end) = postcard::take_from_bytes::<Pin>(&bytes)?;
    ensure!(end.is_empty() && p.room == room && p.generation > 0);
    Ok(Some(p))
}
fn pin(path: &Path, room: Hash) -> Result<Pin> {
    let primary = read_pin(&path.with_extension("pin"), room);
    let copy = read_pin(&path.with_extension("pin2"), room);
    match (primary, copy) {
        (Ok(None), Ok(None)) => Ok(Pin {
            room,
            ..Default::default()
        }),
        (Ok(Some(a)), Ok(Some(b))) => {
            ensure!(
                a.generation != b.generation || a.hash == b.hash,
                "Kopie potvrzení archivu se neshodují."
            );
            Ok(if a.generation >= b.generation { a } else { b })
        }
        (Ok(Some(p)), _) | (_, Ok(Some(p))) => Ok(p),
        (Err(e), _) | (_, Err(e)) => Err(e),
    }
}
fn commit_pin(path: &Path, p: Pin) -> Result<()> {
    let bytes = history::protect(&postcard::to_allocvec(&p)?, true)?;
    for ext in ["pin", "pin2"] {
        let file = path.with_extension(ext);
        atomic(&file, &bytes)?;
        ensure!(
            read_pin(&file, p.room)?
                .is_some_and(|v| v.hash == p.hash && v.generation == p.generation)
        );
    }
    Ok(())
}
fn repair_pins(path: &Path, p: Pin) -> Result<()> {
    for ext in ["pin", "pin2"] {
        let file = path.with_extension(ext);
        if !read_pin(&file, p.room)
            .is_ok_and(|v| v.is_some_and(|q| q.generation == p.generation && q.hash == p.hash))
        {
            atomic(&file, &history::protect(&postcard::to_allocvec(&p)?, true)?)?;
            ensure!(
                read_pin(&file, p.room)?
                    .is_some_and(|q| q.hash == p.hash && q.generation == p.generation)
            );
        }
    }
    Ok(())
}
pub(super) fn commit(path: &Path, entries: &[Entry], f: Frozen) -> Result<()> {
    #[cfg(test)]
    let signer = hybrid::Signer::fresh();
    #[cfg(not(test))]
    // Importing a room before restoring an identity must not create a
    // permanent, conflicting profile. Normal writes always use the owner.
    let signer = identity::checkpoint_key()?;
    write_checkpoint(path, entries, f, &mut content::Files::default(), &signer)
}
pub(super) fn write_checkpoint(
    path: &Path,
    entries: &[Entry],
    f: Frozen,
    files: &mut content::Files,
    signer: &hybrid::Signer,
) -> Result<()> {
    let room = f.state.room;
    let previous = pin(path, room)?;
    let generation = previous
        .generation
        .checked_add(1)
        .context("Generace archivu.")?;
    let layout = groups::layout(&f.groups, f.blocks.len() + 1);
    let mut blocks = Vec::with_capacity(f.blocks.len());
    for (i, b) in f.blocks.iter().enumerate() {
        blocks.push(b.store(path, room, i)?);
        b.compact(room, i, &layout[i], &f.proofs)?;
    }
    let limit = f.state.events as usize;
    let mut tail: Vec<_> = f.tail.into_iter().map(|n| (*n).clone()).collect();
    let stamps = groups::pack(
        &path.with_extension("dag"),
        &layout[blocks.len()],
        blocks.len(),
        &mut tail,
        &f.proofs,
    )?;
    let manifest = Manifest {
        generation,
        previous: previous.hash,
        state: f.state,
        blocks,
        tail,
        proof: f.proof.into_iter().map(|n| (*n).clone()).collect(),
    };
    let (pages, live) = content::store(path, room, entries, &f.proofs, limit)?;
    let records: Vec<_> = pages.iter().map(|h| (false, h.as_slice())).collect();
    let mut data = MAGIC.to_vec();
    data.extend(postcard::to_allocvec(&(manifest, records))?);
    data.extend(stamps);
    data.extend(f.names.encode()?);
    let data = seal_checkpoint(signer, room, &data)?;
    let encrypted = history::protect(&data, true)?;
    ensure!(
        encrypted.len() <= CHECKPOINT_ON_DISK,
        "Kontrolní bod je příliš velký."
    );
    let next = Pin {
        room,
        generation,
        // Pins and parent links commit to the original protected checkpoint.
        // Rewrapping the file for this device must not create a new generation.
        hash: checkpoint_digest(&encrypted)?,
    };
    // Keep the last authoritative generation until the replacement is
    // durable. Never fall back to an older generation on corruption.
    let mirror = path.with_extension("mirror");
    durable::require(
        path.parent().context("Chybí složka.")?,
        2 * encrypted.len() as u64 + 65536,
    )?;
    atomic(&mirror, &encrypted)?;
    let checked = std::fs::read(&mirror)?;
    ensure!(
        checkpoint_digest(&checked)? == next.hash && history::protect(&checked, false)? == data
    );
    atomic(path, &encrypted)?;
    ensure!(checkpoint_digest(&std::fs::read(path)?)? == next.hash);
    commit_pin(path, next)?;
    files.retire(path, live)
}

pub(super) fn read(path: &Path, room: Hash) -> Result<Option<Vec<u8>>> {
    let p = pin(path, room)?;
    let mirror = path.with_extension("mirror");
    let first_mirror = p.generation == 0 && !path.try_exists()? && mirror.try_exists()?;
    if !first_mirror && !path.try_exists()? && p.generation == 0 {
        ensure!(
            !path.with_extension("dag").try_exists()?,
            "Chybí kontrolní bod."
        );
        return Ok(None);
    }
    let read_bytes = |f: &Path| -> Result<Vec<u8>> {
        ensure!(f.metadata()?.len() <= CHECKPOINT_ON_DISK as u64);
        Ok(std::fs::read(f)?)
    };
    let current = read_bytes(if first_mirror { &mirror } else { path });
    if p.generation == 0 {
        let bytes = current?;
        let packed = history::protect(&bytes, false)?;
        let plain = if first_mirror {
            let signed = hybrid::unpack(packed, BUDGET + 64 * 1024 * 1024)?;
            ensure!(signed.starts_with(SIGNED));
            open_checkpoint(room, signed)?
        } else {
            open_checkpoint(room, packed)?
        };
        if let Some(data) = manifest_bytes(&plain) {
            let ((generation, previous), _) = postcard::take_from_bytes::<(u64, Hash)>(data)?;
            ensure!(generation == 1 && previous == [0; 32]);
            if first_mirror {
                atomic(path, &bytes)?;
            }
            commit_pin(
                path,
                Pin {
                    room,
                    generation,
                    hash: checkpoint_digest(&bytes)?,
                },
            )?;
        }
        return Ok(Some(plain));
    }
    // A damaged outer envelope still permits recovery from the pinned mirror.
    if let Ok(bytes) = current
        && let Ok(hash) = checkpoint_digest(&bytes)
    {
        if hash == p.hash {
            let plain = open_checkpoint(room, history::protect(&bytes, false)?)?;
            repair_pins(path, p)?;
            return Ok(Some(plain));
        }
        // A crash between switching the manifest and writing its pin is
        // distinguishable from rollback by the exact parent commitment.
        if let Ok(data) = history::protect(&bytes, false).and_then(|v| {
            let plain = hybrid::unpack(v, BUDGET + 64 * 1024 * 1024)?;
            ensure!(plain.starts_with(SIGNED));
            open_checkpoint(room, plain)
        }) && let Some(v) = manifest_bytes(&data)
            && let Ok(((generation, previous), _)) = postcard::take_from_bytes::<(u64, Hash)>(v)
            && Some(generation) == p.generation.checked_add(1)
            && previous == p.hash
        {
            commit_pin(
                path,
                Pin {
                    room,
                    generation,
                    hash,
                },
            )?;
            return Ok(Some(data));
        }
    }
    let bytes = read_bytes(&mirror)?;
    ensure!(
        checkpoint_digest(&bytes)? == p.hash,
        "Neplatná generace archivu. Podepisování zastaveno."
    );
    let plain = open_checkpoint(room, history::protect(&bytes, false)?)?;
    atomic(path, &bytes)?;
    repair_pins(path, p)?;
    Ok(Some(plain))
}

pub(super) fn paged(plain: &[u8]) -> bool {
    plain.starts_with(MAGIC) || plain.starts_with(SIGNED)
}
pub(super) type Records<'a> = Vec<(bool, &'a [u8])>;
pub(super) fn restore<'a>(
    path: &Path,
    room: &Hash,
    plain: &'a [u8],
    graph: &mut dag::Graph,
) -> Result<Option<Records<'a>>> {
    let Some(data) = manifest_bytes(plain) else {
        return Ok(None);
    };
    let ((mut manifest, rows), tail) = postcard::take_from_bytes::<(Manifest, Records<'a>)>(data)?;
    ensure!(&manifest.state.room == room && manifest.tail.len() < BLOCK);
    let dir = path.with_extension("dag");
    let (mut stamps, tail) = groups::split(tail, *room)?;
    groups::expand(&dir, &stamps, &mut manifest.tail)?;
    graph.names = names::Names::decode(room, tail)?;
    ensure!(
        manifest.state.events
            == manifest.blocks.len() as u64 * BLOCK as u64 + manifest.tail.len() as u64
    );
    for (index, desc) in manifest.blocks.into_iter().enumerate() {
        let file = block_path(path, &desc);
        let (nodes, more) = read_grouped(&file, &desc)?;
        let packed = more.len();
        stamps.extend(more);
        if read_index(&file, &desc).is_err() {
            let ids = nodes.iter().map(|n| n.id()).collect::<Vec<_>>();
            let data = postcard::to_allocvec(&ids)?;
            ensure!(digest(&data) == desc.index_hash);
            atomic(&file.with_extension("idx"), &history::protect(&data, true)?)?;
        }
        for node in nodes {
            graph.receive(room, Arc::unwrap_or_clone(node))?;
        }
        ensure!(
            graph.len() == (index + 1) * BLOCK
                && graph.outstanding() == 0
                && graph.prefix(graph.len()) == Some(desc.end)
        );
        let block = graph.journal_mut().proofs.index.lock().unwrap().blocks[index].clone();
        block.packed.store(packed, MemoryOrder::Relaxed);
        block.attach(Disk { path: file, desc });
    }
    for node in manifest.tail {
        graph.receive(room, node)?;
    }
    graph.groups.restore(&dir, stamps)?;
    for node in manifest.proof {
        graph.restore_conflict(room, node)?;
    }
    ensure!(
        graph.outstanding() == 0 && graph.freeze(*room).state == manifest.state,
        "Stav grafu neodpovídá kontrolnímu bodu."
    );
    Ok(Some(rows))
}

pub(super) fn forget(path: &Path) -> std::io::Result<()> {
    content::forget(path).map_err(std::io::Error::other)?;
    let dir = path.with_extension("dag");
    if dir.try_exists()? {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let name = entry.file_name();
            if entry.file_type()?.is_file()
                && name.to_str().is_some_and(|s| {
                    s.strip_suffix(".seg")
                        .or_else(|| s.strip_suffix(".idx"))
                        .or_else(|| s.strip_suffix(".ml32"))
                        .is_some_and(|p| p.len() == 43 && B64.decode(p).is_ok())
                })
            {
                std::fs::remove_file(entry.path())?;
            }
        }
        std::fs::remove_dir(dir)?;
    }
    for suffix in [
        "dirty", "mirror", "pin", "pin2", "resume", "prune", "savings",
    ] {
        let file = path.with_extension(suffix);
        if file.try_exists()? {
            std::fs::remove_file(file)?;
        }
    }
    if path.try_exists()? {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn event(n: u64) -> dag::Event {
        let target = digest(&n.to_le_bytes());
        dag::Event {
            target,
            action: dag::Action::Message,
            revision: 0,
            payload: target,
        }
    }
    #[test]
    fn hybrid_checkpoint_covers_every_byte_and_room() -> Result<()> {
        let signer = hybrid::Signer::fresh();
        let data = [MAGIC, b"snapshot"].concat();
        let mut sealed = seal_checkpoint(&signer, [1; 32], &data)?;
        assert_eq!(open_checkpoint([1; 32], sealed.clone())?, data);
        assert!(open_checkpoint([2; 32], sealed.clone()).is_err());
        for i in [
            SIGNED.len() + 32,
            sealed.len() - data.len() - 1,
            sealed.len() - 1,
        ] {
            sealed[i] ^= 1;
            assert!(open_checkpoint([1; 32], sealed.clone()).is_err());
            sealed[i] ^= 1;
        }
        Ok(())
    }
    fn grow(a: &mut Archive, stop: usize) -> Result<()> {
        while a.graph.len() < stop {
            let e = event(a.graph.len() as u64);
            a.graph.append(a.scope, &a.secret, &a.device, e)?;
        }
        Ok(())
    }
    fn room() -> Archive {
        Archive::new(&Ticket(rand::random(), Route::Dht))
    }
    #[test]
    fn migrate_v4_posts_and_graph() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("archive.dpapi");
        let mut a = room();
        let image = crate::picture::fixture(true);
        let raw = a.create("Eva", "před aktualizací", &image, None)?;
        a.insert(raw, Origin::Local)?;
        let f = a.graph.freeze(a.scope);
        let manifest = Manifest {
            generation: 1,
            previous: [0; 32],
            state: f.state,
            blocks: vec![],
            tail: f.tail.into_iter().map(|n| (*n).clone()).collect(),
            proof: vec![],
        };
        let raw = a.entries[0].bytes()?;
        let mut data = OLD.to_vec();
        data.extend(postcard::to_allocvec(&(
            manifest,
            vec![(true, raw.as_slice())],
        ))?);
        atomic(&path, &history::protect(&data, true)?)?;
        let (_, entries, graph) = load(&path, &a.scope)?;
        commit(&path, &entries, graph.freeze(a.scope))?;
        let (_, entries, graph) = load(&path, &a.scope)?;
        assert_eq!(graph.heads(), a.graph.heads());
        assert_eq!(entries.len(), 1);
        let p = entries[0].post(&a.scope, a.secret.public(), None)?;
        assert!(p.mine && p.details.editable && p.body == "před aktualizací");
        assert_eq!(*p.image.unwrap(), image);
        assert!(paged(&read(&path, a.scope)?.unwrap()));
        Ok(())
    }
    fn roundtrip(count: usize) -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("archive.dpapi");
        let mut a = room();
        let mut peer = dag::Graph::default();
        for n in [16_383, 16_384, 16_385, count] {
            grow(&mut a, n)?;
            if count == 100_000 {
                a.compact_groups(count)?;
            }
            commit(&path, &[], a.graph.freeze(a.scope))?;
            assert_eq!(a.graph.len(), n);
            let j = a.graph.journal_mut();
            let index = j.proofs.index.lock().unwrap();
            assert!(index.active.len() < BLOCK);
            assert!(
                index
                    .blocks
                    .iter()
                    .all(|b| b.disk.get().is_some() && b.memory.lock().unwrap().is_none())
            );
            drop(index);
            for offset in (peer.len()..n).step_by(dag::PAGE) {
                for node in a.graph.range(offset, dag::PAGE)? {
                    assert!(node.dependencies().all(|h| peer.known(&h)));
                    peer.receive(&a.scope, node)?;
                }
            }
            assert_eq!(a.graph.heads(), peer.heads());
            assert_eq!(a.graph.prefix(n), peer.prefix(n));
            assert_eq!(a.graph.archived(), n / BLOCK * BLOCK);
        }
        let mut reloaded = load(&path, &a.scope)?.2;
        assert_eq!(reloaded.len(), count);
        if count == 100_000 {
            assert_eq!(reloaded.groups.len(), (count - 1) / groups::WIDTH);
            eprintln!(
                "{} events, {} verified groups",
                count,
                reloaded.groups.len()
            );
        }
        assert_eq!(reloaded.heads(), peer.heads());
        assert_eq!(reloaded.prefix(count), peer.prefix(count));
        assert_eq!(reloaded.range(0, 1)?[0].id(), peer.range(0, 1)?[0].id());
        reloaded.append(a.scope, &a.secret, &a.device, event(123456))?;
        assert_eq!(reloaded.len(), count + 1);
        assert_eq!(
            std::fs::read_dir(path.with_extension("dag"))?.count(),
            2 * (count / BLOCK) + a.graph.groups.len()
        );
        forget(&path)?;
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 0);
        Ok(())
    }
    #[test]
    fn former_limit_disk_replay_and_ordered_catchup() -> Result<()> {
        roundtrip(16_400)
    }
    #[test]
    #[ignore = "long signed history stress test"]
    fn signed_100k() -> Result<()> {
        roundtrip(100_000)
    }
    #[test]
    fn missing_corrupt_and_wrong_room_segments_fail_closed() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("archive.dpapi");
        let mut a = room();
        grow(&mut a, BLOCK + 1)?;
        commit(&path, &[], a.graph.freeze(a.scope))?;
        assert!(load(&path, &rand::random()).is_err());
        let file = std::fs::read_dir(path.with_extension("dag"))?
            .flatten()
            .map(|x| x.path())
            .find(|x| x.extension().unwrap() == "seg")
            .unwrap();
        let mut bytes = std::fs::read(&file)?;
        bytes[33] ^= 1;
        std::fs::write(&file, bytes)?;
        assert!(load(&path, &a.scope).is_err());
        std::fs::remove_file(file)?;
        assert!(load(&path, &a.scope).is_err());
        Ok(())
    }
    #[test]
    fn failed_checkpoint_prevents_reuse_and_keeps_committed_history() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("archive.dpapi");
        let mut a = room();
        grow(&mut a, 3)?;
        commit(&path, &[], a.graph.freeze(a.scope))?;
        let mirror = path.with_extension("mirror");
        // Make a single destination unwritable, without exhausting the disk.
        std::fs::remove_file(&mirror)?;
        std::fs::create_dir(&mirror)?;
        let (tx, rx) = stdq::sync_channel(4);
        a.writer = Some(Writer::new(path.clone(), tx)?);
        grow(&mut a, 4)?;
        a.checkpoint();
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(5))?,
            Output::ChatError(_)
        ));
        assert!(!a.writable());
        let raw = a.create("Jan", "nová", &[], None)?;
        assert!(a.insert(raw, Origin::Local).is_err());
        let scope = a.scope;
        drop(a);
        assert!(path.with_extension("dirty").exists());
        assert_eq!(load(&path, &scope)?.2.len(), 3);
        Ok(())
    }
    #[test]
    fn interrupted_switch_mirror_and_rollback() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("archive.dpapi");
        let mut a = room();
        grow(&mut a, 5)?;
        commit(&path, &[], a.graph.freeze(a.scope))?;
        let prior = std::fs::read(&path)?;
        let pin = std::fs::read(path.with_extension("pin"))?;
        let frozen = a.graph.freeze(a.scope);
        grow(&mut a, 7)?;
        commit(&path, &[], frozen)?;
        assert_eq!(load(&path, &a.scope)?.2.len(), 5);
        std::fs::write(path.with_extension("pin"), pin)?;
        assert_eq!(load(&path, &a.scope)?.2.len(), 5);
        commit(&path, &[], a.graph.freeze(a.scope))?;
        std::fs::write(&path, b"torn")?;
        assert_eq!(load(&path, &a.scope)?.2.len(), 7);
        std::fs::write(&path, &prior)?;
        std::fs::write(path.with_extension("mirror"), &prior)?;
        assert!(load(&path, &a.scope).is_err());
        Ok(())
    }
    #[test]
    fn archived_fork_tombstone_revocation_and_offline_branch() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("archive.dpapi");
        let mut a = room();
        let other = SecretKey::from_bytes(&rand::random());
        let mut fork = dag::Graph::default();
        let mut offline = dag::Graph::default();
        grow(&mut a, 2)?;
        for node in a.graph.range(0, 2)? {
            offline.receive(&a.scope, node)?;
        }
        let key = hybrid::Signer::fresh();
        let dev = SecretKey::from_bytes(&rand::random());
        offline.append(a.scope, &key, &dev, event(55555))?;
        a.graph.append(a.scope, &a.secret, &other, event(4))?;
        a.revoke(*other.public().as_bytes())?;
        a.graph.append(
            a.scope,
            &a.secret,
            &a.device,
            dag::Event {
                action: dag::Action::Delete,
                revision: 1,
                ..event(0)
            },
        )?;
        grow(&mut a, BLOCK + 3)?;
        commit(&path, &[], a.graph.freeze(a.scope))?;
        a.graph = load(&path, &a.scope)?.2;
        for node in offline.range(2, 2)? {
            a.graph.receive(&a.scope, node)?;
        }
        assert_eq!(a.graph.heads().len(), 2);
        assert!(a.graph.blocked(a.secret.public(), other.public()));
        assert!(a.graph.stale(a.secret.public(), event(0).target, 99));
        fork.append(a.scope, &a.secret, &a.device, event(50000))?;
        assert!(
            a.graph
                .receive(&a.scope, fork.range(1, 1)?.remove(0))
                .is_err()
        );
        assert_eq!(a.graph.conflicts(), 1);
        let fresh = SecretKey::from_bytes(&rand::random());
        let target = a.device();
        a.graph.append(
            a.scope,
            &a.secret,
            &fresh,
            dag::Event {
                action: dag::Action::Revoke(target),
                target,
                revision: 0,
                payload: [0; 32],
            },
        )?;
        commit(&path, &[], a.graph.freeze(a.scope))?;
        let recovered = load(&path, &a.scope)?.2;
        assert_eq!(recovered.conflicts(), 1);
        assert!(recovered.blocked(a.secret.public(), a.device.public()));
        Ok(())
    }
}
