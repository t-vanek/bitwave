//! One hybrid witness per ordered history response. Repeated author certificates
//! are expanded before checking the exact requested hashes and each signature.
use super::*;

pub(crate) const MAX_REPLY: usize = PAGE_BYTES + hybrid::LEN + 1 + PAGE * 4;
pub(crate) type Rows = Vec<Option<Frame>>;
fn valid(ids: &[Hash]) -> bool {
    (1..=PAGE).contains(&ids.len()) && ids.iter().enumerate().all(|(i, id)| !ids[..i].contains(id))
}
fn manifest(room: Hash, witness: Hash, ids: &[Hash], lengths: &[u8]) -> Result<Vec<u8>> {
    Ok(postcard::to_allocvec(&(
        b"BitWave/archive-page/1",
        room,
        witness,
        ids,
        lengths,
    ))?)
}

// A page dictionary is scoped to one signed response. Slots without an
// object are represented by zero lengths, exactly as in the original format.
type Stripped<'a> = (bool, &'a [u8], Vec<Vote>);
const PACKED: u8 = 128;
fn packed(rows: &[Option<Frame>]) -> Result<Option<Vec<u8>>> {
    let mut nodes = Vec::new();
    let mut stripped = Vec::new();
    for row in rows.iter().flatten() {
        let (doc, mut votes) = if let Some(bytes) = row.strip_prefix(BUNDLE) {
            let (pair, rest) = postcard::take_from_bytes::<(&[u8], Vec<Vote>)>(bytes)?;
            ensure!(rest.is_empty() && pair.1.len() <= reactions::LIMIT);
            pair
        } else {
            (row.as_slice(), vec![])
        };
        let mut linked = false;
        let mut data = doc;
        if let Some(raw) = doc.strip_prefix(V4) {
            let (n, tail) = postcard::take_from_bytes::<dag::Node>(raw)?;
            if n.grouped() {
                linked = true;
                nodes.push(n);
                data = tail;
            }
        }
        for vote in &mut votes {
            if let Some(n) = vote.proof()?
                && n.grouped()
            {
                nodes.push(n);
                vote.signature.clear();
            }
        }
        stripped.push((linked, data, votes));
    }
    if nodes.len() < 2 {
        return Ok(None);
    }
    let dict = dag::Node::dictionary(&mut nodes)?;
    Ok(Some(postcard::to_allocvec(&(dict, nodes, stripped))?))
}
fn expand_page(bytes: &[u8], expected: usize) -> Result<Vec<u8>> {
    type Packet<'a> = (Vec<Vec<u8>>, Vec<dag::Node>, Vec<Stripped<'a>>);
    let ((dict, mut nodes, rows), tail) = postcard::take_from_bytes::<Packet<'_>>(bytes)?;
    ensure!(tail.is_empty() && rows.len() <= PAGE && nodes.len() <= PAGE * (1 + reactions::LIMIT));
    dag::Node::undict(&mut nodes, &dict)?;
    ensure!(nodes.iter().all(dag::Node::grouped));
    let mut next = nodes.into_iter();
    let mut data = Vec::with_capacity(expected);
    for (linked, body, mut votes) in rows {
        ensure!(votes.len() <= reactions::LIMIT && body.len() <= MAX);
        let doc = if linked {
            let n = next.next().context("Chybí důkaz zprávy.")?;
            [V4, &postcard::to_allocvec(&n)?, body].concat()
        } else {
            body.to_vec()
        };
        for vote in &mut votes {
            if vote.signature.is_empty() {
                vote.set_proof(&next.next().context("Chybí důkaz reakce.")?)?;
            }
        }
        if votes.is_empty() {
            data.extend(doc)
        } else {
            data.extend(BUNDLE);
            data.extend(postcard::to_allocvec(&(doc, votes))?);
        }
        ensure!(data.len() <= expected);
    }
    ensure!(data.len() == expected && next.next().is_none());
    Ok(data)
}
fn seal(key: &hybrid::Signer, room: Hash, ids: &[Hash], rows: &[Option<Frame>]) -> Result<Frame> {
    ensure!(valid(ids) && !rows.is_empty() && rows.len() <= ids.len());
    let mut lengths = vec![rows.len() as u8];
    let mut total = 0;
    for (row, id) in rows.iter().zip(ids) {
        let size = if let Some(row) = row {
            ensure!(!row.is_empty() && row.len() <= MAX && digest(row) == *id);
            row.len()
        } else {
            0
        };
        total += size;
        ensure!(total <= PAGE_BYTES);
        lengths.extend_from_slice(&(size as u32).to_le_bytes());
    }
    if let Some(payload) = packed(rows)?
        && payload.len() + 32 < total
    {
        lengths[0] |= PACKED;
        lengths.extend(digest(&payload));
        let mut bytes = key.sign(&manifest(room, *key.public().as_bytes(), ids, &lengths)?)?;
        bytes.extend(lengths);
        bytes.extend(payload);
        return Ok(Arc::new(bytes));
    }
    let mut bytes = key.sign(&manifest(room, *key.public().as_bytes(), ids, &lengths)?)?;
    bytes.reserve(lengths.len() + total);
    bytes.extend(lengths);
    for row in rows.iter().flatten() {
        bytes.extend_from_slice(row);
    }
    Ok(Arc::new(bytes))
}

