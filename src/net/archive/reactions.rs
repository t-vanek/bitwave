use super::*;

pub(super) const LIMIT: usize = 32;
const NODE: &[u8] = b"BitWave/vote-node/1\0";
const DOMAIN_VOTE: &[u8] = b"WaveRoom/reactions/v1\0";

// Each participant independently replaces their own emoji set. Keep zero
// masks too, otherwise an older replica could undo the last removal.
#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Vote {
    pub author: EndpointId,
    pub version: u64,
    pub bits: u32,
    extra: Vec<String>,
    pub(super) signature: Vec<u8>,
}
impl Vote {
    pub fn hybrid(&self) -> bool {
        self.signature.len() >= hybrid::LEN
    }
    pub(super) fn proof(&self) -> Result<Option<dag::Node>> {
        if self.signature.len() <= hybrid::LEN {
            return Ok(None);
        }
        let data = self
            .signature
            .strip_prefix(NODE)
            .context("Chybí podpis reakce.")?;
        let (node, tail) = postcard::take_from_bytes::<dag::Node>(data)?;
        ensure!(tail.is_empty() && node.hybrid() && postcard::to_allocvec(&node)? == data);
        Ok(Some(node))
    }
    pub(super) fn set_proof(&mut self, node: &dag::Node) -> Result<()> {
        self.signature = [NODE, &postcard::to_allocvec(node)?].concat();
        Ok(())
    }
    pub(super) fn event(&self, scope: &Hash, id: &Hash) -> Result<dag::Event> {
        Ok(dag::Event {
            action: dag::Action::Reactions,
            target: *id,
            revision: self.version,
            payload: digest(&[NODE, &self.payload(scope, id)?].concat()),
        })
    }
    fn payload(&self, scope: &Hash, id: &Hash) -> Result<Vec<u8>> {
        Ok(postcard::to_allocvec(&(
            DOMAIN_VOTE,
            scope,
            id,
            self.author,
            self.version,
            self.bits,
            &self.extra,
        ))?)
    }
    fn check(&self, scope: &Hash, id: &Hash) -> Result<()> {
        ensure!(
            self.version > 0
                && self.extra.len() <= 4
                && self.extra.windows(2).all(|pair| pair[0] < pair[1])
        );
        ensure!(
            self.extra
                .iter()
                .all(|e| crate::emoji::valid(e) && crate::emoji::quick(e).is_none())
        );
        if let Some(node) = self.proof()? {
            node.verify_document(scope, self.author, &self.event(scope, id)?)?;
        } else {
            hybrid::stored(self.author, &self.payload(scope, id)?, &self.signature)?;
        }
        Ok(())
    }
    pub fn toggle(key: &hybrid::Signer, prev: Option<&Self>, emoji: &str) -> Result<Self> {
        ensure!(crate::emoji::valid(emoji), "Vyber jedno emoji.");
        let mut bits = prev.map_or(0, |p| p.bits);
        let mut extra = prev.map_or_else(Vec::new, |p| p.extra.clone());
        if let Some(i) = crate::emoji::quick(emoji) {
            bits ^= 1 << i;
        } else {
            match extra.binary_search_by(|s| s.as_str().cmp(emoji)) {
                Ok(i) => {
                    extra.remove(i);
                }
                Err(i) => {
                    ensure!(
                        extra.len() < 4,
                        "U jedné zprávy můžeš mít čtyři další emoji mimo rychlou nabídku."
                    );
                    extra.insert(i, emoji.to_owned());
                }
            }
        }
        let v = Self {
            author: key.public(),
            version: prev
                .map_or(0, |p| p.version)
                .checked_add(1)
                .context("Limit reakcí")?,
            bits,
            extra,
            signature: vec![],
        };
        Ok(v)
    }
}
pub(super) struct Bundle<'a> {
    pub raw: &'a [u8],
    pub doc: Document<'a>,
    pub votes: BTreeMap<EndpointId, Vote>,
}
impl<'a> Bundle<'a> {
    pub fn parse(scope: &Hash, data: &'a [u8]) -> Result<Self> {
        ensure!(data.len() <= MAX);
        let (raw, votes) = if let Some(bytes) = data.strip_prefix(BUNDLE) {
            let (pair, tail) = postcard::take_from_bytes::<(&[u8], Vec<Vote>)>(bytes)?;
            ensure!(tail.is_empty() && !pair.1.is_empty() && pair.1.len() <= LIMIT);
            pair
        } else {
            (data, Vec::new())
        };
        let doc = verify(scope, raw)?;
        ensure!(!doc.revision.deleted || votes.is_empty());
        let mut bundle = Self {
            raw,
            doc,
            votes: BTreeMap::new(),
        };
        for vote in votes {
            vote.check(scope, &bundle.doc.id)?;
            ensure!(bundle.votes.insert(vote.author, vote).is_none());
        }
        Ok(bundle)
    }
    pub fn apply(&mut self, scope: &Hash, v: Vote) -> Result<()> {
        ensure!(!self.doc.revision.deleted);
        v.check(scope, &self.doc.id)?;
        self.merge_vote(v);
        Ok(())
    }
    fn merge_vote(&mut self, v: Vote) {
        let rank = |v: &Vote| {
            let proof = v.proof().ok().flatten();
            (
                v.hybrid(),
                v.version,
                v.bits,
                v.extra.clone(),
                proof.as_ref().map(dag::Node::id),
                proof.is_some_and(|n| n.grouped()),
                digest(&v.signature),
            )
        };
        if self
            .votes
            .get(&v.author)
            .is_none_or(|old| rank(old) < rank(&v))
        {
            self.votes.insert(v.author, v);
            if self.votes.len() > LIMIT {
                self.votes.pop_last();
            }
        }
    }
    pub fn merge(&mut self, other: Self) {
        if other.doc.rank(other.raw) > self.doc.rank(self.raw) {
            self.doc = other.doc;
            self.raw = other.raw;
        }
        if self.doc.revision.deleted {
            self.votes.clear();
        } else {
            for v in other.votes.into_values() {
                self.merge_vote(v);
            }
        }
    }
    pub fn pack(&self) -> Result<Frame> {
        if self.votes.is_empty() {
            return Ok(Arc::new(self.raw.to_vec()));
        }
        let mut raw = BUNDLE.to_vec();
        raw.extend(postcard::to_allocvec(&(
            self.raw,
            self.votes.values().collect::<Vec<_>>(),
        ))?);
        ensure!(raw.len() <= MAX);
        Ok(Arc::new(raw))
    }
    pub fn details(&self, me: EndpointId, legacy: Option<EndpointId>) -> Details {
        let mut counts = [0u8; 32];
        let mut extras = BTreeMap::<String, (u8, bool)>::new();
        for v in self.votes.values() {
            for e in &v.extra {
                let item = extras.entry(e.clone()).or_default();
                item.0 += 1;
                item.1 |= v.author == me;
            }
            for (i, c) in counts.iter_mut().enumerate() {
                *c += ((v.bits >> i) & 1) as u8;
            }
        }
        Details {
            payload: self.doc.payload,
            markdown: self.doc.markdown(),
            newly_synced: false,
            receipt_due: false,
            sender: None,
            classical: !self.doc.hybrid,
            missing_image: self.doc.missing_image(),
            file: self.doc.file().map(|(f, _)| Box::new(f)),
            id: self.doc.id,
            reply: self.doc.revision.reply,
            deleted: self.doc.revision.deleted,
            revision: self.doc.revision.number,
            editable: !self.doc.legacy
                && (self.doc.message.author == me || Some(self.doc.message.author) == legacy),
            counts,
            extra: extras
                .into_iter()
                .map(|(s, (n, mine))| (s, n, mine))
                .collect(),
            selected: self.votes.get(&me).map_or(0, |v| v.bits),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vote_proof_reuses_exact_dag_node_and_checks_target_and_version() -> Result<()> {
        let t = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&t);
        let raw = a.create("Eva", "Zkouška", &[], None)?;
        let id = a.insert(raw, Origin::Local)?.unwrap().details.id;
        let before = a.graph.len();
        let bytes = a.toggle(id, "👍")?;
        let (_, v): (Hash, Vote) = postcard::from_bytes(&bytes)?;
        let proof = v.proof()?.unwrap();
        v.check(&a.scope, &id)?;
        assert!(v.check(&rand::random(), &id).is_err());
        assert!(v.check(&a.scope, &rand::random()).is_err());
        let mut wrong = v.clone();
        wrong.bits ^= 1;
        assert!(wrong.check(&a.scope, &id).is_err());
        wrong = v.clone();
        wrong.version += 1;
        assert!(wrong.check(&a.scope, &id).is_err());
        wrong = v.clone();
        wrong.author = hybrid::Signer::fresh().public();
        assert!(wrong.check(&a.scope, &id).is_err());
        wrong = v.clone();
        *wrong.signature.last_mut().unwrap() ^= 1;
        assert!(wrong.check(&a.scope, &id).is_err());
        a.react(&bytes, a.public())?;
        assert_eq!(a.graph.len(), before + 1);
        assert_eq!(a.graph.snapshot().last().unwrap().id(), proof.id());
        let usage = a.usage();
        assert_eq!(usage.vote_proofs, 1);
        assert_eq!(usage.ml_bytes, (a.graph.len() * hybrid::ML) as u64);
        assert_eq!(usage.ed_bytes, (a.graph.len() * 128) as u64);
        let full = a.entries[0].bytes()?;
        let packed = content::compact(&full, &a.graph.proofs())?.unwrap();
        assert!(packed.len() < 512 && full.len() > 2 * hybrid::LEN);
        assert_eq!(content::expand(&packed, &a.graph.proofs())?, *full);
        assert!(content::expand(&packed, &Default::default()).is_err());
        let mut legacy = v.clone();
        legacy.signature = a.secret.sign(&legacy.payload(&a.scope, &id)?)?;
        legacy.check(&a.scope, &id)?;
        let data = postcard::to_allocvec(&(id, legacy))?;
        assert!(a.apply_reaction(&data, a.public(), false).is_err());
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("archive.dpapi");
        segments::commit(&file, &a.entries, a.graph.freeze(a.scope))?;
        let (_, rows, graph) = load(&file, &a.scope)?;
        assert_eq!(rows[0].bytes()?, full);
        assert_eq!(rows[0].meta.votes.as_ref(), &[proof.id()]);
        assert_eq!(graph.heads(), a.graph.heads());
        Ok(())
    }
}
