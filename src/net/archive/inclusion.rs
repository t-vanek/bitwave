//! Public inclusion witnesses for the fixed-width author tree. The first
//! PUBLIC_END bytes are always the original commitment, even after pruning.
use super::*;
const MARK: &[u8] = b"BitWave/inclusion/1\0";
const LEVELS: usize = WIDTH.trailing_zeros() as usize;
const PATH: usize = 1 + LEVELS * 32;
const START: usize = hybrid::PUBLIC_END + MARK.len();
const END: usize = START + PATH;
const LEN: usize = END + 64 + hybrid::ML + 64;
const REF: usize = 64 + 2 + PATH;
const _: () = assert!(WIDTH == 32 && WIDTH.is_power_of_two());
fn leaf(id: Hash) -> Hash {
    digest(&[&[0][..], &id].concat())
}
fn branch(left: Hash, right: Hash) -> Hash {
    digest(&[&[1][..], &left, &right].concat())
}
fn statement(room: Hash, signer: Signer, first: u64, root: Hash) -> Result<Vec<u8>> {
    Ok(postcard::to_allocvec(&(
        b"BitWave/author-group/1",
        room,
        signer,
        first,
        WIDTH as u8,
        root,
    ))?)
}
impl Plan {
    pub(super) fn tree(&self, mut i: usize) -> (Hash, [Hash; LEVELS]) {
        let mut layer = self.ids.map(leaf);
        let mut proof = [[0; 32]; LEVELS];
        let mut n = WIDTH;
        for sibling in &mut proof {
            *sibling = layer[i ^ 1];
            n /= 2;
            for j in 0..n {
                layer[j] = branch(layer[2 * j], layer[2 * j + 1]);
            }
            i /= 2;
        }
        (layer[0], proof)
    }
    pub(super) fn payload(&self) -> Result<Vec<u8>> {
        statement(self.room, self.signer, self.first, self.root())
    }
    pub(super) fn encode_member(
        &self,
        cert: &Certificate,
        ed: &[u8],
        slot: usize,
    ) -> Result<Vec<u8>> {
        ensure!(
            slot < WIDTH
                && ed.len() == 64
                && cert.signature.len() == hybrid::LEN
                && cert.device_sig.len() == 64
        );
        let (root, path) = self.tree(slot);
        ensure!(root == cert.root);
        let mut sig = Vec::with_capacity(LEN);
        sig.extend(ed);
        sig.extend(&cert.signature[64..hybrid::PUBLIC_END]);
        sig.extend(MARK);
        sig.push(slot as u8);
        for hash in path {
            sig.extend(hash);
        }
        sig.extend(&cert.signature[..64]);
        sig.extend(&cert.signature[hybrid::PUBLIC_END..]);
        sig.extend(&cert.device_sig);
        Ok(sig)
    }
}
impl Node {
    pub(in crate::net::archive::dag) fn dictionary_ref(&self) -> bool {
        self.author_sig.len() == REF
    }
    pub(in crate::net::archive) fn grouped(&self) -> bool {
        self.author_sig.len() == LEN && self.author_sig[hybrid::PUBLIC_END..START] == *MARK
    }
    pub(in crate::net::archive::dag) fn check_author(&self, pin: bool) -> Result<()> {
        let h = &self.header;
        let body = Self::marked(h, self.marker()?)?;
        let sig = &self.author_sig;
        if !self.grouped() {
            if pin {
                return hybrid::stored(h.author, &body, sig);
            }
            if sig.len() == 64 {
                return Ok(());
            }
            return hybrid::verify_pair(h.author, &body, sig);
        }
        ensure!(self.post_target().is_some() && h.device != h.author);
        let slot = sig[START] as usize;
        ensure!(slot < WIDTH && h.sequence >= slot as u64 + 2);
        let first = h.sequence - slot as u64;
        ensure!(first.checked_add((WIDTH - 1) as u64).is_some());
        hybrid::check_member_ed(h.author, &body, &sig[..hybrid::PUBLIC_END])?;
        let mut hash = leaf(self.id());
        for (depth, bytes) in sig[START + 1..END]
            .as_chunks::<32>()
            .0
            .iter()
            .copied()
            .enumerate()
        {
            let sibling = bytes;
            hash = if (slot >> depth) & 1 == 0 {
                branch(hash, sibling)
            } else {
                branch(sibling, hash)
            };
        }
        let payload = statement(h.room, self.signer(), first, hash)?;
        let device = &sig[LEN - 64..];
        h.device
            .verify(&payload, &Signature::from_bytes(device.try_into()?))?;
        let cert = [
            &sig[END..END + 64],
            &sig[64..hybrid::PUBLIC_END],
            &sig[END + 64..LEN - 64],
        ]
        .concat();
        if pin {
            hybrid::verify(h.author, &payload, &cert)
        } else {
            hybrid::verify_pair(h.author, &payload, &cert)
        }
    }
    // Only the already-admitted prefix is available during ordered replay.
    // Validate every left subtree and enforce alignment with device boundaries.
    pub(in crate::net::archive::dag) fn check_position(&self, book: &Book) -> Result<()> {
        if !self.grouped() {
            return Ok(());
        }
        let prefix = book
            .pending
            .get(&self.signer())
            .map_or(&[][..], Vec::as_slice);
        let i = self.author_sig[START] as usize;
        ensure!(i == prefix.len() && i < WIDTH);
        for (depth, bytes) in self.author_sig[START + 1..END]
            .as_chunks::<32>()
            .0
            .iter()
            .copied()
            .enumerate()
        {
            let span = 1 << depth;
            if i & span == 0 {
                continue;
            }
            let end = i & !(span - 1);
            let mut hashes: Vec<_> = prefix[end - span..end].iter().map(|x| leaf(x.0)).collect();
            while hashes.len() > 1 {
                hashes = hashes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| branch(p[0], p[1]))
                    .collect();
            }
            ensure!(bytes == hashes[0]);
        }
        Ok(())
    }
    // Repeated certificates are sent once per bounded DAG page / backup chunk.
    // References never reach the graph, cache, or author verification.
    pub(in crate::net::archive) fn dictionary(nodes: &mut [Node]) -> Result<Vec<Vec<u8>>> {
        let mut records = Vec::new();
        for n in nodes.iter_mut().filter(|n| n.grouped()) {
            let s = &n.author_sig;
            let cert = [&s[64..START], &s[END..]].concat();
            let index = records.iter().position(|v| *v == cert).unwrap_or_else(|| {
                records.push(cert);
                records.len() - 1
            });
            n.author_sig = [
                &s[..64],
                &u16::try_from(index)?.to_le_bytes(),
                &s[START..END],
            ]
            .concat();
        }
        Ok(records)
    }
    pub(in crate::net::archive) fn undict(nodes: &mut [Node], records: &[Vec<u8>]) -> Result<()> {
        ensure!(records.len() <= nodes.len());
        let mut used = vec![false; records.len()];
        for n in nodes.iter_mut().filter(|n| n.author_sig.len() == REF) {
            let s = &n.author_sig;
            let index = u16::from_le_bytes(s[64..66].try_into()?) as usize;
            ensure!(index < records.len());
            used[index] = true;
            let rec = &records[index];
            ensure!(rec.len() == LEN - PATH - 64);
            n.author_sig = [&s[..64], &rec[..START - 64], &s[66..], &rec[START - 64..]].concat();
            ensure!(n.grouped());
        }
        ensure!(used.into_iter().all(|v| v));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn assurance_reference_tree_all_paths() {
        // Independent, recursive RFC 9162 MTH/PATH reference using Python
        // hashlib. The second vector is SHA256 of all 32 bottom-up paths
        // concatenated in increasing slot order, with no length prefixes.
        let key = SecretKey::from_bytes(&[5; 32]);
        let plan = Plan {
            room: [0; 32],
            signer: (key.public(), SecretKey::from_bytes(&[6; 32]).public()),
            first: 2,
            ids: std::array::from_fn(|i| [i as u8; 32]),
        };
        let mut paths = Vec::new();
        for i in 0..WIDTH {
            let (root, siblings) = plan.tree(i);
            assert_eq!(
                root,
                [
                    204, 131, 112, 153, 148, 87, 203, 13, 5, 190, 209, 15, 255, 183, 178, 98, 239,
                    107, 30, 86, 122, 26, 221, 246, 88, 207, 176, 1, 4, 149, 219, 24
                ]
            );
            assert_eq!(siblings.len(), 5);
            for h in siblings {
                paths.extend(h);
            }
        }
        assert_eq!(paths.len(), 5120);
        assert_eq!(
            digest(&paths),
            [
                23, 18, 212, 101, 224, 77, 77, 163, 218, 148, 107, 169, 181, 9, 15, 60, 160, 118,
                201, 73, 140, 139, 71, 171, 130, 106, 10, 49, 236, 139, 13, 185
            ]
        );
    }
    #[test]
    fn inclusion_all_slots_and_dictionary() -> Result<()> {
        let mut a = Archive::new(&Ticket(rand::random(), Route::Dht));
        a.seed(WIDTH);
        assert_eq!(a.compact_groups(1)?, 1);
        let group = a.graph.groups.snapshot().pop().unwrap();
        let mut nodes = a.graph.range(1, WIDTH)?;
        let mut replica = Graph::default();
        replica.receive(&a.scope, a.graph.range(0, 1)?.remove(0))?;
        for (i, n) in nodes.iter_mut().enumerate() {
            let id = n.id();
            group.convert(n, i)?;
            n.check(&a.scope)?;
            ensure!(id == n.id() && n.grouped());
            for at in [
                0,
                64,
                hybrid::PUBLIC_END - 1,
                START,
                START + 1,
                END - 1,
                END,
                END + 64,
                LEN - 1,
            ] {
                let mut bad = n.clone();
                bad.author_sig[at] ^= 1;
                assert!(
                    bad.check(&a.scope).is_err(),
                    "unexpected acceptance at {at}"
                );
            }
            let mut short = n.clone();
            short.author_sig.truncate(hybrid::LEN);
            assert!(short.check(&a.scope).is_err());
            let mut changed = n.clone();
            changed.header.event.payload[0] ^= 1;
            assert!(changed.check(&a.scope).is_err());
            assert!(n.check(&[0; 32]).is_err());
        }
        let page = nodes[..PAGE].to_vec();
        let size = postcard::to_allocvec(&page)?.len();
        let batch = a.seal_page(page)?;
        let wire = postcard::to_allocvec(&batch)?;
        assert!(wire.len() * 3 < size && wire.len() < CONTROL_MAX);
        let mut bad = batch.clone();
        bad.certificates[0][0] ^= 1;
        assert!(bad.preverify(a.scope).is_err());
        for page in nodes.chunks(PAGE) {
            let batch = a.seal_page(page.to_vec())?;
            batch.preverify(a.scope)?;
            for n in batch.open(a.scope, a.public())? {
                replica.receive(&a.scope, n)?;
            }
        }
        assert_eq!(a.graph.heads(), replica.heads());
        assert_eq!(a.graph.prefix(a.graph.len()), replica.prefix(replica.len()));
        Ok(())
    }
}