pub(crate) fn open(room: Hash, witness: Hash, ids: &[Hash], bytes: Vec<u8>) -> Result<Rows> {
    ensure!(valid(ids) && bytes.len() > hybrid::LEN && bytes.len() <= MAX_REPLY);
    let (signature, rest) = bytes.split_at(hybrid::LEN);
    let packed = rest[0] & PACKED != 0;
    let n = (rest[0] & !PACKED) as usize;
    ensure!((1..=ids.len()).contains(&n) && rest.len() > 4 * n);
    let table = 1 + 4 * n;
    let offset = table + if packed { 32 } else { 0 };
    ensure!(rest.len() >= offset);
    let (header, mut body) = rest.split_at(offset);
    let lengths = &header[..table];
    ensure!(body.len() <= PAGE_BYTES);
    hybrid::verify(
        EndpointId::from_bytes(&witness)?,
        &manifest(room, witness, ids, header)?,
        signature,
    )?;
    let expanded;
    if packed {
        ensure!(digest(body) == header[table..]);
        let total = lengths[1..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|v| u32::from_le_bytes(*v) as u64)
            .sum::<u64>();
        ensure!(total <= PAGE_BYTES as u64);
        expanded = expand_page(body, total as usize)?;
        body = &expanded;
    }
    let mut rows = Vec::with_capacity(n);
    for (len, id) in lengths[1..].as_chunks::<4>().0.iter().zip(ids) {
        let size = u32::from_le_bytes(*len) as usize;
        if size == 0 {
            rows.push(None);
            continue;
        }
        ensure!(size <= MAX && size <= body.len());
        let (data, tail) = body.split_at(size);
        body = tail;
        ensure!(digest(data) == *id);
        let b = Bundle::parse(&room, data)?;
        let requires_trust = (!b.doc.hybrid && *b.doc.message.author.as_bytes() != witness)
            || b.votes
                .values()
                .any(|v| !v.hybrid() && *v.author.as_bytes() != witness);
        if requires_trust && !identity::trusted(room, witness) {
            // Withhold only this legacy slot. Other independently verified
            // hybrid records on the same page can still be synchronized.
            rows.push(None);
            continue;
        }
        if !b.doc.message.image.is_empty() {
            crate::picture::decode(b.doc.message.image)?;
        }
        rows.push(Some(Arc::new(data.to_vec())));
    }
    ensure!(body.is_empty());
    Ok(rows)
}

