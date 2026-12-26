//! Closed-room migration, run exclusively by the archive writer. Never edit a
//! live generation in place. The pin and exact parent hash are the commit point.
use super::*;
use std::collections::HashSet;
use std::fs;

const RETIREMENT_ON_DISK: usize = 64 * 1024 * 1024 + crate::vault::OVERHEAD;

#[derive(Serialize, Deserialize)]
struct Retirement {
    room: Hash,
    before: Hash,
    after: Hash,
    blocks: Vec<Hash>,
    recovery: Vec<Hash>,
}
// The encrypted marker identifies only a random, application-owned scratch
// directory next to this room. No path is accepted from a backup or peer.
struct Scratch {
    owned: bool,
    marker: PathBuf,
    dir: PathBuf,
}
impl Scratch {
    fn new(path: &Path, id: Hash) -> Self {
        Self {
            owned: false,
            marker: path.with_extension("scratch"),
            dir: path.with_extension(format!("work-{}", B64.encode(id))),
        }
    }
    fn start(path: &Path, room: Hash) -> Result<Self> {
        let id: Hash = rand::random();
        let mut temp = Self::new(path, id);
        ensure!(!temp.marker.try_exists()? && !temp.dir.try_exists()?);
        atomic(
            &temp.marker,
            &history::protect(&postcard::to_allocvec(&(room, id))?, true)?,
        )?;
        fs::create_dir(&temp.dir)?;
        temp.owned = true;
        Ok(temp)
    }
    fn clear(&self) -> Result<()> {
        use std::os::windows::fs::MetadataExt;
        if self.dir.try_exists()? {
            let meta = fs::symlink_metadata(&self.dir)?;
            ensure!(meta.is_dir() && meta.file_attributes() & 0x400 == 0);
            fs::remove_dir_all(&self.dir)?;
        }
        remove(&self.marker)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if self.owned {
            let _ = self.clear();
        }
    }
}
pub(in crate::net::archive) fn clear_stage(path: &Path, room: Hash) -> Result<()> {
    let marker = path.with_extension("scratch");
    if marker.try_exists()? {
        ensure!(marker.metadata()?.len() < 65536);
        let data = history::protect(&fs::read(marker)?, false)?;
        let ((scope, id), rest) = postcard::take_from_bytes::<(Hash, Hash)>(&data)?;
        ensure!(rest.is_empty() && scope == room);
        Scratch::new(path, id).clear()?;
    }
    Ok(())
}
pub(in crate::net::archive) fn resume(path: &Path, room: Hash) -> Result<()> {
    clear_stage(path, room)?;
    finish(path, room)
}
fn segments_of(f: &Frozen) -> Result<HashSet<Hash>> {
    f.blocks
        .iter()
        .map(|b| Ok(b.disk.get().context("Chybí segment.")?.desc.hash))
        .collect()
}
fn backups(f: &Frozen) -> HashSet<Hash> {
    f.groups.iter().filter_map(|g| g.recovery_hash()).collect()
}
fn validate(rows: &[Entry], room: Hash) -> Result<()> {
    for row in rows {
        let bytes = row.bytes()?;
        let b = Bundle::parse(&room, &bytes)?;
        ensure!(
            row.hash == digest(&bytes)
                && row.size == bytes.len()
                && row.document == digest(b.raw)
                && row.id == b.doc.id
                && row.stamp == b.doc.message.stamp
                && row.author == b.doc.message.author
                && row.deleted == b.doc.revision.deleted
        );
    }
    Ok(())
}
fn remove(path: &Path) -> Result<()> {
    if path.try_exists()? {
        fs::remove_file(path)?;
    }
    Ok(())
}
// A crash before publishing the new pin keeps every original. A crash
// afterwards may only leave extra copies. Recheck the new archive first.
pub(in crate::net::archive) fn finish(path: &Path, room: Hash) -> Result<()> {
    let queue = path.with_extension("prune");
    if !queue.try_exists()? {
        return Ok(());
    }
    ensure!(queue.metadata()?.len() < RETIREMENT_ON_DISK as u64);
    let bytes = history::protect(&fs::read(&queue)?, false)?;
    let (job, end) = postcard::take_from_bytes::<Retirement>(&bytes)?;
    ensure!(end.is_empty() && job.room == room);
    let (_, entries, graph) = load(path, &room)?;
    let head = pin(path, room)?.hash;
    if head == job.before {
        // A torn switch may have left the mirror one generation ahead.
        let current = fs::read(path)?;
        ensure!(checkpoint_digest(&current)? == head);
        atomic(&path.with_extension("mirror"), &current)?;
        return remove(&queue);
    }
    ensure!(head == job.after);
    validate(&entries, room)?;
    let mirror = path.with_extension("mirror");
    let committed = fs::read(path)?;
    ensure!(checkpoint_digest(&committed)? == head);
    if !fs::read(&mirror)
        .is_ok_and(|bytes| checkpoint_digest(&bytes).is_ok_and(|hash| hash == head))
    {
        atomic(&mirror, &committed)?;
        ensure!(checkpoint_digest(&fs::read(&mirror)?)? == head);
    }
    let frozen = graph.freeze(room);
    let blocks = segments_of(&frozen)?;
    let recovery = backups(&frozen);
    // The verified manifest names the live index pages as well as the
    // bodies. Never infer the page layout by re-paginating a snapshot.
    let plain = open_checkpoint(room, history::protect(&committed, false)?)?;
    let (_, pages) = postcard::take_from_bytes::<(Manifest, Records<'_>)>(
        manifest_bytes(&plain).context("Chybí manifest.")?,
    )?
    .0;
    let mut live = entries
        .iter()
        .map(|e| e.disk_path())
        .collect::<Result<HashSet<_>>>()?;
    for (_, h) in pages {
        live.insert(content::object(path, &h.try_into()?, "list"));
    }
    ensure!(
        job.blocks.iter().all(|id| !blocks.contains(id))
            && job.recovery.iter().all(|h| !recovery.contains(h))
    );
    let dir = path.with_extension("dag");
    for id in job.blocks {
        let f = dir.join(format!("{}.seg", B64.encode(id)));
        remove(&f)?;
        remove(&f.with_extension("idx"))?;
    }
    for hash in job.recovery {
        remove(&dir.join(format!("{}.ml32", B64.encode(hash))))?;
    }
    content::Files::default().retire(path, live)?;
    remove(&queue)
}

