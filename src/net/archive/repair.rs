//! Only request exact IDs committed locally before the damage. Never adopt a
//! peer's checkpoint. Discard partial state until complete signature replay.
use super::*;

// The authenticated ID vector stays unchanged. A repair hint restores the
// local representation from either kind of peer. Never trust it until the
// entire reconstructed segment matches the original checkpoint digest.
const INDEX4: &[u8] = b"BitWave/repair/4\0";
#[derive(Serialize, Deserialize)]
struct Hint {
    refs: Vec<(u16, [u8; 3])>,
    stamps: Vec<u8>,
}
pub(super) fn save_hint(
    file: &Path,
    desc: &Descriptor,
    nodes: &[Node],
    stamps: &[u8],
) -> Result<()> {
    let refs = nodes
        .iter()
        .enumerate()
        .filter_map(|(i, n)| n.disk_ref().map(|r| (i as u16, r)))
        .collect();
    let ids = read_index(file, desc)?;
    let hint = Hint {
        refs,
        stamps: stamps.to_vec(),
    };
    let raw = [INDEX4, &postcard::to_allocvec(&(ids, hint))?].concat();
    if raw.len() < BLOCK_BYTES as usize {
        atomic(
            &file.with_extension("idx"),
            &history::protect(&hybrid::pack(&raw)?, true)?,
        )?;
    }
    Ok(())
}
fn index_and_hint(path: &Path, desc: &Descriptor) -> Result<(Vec<Hash>, Option<Hint>)> {
    let file = path.with_extension("idx");
    ensure!(file.metadata()?.len() < BLOCK_BYTES + 65536);
    let bytes = hybrid::unpack(
        history::protect(&std::fs::read(file)?, false)?,
        BLOCK_BYTES as usize,
    )?;
    let (ids, hint) = if let Some(rest) = bytes.strip_prefix(INDEX4) {
        let ((ids, hint), tail) = postcard::take_from_bytes::<(Vec<Hash>, Hint)>(rest)?;
        ensure!(tail.is_empty() && hint.refs.len() <= BLOCK);
        (ids, Some(hint))
    } else {
        ensure!(digest(&bytes) == desc.index_hash);
        (postcard::from_bytes(&bytes)?, None)
    };
    ensure!(
        ids.len() == BLOCK && digest(&postcard::to_allocvec(&ids)?) == desc.index_hash,
        "Poškozený index segmentu."
    );
    Ok((ids, hint))
}
pub(super) fn read_index(path: &Path, desc: &Descriptor) -> Result<Vec<Hash>> {
    Ok(index_and_hint(path, desc)?.0)
}
struct Missing {
    index: usize,
    desc: Descriptor,
    ids: Vec<Hash>,
    hint: Option<Hint>,
}
type Replayed = Result<(Option<SecretKey>, Snapshot, dag::Graph)>;
pub(in crate::net::archive) struct Repair {
    path: PathBuf,
    room: Hash,
    blocked: Vec<Signer>,
    parts: VecDeque<Missing>,
    groups: VecDeque<groups::Stamp>,
    nodes: HashMap<Hash, Node>,
    checking: Option<stdq::Receiver<Replayed>>,
}
impl Repair {
    pub fn plan(path: &Path, room: Hash) -> Result<Self> {
        let data = read(path, room)?.context("Chybí archiv.")?;
        let data = manifest_bytes(&data).context("Chybí kontrolní bod.")?;
        let ((manifest, _), rest) = postcard::take_from_bytes::<(Manifest, Records<'_>)>(data)?;
        ensure!(manifest.state.room == room);
        let (stamps, rest) = groups::split(rest, room)?;
        let dir = path.with_extension("dag");
        let groups: VecDeque<_> = stamps.into_iter().filter(|s| !s.intact(&dir)).collect();
        names::Names::decode(&room, rest)?;
        let mut parts = VecDeque::new();
        for (index, desc) in manifest.blocks.into_iter().enumerate() {
            let file = block_path(path, &desc);
            if read_segment(&file, &desc).is_err() {
                let (ids, hint) = index_and_hint(&file, &desc)?;
                parts.push_back(Missing {
                    index,
                    desc,
                    ids,
                    hint,
                });
            }
        }
        ensure!(!parts.is_empty() || !groups.is_empty());
        let mut blocked = manifest.state.revoked;
        blocked.extend(manifest.proof.iter().map(Node::signer));
        Ok(Self {
            path: path.to_owned(),
            room,
            blocked,
            parts,
            groups,
            nodes: HashMap::new(),
            checking: None,
        })
    }
    pub fn blocked(&self, signer: Signer) -> bool {
        self.blocked.contains(&signer)
    }
    pub fn remaining(&self) -> usize {
        self.groups.len() * groups::WIDTH + self.parts.len() * BLOCK - self.nodes.len()
    }
    fn ids(&self) -> &[Hash] {
        if let Some(g) = self.groups.front() {
            return g.ids();
        }
        self.parts.front().map_or(&[], |m| &m.ids)
    }
    pub fn request(&self) -> Vec<Hash> {
        self.ids()
            .iter()
            .filter(|h| !self.nodes.contains_key(*h))
            .take(dag::PAGE)
            .copied()
            .collect()
    }
    pub fn accept(&mut self, requested: &[Hash], nodes: Vec<Node>) -> Result<()> {
        if self.ids().is_empty() {
            return Ok(());
        }
        for node in nodes {
            let id = node.id();
            if !requested.contains(&id) || !self.ids().contains(&id) || self.nodes.contains_key(&id)
            {
                continue;
            }
            node.check(&self.room)?;
            self.nodes.insert(id, node);
        }
        if self.nodes.len() != self.ids().len() {
            return Ok(());
        }
        if let Some(g) = self.groups.front() {
            let recovered = g.recover(&self.path.with_extension("dag"), &self.nodes);
            self.nodes.clear();
            recovered?;
            self.groups.pop_front();
        } else if let Some(m) = self.parts.front() {
            let file = block_path(&self.path, &m.desc);
            let restored = (|| -> Result<Vec<u8>> {
                if let Some(hint) = &m.hint {
                    let mut nodes: Vec<_> = m.ids.iter().map(|id| self.nodes[id].clone()).collect();
                    for &(i, reference) in &hint.refs {
                        ensure!((i as usize) < BLOCK);
                        nodes[i as usize].set_disk_ref(reference)?;
                    }
                    let mut bytes = COMPACT.to_vec();
                    bytes.extend(postcard::to_allocvec(&(self.room, m.index as u64, nodes))?);
                    bytes.extend(&hint.stamps);
                    if bytes.len() <= BLOCK_BYTES as usize
                        && decode_segment(&file, &m.desc, bytes.clone()).is_ok()
                    {
                        return Ok(bytes);
                    }
                }
                let rows: Vec<_> = m.ids.iter().map(|id| (*id, &self.nodes[id])).collect();
                let mut data = SEG.to_vec();
                data.extend(postcard::to_allocvec(&(self.room, m.index as u64, rows))?);
                ensure!(digest(&data) == m.desc.hash && data.len() as u64 == m.desc.bytes);
                Ok(data)
            })();
            self.nodes.clear();
            atomic(&file, &history::protect(&hybrid::pack(&restored?)?, true)?)?;
            read_segment(&file, &m.desc)?;
            self.parts.pop_front();
        }
        self.nodes.clear();
        if self.parts.is_empty() && self.groups.is_empty() {
            let (tx, rx) = stdq::sync_channel(1);
            let path = self.path.clone();
            let room = self.room;
            std::thread::Builder::new()
                .name("dag-replay".into())
                .spawn(move || {
                    let _ = tx.send(load(&path, &room));
                })?;
            self.checking = Some(rx);
        }
        Ok(())
    }
    pub fn poll(&mut self) -> Result<Option<(Snapshot, dag::Graph)>> {
        let Some(rx) = &self.checking else {
            return Ok(None);
        };
        match rx.try_recv() {
            Ok(result) => {
                self.checking = None;
                let (_, entries, graph) = result?;
                Ok(Some((entries, graph)))
            }
            Err(stdq::TryRecvError::Empty) => Ok(None),
            Err(_) => {
                self.checking = None;
                bail!("Ověření archivu bylo přerušeno.")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_repair_then_full_replay() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("archive.dpapi");
        let mut a = Archive::new(&Ticket(rand::random(), Route::Dht));
        a.seed(BLOCK + 11);
        let source = a.graph.snapshot();
        commit(&file, &[], a.graph.freeze(a.scope))?;
        let path = std::fs::read_dir(file.with_extension("dag"))?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().unwrap() == "seg")
            .unwrap();
        std::fs::write(&path, b"damaged")?;
        assert!(load(&file, &a.scope).is_err());
        let mut plan = Repair::plan(&file, a.scope)?;
        plan.accept(&plan.request(), vec![(*source[BLOCK]).clone()])?;
        assert_eq!(plan.remaining(), BLOCK);
        for page in source[..BLOCK].chunks(dag::PAGE) {
            plan.accept(
                &plan.request(),
                page.iter().map(|n| (**n).clone()).collect(),
            )?;
        }
        let (_, _, restored) = plan
            .checking
            .take()
            .unwrap()
            .recv_timeout(Duration::from_secs(30))??;
        assert_eq!(restored.heads(), a.graph.heads());
        assert_eq!(restored.len(), a.graph.len());
        Ok(())
    }
}