pub(crate) struct Response {
    room: Hash,
    key: hybrid::Signer,
    ids: Vec<Hash>,
    entries: Vec<Option<Entry>>,
    pub size: usize,
}
impl Response {
    #[cfg(test)]
    pub(crate) fn encode(self) -> Result<Frame> {
        Ok(self.encode_report()?.0)
    }
    pub(crate) fn encode_report(self) -> Result<(Frame, Vec<crate::net::receipts::Revision>)> {
        let mut sent = Vec::new();
        let mut rows = vec![];
        for (entry, id) in self.entries.into_iter().zip(&self.ids) {
            let row = entry.and_then(|e| {
                let raw = e.requested(self.room, *id).ok()?;
                if e.mine && !e.deleted {
                    sent.push(crate::net::receipts::Revision {
                        stamp: e.stamp,
                        id: e.id,
                        payload: e.meta.payload,
                    });
                }
                Some(raw)
            });
            rows.push(row);
        }
        Ok((seal(&self.key, self.room, &self.ids, &rows)?, sent))
    }
}
impl Entry {
    fn requested(&self, room: Hash, id: Hash) -> Result<Frame> {
        let bytes = self.bytes()?;
        if self.hash == id {
            return Ok(bytes);
        }
        // A live image may have gained reactions since its announcement.
        ensure!(self.document == id);
        let packet = Bundle::parse(&room, &bytes)?;
        Ok(Arc::new(packet.raw.to_vec()))
    }
}
impl Archive {
    #[cfg(test)]
    pub fn response(&self, ids: Vec<Hash>) -> Result<Response> {
        self.room_response(ids,&custom::Board::default())
    }
    pub fn room_response(&self,ids:Vec<Hash>,board:&custom::Board)->Result<Response>{
        ensure!(valid(&ids));
        let mut entries = vec![];
        let mut size = 0;
        for id in &ids {
            let entry = self
                .entries
                .iter()
                .find(|e| e.hash == *id || e.document == *id)
                .filter(|e|!board.hidden(*e.author.as_bytes(),e.id));
            let len = entry.map_or(0, |e| e.size);
            if size + len > PAGE_BYTES {
                break;
            }
            size += len;
            entries.push(entry.cloned());
        }
        Ok(Response {
            room: self.scope,
            key: self.secret.clone(),
            ids,
            entries,
            size,
        })
    }
    #[cfg(test)]
    pub fn seal_history(&self, id: Hash, frame: Frame) -> Result<Frame> {
        seal(&self.secret, self.scope, &[id], &[Some(frame)])
    }
    #[cfg(test)]
    pub fn get(&self, hash: &Hash) -> Option<Frame> {
        self.entries
            .iter()
            .find(|e| e.hash == *hash || e.document == *hash)?
            .requested(self.scope, *hash)
            .ok()
    }
}
#[cfg(test)]
pub(super) fn open_history(scope: Hash, witness: Hash, id: Hash, bytes: Vec<u8>) -> Result<Frame> {
    open(scope, witness, &[id], bytes)?
        .pop()
        .flatten()
        .context("Chybí zpráva.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_manifest_binds_order_room_witness_and_every_object() -> Result<()> {
        let mut a = Archive::new(&Ticket(rand::random(), Route::Dht));
        for n in 0..PAGE {
            let raw = a.create("Eva", &format!("Položka {n}"), &[], None)?;
            a.insert(raw, Origin::Local)?;
        }
        let ids = a.ids();
        let reply = a.response(ids.clone())?.encode()?;
        let read = |data: Vec<u8>| open(a.scope, a.public(), &ids, data);
        let rows = read((*reply).clone())?;
        assert_eq!(rows.len(), PAGE);
        for (row, id) in rows.iter().zip(&ids) {
            assert_eq!(row, &a.get(id));
        }
        let bodies = rows.iter().flatten().map(|r| r.len()).sum::<usize>();
        let old = bodies + PAGE * hybrid::LEN;
        assert_eq!(reply.len(), bodies + hybrid::LEN + 1 + 4 * PAGE);
        eprintln!(
            "{} objects with witnesses, v1 {} B, v2 {} B",
            PAGE,
            old,
            reply.len()
        );
        let mut swap = ids.clone();
        swap.swap(1, 2);
        assert!(open(a.scope, a.public(), &swap, (*reply).clone()).is_err());
        assert!(
            open(
                a.scope,
                *hybrid::Signer::fresh().public().as_bytes(),
                &ids,
                (*reply).clone()
            )
            .is_err()
        );
        assert!(open(rand::random(), a.public(), &ids, (*reply).clone()).is_err());
        for pos in [
            0,
            hybrid::LEN - 1,
            hybrid::LEN,
            hybrid::LEN + 1,
            reply.len() - 1,
        ] {
            let mut bad = (*reply).clone();
            bad[pos] ^= 1;
            assert!(read(bad).is_err());
        }
        let mut extra = (*reply).clone();
        extra.push(0);
        assert!(read(extra).is_err());
        assert!(read(reply[..reply.len() - 1].to_vec()).is_err());
        assert!(a.response(vec![ids[0]; 2]).is_err());
        assert!(a.response(vec![]).is_err());
        let mut too_many = ids.clone();
        too_many.push(rand::random());
        assert!(a.response(too_many).is_err());
        // A valid relay witness cannot stand in for the original author.
        let mut changed = (*a.get(&ids[0]).unwrap()).clone();
        *changed.last_mut().unwrap() ^= 1;
        let h = digest(&changed);
        let sealed = seal(&a.secret, a.scope, &[h], &[Some(Arc::new(changed))])?;
        assert!(open(a.scope, a.public(), &[h], (*sealed).clone()).is_err());
        Ok(())
    }
    #[test]
    fn archived_classical_slot_requires_trust_even_on_a_signed_page() -> Result<()> {
        let mut a = Archive::new(&Ticket(rand::random(), Route::Dht));
        let old = SecretKey::from_bytes(&rand::random());
        let m = Message {
            author: old.public(),
            stamp: now(),
            nonce: rand::random(),
            name: "Jan",
            text: "Archiv",
            image: &[],
        };
        let payload = [DOMAIN, &a.scope, &postcard::to_allocvec(&m)?].concat();
        let legacy = Arc::new([old.sign(&payload).to_bytes().as_slice(), &payload].concat());
        let new = a.create("Eva", "Nová", &[], None)?;
        let ids = [digest(&legacy), digest(&new)];
        let page = seal(&a.secret, a.scope, &ids, &[Some(legacy), Some(new.clone())])?;
        assert_eq!(
            open(a.scope, a.public(), &ids, (*page).clone())?,
            vec![None, Some(new)]
        );
        Ok(())
    }
    #[test]
    fn transfer_caps_large_pages_and_marks_unavailable_slots() -> Result<()> {
        let mut a = Archive::new(&Ticket(rand::random(), Route::Dht));
        let mut picture = crate::picture::fixture(false);
        picture.resize(2_200_000, 0);
        let mut ids = vec![rand::random()];
        for name in ["první", "druhý"] {
            let raw = a.create("Eva", name, &picture, None)?;
            ids.push(digest(&raw));
            a.insert(raw, Origin::Local)?;
        }
        let r = a.response(ids.clone())?.encode()?;
        assert!(r.len() < MAX_REPLY);
        let received = open(a.scope, a.public(), &ids, (*r).clone())?;
        assert_eq!(received.len(), 2);
        assert!(received[0].is_none() && received[1].is_some());
        assert!(open(a.scope, a.public(), &ids[..2], (*r).clone()).is_err());
        Ok(())
    }
}