fn rebuild(source: &dag::Graph, room: Hash, stage: &Path) -> Result<dag::Graph> {
    let mut next = dag::Graph::default();
    let mut map = HashMap::new();
    for group in source
        .groups
        .snapshot()
        .into_iter()
        .filter(|v| v.eligible(source))
    {
        for (i, pos) in group.positions().iter().enumerate() {
            ensure!(map.insert(*pos, (group.clone(), i)).is_none());
        }
    }
    for start in (0..source.len()).step_by(BLOCK) {
        for (offset, mut node) in source.range(start, BLOCK)?.into_iter().enumerate() {
            if let Some((group, slot)) = map.remove(&(start + offset)) {
                group.convert(&mut node, slot)?;
            }
            next.receive(&room, node)?;
        }
        ensure!(next.outstanding() == 0);
        if next.len().is_multiple_of(BLOCK) {
            let i = start / BLOCK;
            let block = next.journal_mut().proofs.index.lock().unwrap().blocks[i].clone();
            block.store(stage, room, i)?;
        }
    }
    ensure!(map.is_empty());
    for cert in source.groups.certificates() {
        next.groups.import(cert.clone())?;
    }
    let original = source.freeze(room);
    for n in &original.proof {
        next.restore_conflict(&room, (**n).clone())?;
    }
    next.names = original.names;
    ensure!(next.freeze(room).state == original.state);
    Ok(next)
}
fn migrate_rows(entries: &mut [Entry], room: Hash, graph: &dag::Graph, stage: &Path) -> Result<()> {
    let proofs = graph.proofs();
    for e in entries {
        let bytes = e.bytes()?;
        let old = Bundle::parse(&room, &bytes)?;
        let updated = content::rebind(&bytes, &proofs)?;
        let b = Bundle::parse(&room, &updated)?;
        let meta = content::Meta::from_bundle(&b)?;
        let prior = content::Meta::from_bundle(&old)?;
        ensure!(
            b.doc.id == old.doc.id
                && meta.payload == prior.payload
                && meta.node == prior.node
                && meta.votes == prior.votes
                && b.doc.message.image == old.doc.message.image
        );
        e.document = digest(b.raw);
        e.size = updated.len();
        e.hash = digest(&updated);
        e.meta = content::Meta {
            cached_at: e.meta.cached_at,
            evicted: e.meta.evicted,
            ..meta
        };
        e.raw = Body::new(updated);
        e.persist(stage, &proofs, graph.len())?;
    }
    Ok(())
}
fn install_objects(stage: &Path, path: &Path) -> Result<()> {
    for ext in ["dag", "posts"] {
        let dir = stage.with_extension(ext);
        if !dir.try_exists()? {
            continue;
        }
        let dest = path.with_extension(ext);
        fs::create_dir_all(&dest)?;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            ensure!(entry.file_type()?.is_file());
            let file = dest.join(entry.file_name());
            if file.try_exists()? {
                // Unchanged objects keep their original DPAPI ciphertext.
                // Validate the actual destination through a staged replay below.
                continue;
            }
            durable::publish(&entry.path(), &file, false)?;
        }
    }
    Ok(())
}
pub(in crate::net::archive) fn run(
    path: &Path,
    room: Hash,
    signer: &hybrid::Signer,
) -> Result<usize> {
    migrate(path, room, signer, |_| Ok(()))
}
fn migrate(
    path: &Path,
    room: Hash,
    signer: &hybrid::Signer,
    step: impl Fn(u8) -> Result<()>,
) -> Result<usize> {
    resume(path, room)?;
    let (_, mut entries, old) = load(path, &room)?;
    let count = old
        .groups
        .snapshot()
        .iter()
        .filter(|g| g.eligible(&old))
        .count();
    if count == 0 {
        return Ok(0);
    }
    validate(&entries, room)?;
    let before = storage::Footprint::total(path)?;
    let parent = path.parent().context("Chybí složka archivu.")?;
    durable::require(parent, storage::Footprint::estimate(before))?;
    let previous = pin(path, room)?;
    ensure!(previous.generation > 0);
    let tmp = Scratch::start(path, room)?;
    // The room ID, scratch nonce and post ID can put staged objects beyond
    // MAX_PATH. Use the existing directory's extended Windows path before
    // deriving filenames passed directly to MoveFileExW.
    let stage = tmp.dir.canonicalize()?.join("next.dpapi");
    commit_pin(&stage, previous)?;
    let next = rebuild(&old, room, &stage)?;
    migrate_rows(&mut entries, room, &next, &stage)?;
    write_checkpoint(
        &stage,
        &entries,
        next.freeze(room),
        &mut content::Files::default(),
        signer,
    )?;
    let expected = next.freeze(room).state;
    let (_, rows, replayed) = load(&stage, &room)?;
    ensure!(
        replayed.freeze(room).state == expected
            && rows.len() == entries.len()
            && replayed.groups.permanent() == old.groups.permanent() + count
    );
    validate(&rows, room)?;
    let after = pin(&stage, room)?;
    let data = fs::read(&stage)?;
    ensure!(checkpoint_digest(&data)? == after.hash && after.generation == previous.generation + 1);
    step(4)?;
    durable::require(parent, durable::MARGIN + 2 * (data.len() as u64))?;
    install_objects(&stage, path)?;
    step(5)?;
    // Verify from actual destination objects before publishing the checkpoint.
    let plain = open_checkpoint(room, history::protect(&data, false)?)?;
    let mut check = dag::Graph::default();
    let records = restore(path, &room, &plain, &mut check)?.context("Chybí kontrolní bod.")?;
    let dest = content::open(path, &room, records, check.proofs())?;
    ensure!(check.freeze(room).state == expected && dest.len() == entries.len());
    validate(&dest, room)?;
    let prior = old.freeze(room);
    let active = check.freeze(room);
    let job = Retirement {
        room,
        before: previous.hash,
        after: after.hash,
        blocks: segments_of(&prior)?
            .difference(&segments_of(&active)?)
            .copied()
            .collect(),
        recovery: backups(&prior)
            .difference(&backups(&active))
            .copied()
            .collect(),
    };
    ensure!(pin(path, room)?.hash == previous.hash);
    let pending = history::protect(&postcard::to_allocvec(&job)?, true)?;
    ensure!(pending.len() < RETIREMENT_ON_DISK);
    durable::require(
        parent,
        durable::MARGIN + 2 * data.len() as u64 + pending.len() as u64,
    )?;
    atomic(&path.with_extension("prune"), &pending)?;
    ensure!(fs::read(path.with_extension("prune"))? == pending);
    step(6)?;
    atomic(&path.with_extension("mirror"), &data)?;
    ensure!(checkpoint_digest(&fs::read(path.with_extension("mirror"))?)? == after.hash);
    step(1)?;
    atomic(path, &data)?;
    ensure!(checkpoint_digest(&fs::read(path)?)? == after.hash);
    step(2)?;
    commit_pin(path, after)?;
    step(3)?;
    finish(path, room)?;
    drop(tmp);
    let after = storage::Footprint::total(path)?;
    storage::Footprint::report(path, Some((before, after)))?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_room() -> Archive {
        Archive::new(&Ticket(rand::random(), Route::Dht))
    }
    fn copies(path: &Path) -> Result<usize> {
        Ok(fs::read_dir(path.with_extension("dag"))?
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|s| s == "ml32"))
            .count())
    }
    #[test]
    fn interrupted_switch_preserves_replay() -> Result<()> {
        for point in 1..=3 {
            let tmp = tempfile::tempdir()?;
            let file = tmp.path().join("test.dpapi");
            let mut a = test_room();
            a.seed(33);
            a.compact_groups(1)?;
            commit(&file, &[], a.graph.freeze(a.scope))?;
            assert_eq!(copies(&file)?, 1);
            let mut hit = false;
            let result = migrate(&file, a.scope, &a.secret, |i| {
                ensure!(point != i, "interrupted");
                Ok(())
            });
            if let Err(e) = result {
                hit = e.to_string() == "interrupted";
            }
            assert!(hit);
            assert_eq!(copies(&file)?, 1);
            finish(&file, a.scope)?;
            let g = load(&file, &a.scope)?.2;
            assert_eq!(g.heads(), a.graph.heads());
            assert_eq!(g.groups.permanent(), usize::from(point != 1));
            assert_eq!(copies(&file)?, usize::from(point == 1));
            assert_eq!(run(&file, a.scope, &a.secret)?, usize::from(point == 1));
            assert_eq!(copies(&file)?, 0);
            assert_eq!(run(&file, a.scope, &a.secret)?, 0);
        }
        Ok(())
    }
    #[test]
    fn permanent_messages_reactions_and_reopen() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("test.dpapi");
        let mut a = test_room();
        let image = crate::picture::fixture(true);
        let raw = a.create("Jan", "foto", &image, None)?;
        let id = a.insert(raw.clone(), Origin::Local)?.unwrap().details.id;
        for i in 1..31 {
            let r = a.create("Jan", &format!("zpráva {i}"), &[], None)?;
            a.insert(r, Origin::Local)?;
        }
        let vote = a.toggle(id, "👍")?;
        a.react(&vote, a.public())?;
        let old_heads = a.graph.heads();
        commit(&file, &a.entries, a.graph.freeze(a.scope))?;
        let before = storage::Footprint::read(&file)?;
        assert_eq!(run(&file, a.scope, &a.secret)?, 1);
        let after = storage::Footprint::read(&file)?;
        assert_eq!(after.recovery, 0);
        assert!(after.last_compaction.is_some_and(|(a, b)| a > b));
        let total = |s: &storage::Footprint| s.posts + s.dag + s.checkpoints;
        eprintln!(
            "reversible {} bytes, permanent {} bytes",
            total(&before),
            total(&after)
        );
        assert!(total(&after) < total(&before));
        let (_, entries, graph) = load(&file, &a.scope)?;
        assert_eq!(graph.heads(), old_heads);
        assert_eq!(graph.groups.permanent(), 1);
        assert!(graph.range(1, 32)?.iter().all(Node::grouped));
        a.entries = entries;
        a.graph = graph;
        let ids = a.ids().into_iter().take(content::PAGE).collect::<Vec<_>>();
        let response = a.response(ids.clone())?;
        let original = response.size;
        let packet = response.encode()?;
        ensure!(packet.len() * 3 < original);
        let received = transfer::open(a.scope, a.public(), &ids, (*packet).clone())?;
        ensure!(received.len() == ids.len() && received.iter().all(Option::is_some));
        let mut corrupt = (*packet).clone();
        *corrupt.last_mut().unwrap() ^= 1;
        ensure!(transfer::open(a.scope, a.public(), &ids, corrupt).is_err());
        let msg = a.find(id)?;
        let bundle = Bundle::parse(&a.scope, &msg)?;
        assert!(bundle.doc.proof.unwrap().grouped());
        assert!(
            bundle
                .votes
                .values()
                .next()
                .unwrap()
                .proof()?
                .unwrap()
                .grouped()
        );
        assert_eq!(bundle.doc.message.image, image);
        assert!(a.insert(raw, Origin::History)?.is_none());
        let next = a.revise(id, Some("úprava po kompakci"))?;
        a.insert(next, Origin::Local)?;
        let vote = a.toggle(id, "👍")?;
        a.react(&vote, a.public())?;
        commit(&file, &a.entries, a.graph.freeze(a.scope))?;
        let (_, entries, graph) = load(&file, &a.scope)?;
        assert_eq!(graph.groups.permanent(), 1);
        validate(&entries, a.scope)?;
        assert_eq!(copies(&file)?, 0);
        Ok(())
    }
}

#[cfg(test)]
#[path = "assurance.rs"]
mod assurance;
