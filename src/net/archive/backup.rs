//! Password-protected portable room snapshot. The invitation is secret.
//! Do not include an identity, local ownership flags or automatic startup.
use super::*;
use history::Saved;
use ring::aead;
use std::io::{BufReader, BufWriter, Read, Write};
#[path = "restore_check.rs"]
mod check;
pub use check::{Receipt, verify, verify_child};
use zeroize::Zeroizing;

const MAGIC: &[u8] = b"WaveRoom/room-backup/1\0";
const V5: &[u8] = b"BitWave/room-backup/v5\0";
const V4_BACKUP: &[u8] = b"WaveRoom/room-backup/4\0";
const V3: &[u8] = b"WaveRoom/room-backup/3\0";
const V2: &[u8] = b"WaveRoom/room-backup/2\0";
const CHUNK: usize = 256;
const END: &[u8] = b"complete";
struct Stream {
    format: &'static [u8],
    key: aead::LessSafeKey,
    next: u64,
}
impl Stream {
    fn new(password: &str, salt: &[u8], format: &'static [u8]) -> Result<Self> {
        Ok(Self {
            format,
            key: identity::key(password, &[format, salt].concat())?,
            next: 0,
        })
    }
    fn nonce(&mut self) -> Result<aead::Nonce> {
        let mut bytes = [0; 12];
        bytes[4..].copy_from_slice(&self.next.to_be_bytes());
        self.next = self.next.checked_add(1).context("Příliš velká záloha.")?;
        Ok(aead::Nonce::assume_unique_for_key(bytes))
    }
    fn block_limit(&self) -> usize {
        // The first authenticated block also holds the signed profile registers.
        if self.next == 0 {
            48 * 1024 * 1024
        } else {
            MAX + 64
        }
    }
    fn put(&mut self, out: &mut impl Write, mut data: Vec<u8>) -> Result<()> {
        ensure!(data.len() <= self.block_limit());
        let nonce = self.nonce()?;
        self.key
            .seal_in_place_append_tag(nonce, aead::Aad::from(self.format), &mut data)
            .map_err(|_| anyhow::anyhow!("Šifrování zálohy selhalo."))?;
        out.write_all(&(data.len() as u32).to_le_bytes())?;
        out.write_all(&data)?;
        Ok(())
    }
    fn get(&mut self, input: &mut impl Read) -> Result<Vec<u8>> {
        let mut len = [0u8; 4];
        input.read_exact(&mut len)?;
        let n = u32::from_le_bytes(len) as usize;
        ensure!(
            (16..=self.block_limit() + 16).contains(&n),
            "Poškozený blok zálohy."
        );
        let mut bytes = vec![0; n];
        input.read_exact(&mut bytes)?;
        let nonce = self.nonce()?;
        let size = self
            .key
            .open_in_place(nonce, aead::Aad::from(self.format), &mut bytes)
            .map_err(|_| anyhow::anyhow!("Nesprávné heslo nebo poškozená záloha."))?
            .len();
        bytes.truncate(size);
        Ok(bytes)
    }
}
pub fn export(file: &Path, password: &str, saved: Saved) -> Result<Receipt> {
    let source = path(&parse_ticket(&saved.code)?).context("Chybí cesta k místnosti.")?;
    ensure!(
        file.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("bwroom") || s.eq_ignore_ascii_case("wrroom")),
        "Ulož zálohu místnosti s příponou .bwroom."
    );
    write_verified(
        file,
        password,
        saved,
        &source,
        V5,
        Some(&std::env::current_exe()?),
    )
}
#[cfg(test)]
fn write_backup(file: &Path, password: &str, saved: Saved, source: &Path) -> Result<usize> {
    Ok(write_format(file, password, saved, source, V4_BACKUP)?.records)
}
#[cfg(test)]
fn write_format(
    file: &Path,
    password: &str,
    saved: Saved,
    source: &Path,
    format: &'static [u8],
) -> Result<Receipt> {
    write_verified(file, password, saved, source, format, None)
}
fn write_verified(
    file: &Path,
    password: &str,
    mut saved: Saved,
    source: &Path,
    format: &'static [u8],
    verifier: Option<&Path>,
) -> Result<Receipt> {
    ensure!(
        saved.valid() && source.is_file(),
        "Otevři a zavři místnost před zálohováním."
    );
    ensure!(
        !source.with_extension("dirty").try_exists()?,
        "Nejdřív řádně zavři místnost."
    );
    saved.auto = None;
    let ticket = parse_ticket(&saved.code)?;
    let room = scope(&ticket);
    let (_, entries, mut graph) = load(source, &room)?;
    graph.set_epoch(epoch::Fence::from_ticket(&ticket))?;
    ensure!(
        graph.fence.as_ref().is_none_or(|f| f.complete(&graph)),
        "Počkej na stažení ověřené historie."
    );
    let parent = file.parent().context("Chybí složka zálohy.")?;
    durable::require(
        parent,
        storage::Footprint::total(source)?.saturating_add(durable::MARGIN),
    )?;
    let settings = if format == V5 {
        custom::snapshot(&ticket, &custom::alongside(&ticket, source))?
    } else {
        Zeroizing::new(Vec::new())
    };
    let expected = check::receipt(room, &entries, &graph)?.with_settings(&settings);
    let proof = graph.freeze(room).proof;
    let salt = rand::random::<[u8; 16]>();
    let mut stream = Stream::new(password, &salt, format)?;
    let mut tmp = tempfile::NamedTempFile::new_in(file.parent().context("Chybí cílová složka.")?)?;
    {
        let mut out = BufWriter::new(&mut tmp);
        out.write_all(format)?;
        out.write_all(&salt)?;
        let mut header = postcard::to_allocvec(&(saved, graph.len(), proof.len(), entries.len()))?;
        if format == V5 {
            header.extend(postcard::to_allocvec(settings.as_slice())?);
        }
        header.extend(graph.names.encode()?);
        stream.put(&mut out, header)?;
        for i in (0..graph.len()).step_by(CHUNK) {
            let mut nodes = graph.range(i, CHUNK)?;
            if matches!(format, V4_BACKUP | V5) {
                let dict = dag::Node::dictionary(&mut nodes)?;
                stream.put(&mut out, postcard::to_allocvec(&dict)?)?;
            }
            if format != MAGIC {
                dag::Node::backup_keys(&mut nodes, false)?;
            }
            stream.put(&mut out, postcard::to_allocvec(&nodes)?)?;
        }
        if format == V3 || matches!(format, V4_BACKUP | V5) {
            stream.put(&mut out, postcard::to_allocvec(&graph.groups.len())?)?;
            for cert in graph.groups.certificates() {
                stream.put(&mut out, postcard::to_allocvec(cert)?)?;
            }
        }
        for node in proof {
            stream.put(&mut out, postcard::to_allocvec(&*node)?)?;
        }
        let proofs = graph.proofs();
        for e in &entries {
            let bytes = e.bytes()?;
            Bundle::parse(&room, &bytes)?;
            if format != MAGIC {
                let refs = if e
                    .meta
                    .node
                    .iter()
                    .chain(e.meta.votes.iter())
                    .all(|id| graph.known(id))
                {
                    content::compact(&bytes, &proofs)?
                } else {
                    None
                };
                let data = refs.as_deref().unwrap_or(&bytes);
                stream.put(
                    &mut out,
                    postcard::to_allocvec(&(e.hash, refs.is_some(), data))?,
                )?;
            } else {
                stream.put(&mut out, (*bytes).clone())?;
            }
        }
        stream.put(&mut out, END.to_vec())?;
        out.flush()?;
    }
    tmp.as_file().sync_all()?;
    if let Some(exe) = verifier {
        ensure!(
            check::verify_with(exe, tmp.path(), password)? == expected,
            "Zkušební obnova se liší od zdrojové historie. Původní záloha zůstala zachována."
        );
    }
    durable::commit(tmp, file)?;
    Ok(expected)
}

pub fn import(file: &Path, password: &str, history: &mut history::History) -> Result<Receipt> {
    restore_to(file, password, history, |ticket| {
        path(ticket).context("Chybí složka místnosti.")
    })
}
#[cfg(test)]
fn import_to(
    file: &Path,
    password: &str,
    history: &mut history::History,
    location: impl FnOnce(&Ticket) -> Result<PathBuf>,
) -> Result<usize> {
    Ok(restore_to(file, password, history, location)?.records)
}
fn restore_to(
    file: &Path,
    password: &str,
    history: &mut history::History,
    location: impl FnOnce(&Ticket) -> Result<PathBuf>,
) -> Result<Receipt> {
    ensure!(history.error.is_none(), "Nejdřív oprav seznam místností.");
    let mut input = BufReader::new(std::fs::File::open(file)?);
    let mut magic = vec![0; MAGIC.len()];
    input.read_exact(&mut magic)?;
    let format = if magic == V5 {
        V5
    } else if magic == V4_BACKUP {
        V4_BACKUP
    } else if magic == V3 {
        V3
    } else if magic == V2 {
        V2
    } else {
        ensure!(magic == MAGIC, "Soubor není záloha místnosti BitWave.");
        MAGIC
    };
    let mut salt = [0; 16];
    input.read_exact(&mut salt)?;
    let mut stream = Stream::new(password, &salt, format)?;
    let header = Zeroizing::new(stream.get(&mut input)?);
    let ((mut saved, nodes, proof, records), names_data) =
        postcard::take_from_bytes::<(Saved, usize, usize, usize)>(&header)?;
    saved.auto = None;
    let ticket = parse_ticket(&saved.code)?;
    ensure!(
        saved.valid() && ticket.code()? == saved.code,
        "Neplatná uložená místnost."
    );
    epoch::check(&ticket)?;
    let room = scope(&ticket);
    let dest = location(&ticket)?;
    let (settings, names_data) = if format == V5 {
        let (data, tail) = postcard::take_from_bytes::<&[u8]>(names_data)?;
        custom::validate(&ticket, data)?;
        (data, tail)
    } else {
        (&[][..], names_data)
    };
    let target = |ext: &str| {
        if ext == "custom" {
            custom::alongside(&ticket, &dest)
        } else {
            dest.with_extension(ext)
        }
    };
    let suffixes = [
        "posts", "dag", "mirror", "pin", "pin2", "dirty", "resume", "custom", "dpapi",
    ];
    ensure!(
        !history.entries.iter().any(|e| e.tag() == saved.tag()),
        "Místnost už je uložená. Obnova by přepsala místní historii."
    );
    let pending = dest.with_extension("importing");
    let retry = pending.try_exists()?;
    if !retry {
        for ext in suffixes {
            ensure!(
                !target(ext).try_exists()?,
                "Místní archiv už existuje. Nebyl změněn."
            );
        }
    }
    let parent = dest.parent().context("Chybí složka.")?;
    std::fs::create_dir_all(parent)?;
    durable::require(
        parent,
        file.metadata()?
            .len()
            .saturating_mul(2)
            .saturating_add(durable::MARGIN),
    )?;
    let temp = tempfile::tempdir_in(parent)?;
    let stage = temp.path().join("restore.dpapi");
    let mut graph = dag::Graph::default();
    graph.names = names::Names::decode(&room, names_data)?;
    for i in (0..nodes).step_by(CHUNK) {
        let dict = if matches!(format, V4_BACKUP | V5) {
            let data = stream.get(&mut input)?;
            let (records, rest) = postcard::take_from_bytes::<Vec<Vec<u8>>>(&data)?;
            ensure!(rest.is_empty() && records.len() <= CHUNK);
            records
        } else {
            vec![]
        };
        let chunk = stream.get(&mut input)?;
        let (mut batch, tail) = postcard::take_from_bytes::<Vec<dag::Node>>(&chunk)?;
        ensure!(tail.is_empty());
        ensure!(batch.len() == CHUNK.min(nodes - i));
        if format != MAGIC {
            dag::Node::backup_keys(&mut batch, true)?;
        }
        dag::Node::undict(&mut batch, &dict)?;
        for node in batch {
            graph.receive(&room, node)?;
        }
        ensure!(graph.outstanding() == 0);
        if graph.len().is_multiple_of(4096) {
            segments::commit(&stage, &[], graph.freeze(room))?;
        }
    }
    ensure!(graph.len() == nodes);
    graph.set_epoch(epoch::Fence::from_ticket(&ticket))?;
    ensure!(
        graph.fence.as_ref().is_none_or(|f| f.complete(&graph)),
        "Neúplná historie epochy."
    );
    if format == V3 || matches!(format, V4_BACKUP | V5) {
        let count: usize = postcard::from_bytes(&stream.get(&mut input)?)?;
        ensure!(count <= graph.groups.waiting());
        for _ in 0..count {
            let bytes = stream.get(&mut input)?;
            let (cert, rest) = postcard::take_from_bytes(&bytes)?;
            ensure!(rest.is_empty());
            graph.groups.import(cert)?;
        }
    }
    for _ in 0..proof {
        graph.restore_conflict(&room, postcard::from_bytes(&stream.get(&mut input)?)?)?;
    }
    let mut entries: Snapshot = Vec::new();
    let mut ids = std::collections::HashSet::new();
    let proofs = graph.proofs();
    for _ in 0..records {
        let encoded = stream.get(&mut input)?;
        let (hash, bytes) = if format != MAGIC {
            let ((hash, linked, data), tail) =
                postcard::take_from_bytes::<(Hash, bool, &[u8])>(&encoded)?;
            ensure!(tail.is_empty() && data.len() <= MAX);
            let restored = if linked {
                content::expand(data, &proofs)?
            } else {
                data.to_vec()
            };
            (hash, Arc::new(restored))
        } else {
            (digest(&encoded), Arc::new(encoded))
        };
        let raw = validate_fetch(room, hash, bytes)?;
        let b = Bundle::parse(&room, &raw)?;
        b.check_epoch(&graph)?;
        let m = &b.doc.message;
        ensure!(
            ids.insert(b.doc.id)
                && entries
                    .last()
                    .is_none_or(|e| e.cursor() < (m.stamp, b.doc.id))
        );
        ensure!(b.doc.revision.deleted || graph.deleted(m.author, b.doc.id).is_none());
        let e = Entry {
            author: m.author,
            stamp: m.stamp,
            id: b.doc.id,
            document: digest(b.raw),
            meta: content::Meta::from_bundle(&b)?,
            deleted: b.doc.revision.deleted,
            mine: false,
            hash,
            size: raw.len(),
            raw: Body::new(raw.clone()),
        };
        e.persist(&stage, &proofs, graph.len())?;
        entries.push(e);
    }
    ensure!(
        stream.get(&mut input)? == END && input.read(&mut [0])? == 0,
        "Neúplná záloha."
    );
    segments::commit(&stage, &entries, graph.freeze(room))?;
    let (_, rows, checked) = load(&stage, &room)?;
    ensure!(rows.len() == records && checked.heads() == graph.heads());
    if !settings.is_empty() {
        durable::atomic(
            &stage.with_extension("custom"),
            &history::protect(settings, true)?,
        )?;
    }
    let expected = check::receipt(room, &entries, &graph)?.with_settings(settings);
    ensure!(
        expected == check::receipt(room, &rows, &checked)?.with_settings(settings),
        "Neshoda obnovené historie."
    );
    durable::require(parent, durable::MARGIN)?;
    // Publish the verified staging directory as a durable journal. On next
    // import only the same verified snapshot can finish a partial switch.
    if !retry {
        std::fs::File::create(stage.with_extension("dirty"))?.sync_all()?;
        let mut parts = vec![];
        for ext in suffixes {
            if stage.with_extension(ext).try_exists()? {
                parts.push(ext);
            }
        }
        let data = postcard::to_allocvec(&(room, &expected, parts))?;
        durable::atomic(
            &temp.path().join("manifest"),
            &history::protect(&data, true)?,
        )?;
        durable::publish(temp.path(), &pending, false)?;
    }
    let marker = pending.join("manifest");
    ensure!(marker.metadata()?.len() < 65536);
    let data = history::protect(&std::fs::read(&marker)?, false)?;
    let ((scope, prior, parts), tail) =
        postcard::take_from_bytes::<(Hash, Receipt, Vec<&str>)>(&data)?;
    ensure!(
        scope == room && prior == expected && tail.is_empty(),
        "Dokonči přerušenou obnovu původní zálohou."
    );
    for ext in suffixes {
        let from = pending.join("restore").with_extension(ext);
        let to = target(ext);
        if !parts.contains(&ext) {
            ensure!(!to.try_exists()? && !from.try_exists()?);
            continue;
        }
        if from.try_exists()? {
            durable::publish(&from, &to, false)?;
        } else {
            ensure!(retry && to.try_exists()?, "Chybí část rozpracované obnovy.");
        }
    }
    ensure!(
        check::inspect(&dest, &ticket)? == expected,
        "Obnovený obsah se liší od zálohy."
    );
    let mut next = history.entries.clone();
    epoch::admit(&ticket, true)?;
    next.insert(0, saved);
    history.replace(next)?;
    // A committed index means the room is available. If Windows still
    // holds the marker open, ready() will retry this housekeeping.
    let _ = clear_pending(&pending);
    Ok(expected)
}

fn clear_pending(pending: &Path) -> Result<()> {
    let marker = pending.join("manifest");
    if marker.try_exists()? {
        std::fs::remove_file(marker)?;
    }
    std::fs::remove_dir(pending)?;
    Ok(())
}

pub(super) fn ready(dest: &Path, ticket: &Ticket) -> Result<()> {
    let pending = dest.with_extension("importing");
    if pending.try_exists()? {
        let code = ticket.code()?;
        ensure!(
            history::History::load()
                .entries
                .iter()
                .any(|e| e.code == code),
            "Obnova byla přerušena. Znovu vyber stejnou zálohu místnosti."
        );
        // The index was already committed. Only an empty journal or its
        // final receipt may remain after a crash at this point.
        let marker = pending.join("manifest");
        if marker.try_exists()? {
            ensure!(marker.metadata()?.len() < 65536);
            let data = history::protect(&std::fs::read(&marker)?, false)?;
            let (room, expected, _) = postcard::from_bytes::<(Hash, Receipt, Vec<&str>)>(&data)?;
            ensure!(room == scope(ticket) && check::inspect(dest, ticket)? == expected);
        }
        clear_pending(&pending)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_backup_keeps_signed_founder_and_rejects_replacement() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut ticket = Ticket(rand::random(), Route::Dht);
        let nonce = custom::create(&mut ticket)?;
        let signer = identity::profile_key()?;
        let mut store = custom::Store::open(&ticket, nonce, &signer, false)?;
        let me = store.view.owner().unwrap();
        let edit = store.view.edit(
            me,
            custom::Value::Style(custom::Style {
                title: "Zkouška".into(),
                ..Default::default()
            }),
        );
        store.edit(&ticket, &signer, edit)?;
        let data =
            postcard::to_allocvec(&store.view.records().map(Arc::as_ref).collect::<Vec<_>>())?;
        let source = dir.path().join("source.dpapi");
        let mut archive = Archive::new(&ticket);
        let raw = archive.create("Eva", "Zůstává tu historie", &[], None)?;
        archive.insert(raw, Origin::Local)?;
        segments::commit(
            &source,
            &archive.entries,
            archive.graph.freeze(archive.scope),
        )?;
        std::fs::write(
            source.with_extension("custom"),
            history::protect(&data, true)?,
        )?;
        let room = Saved {
            title: "Klub".into(),
            code: ticket.code()?,
            ..Default::default()
        };
        let backup = dir.path().join("room.bwroom");
        let password = "heslo pro dočasnou zkoušku";
        let expected = write_format(&backup, password, room, &source, V5)?;
        let dest = dir.path().join("restored.dpapi");
        let mut h = history::History::open(dir.path().join("saved.dpapi"));
        assert_eq!(
            expected,
            restore_to(&backup, password, &mut h, |_| Ok(dest.clone()))?
        );
        assert_eq!(expected, check::inspect(&dest, &ticket)?);
        let restored = custom::snapshot(&ticket, &dest.with_extension("custom"))?;
        let view = custom::validate(&ticket, &restored)?;
        assert_eq!(view.owner(), Some(me));
        assert_eq!(view.style().unwrap().title, "Zkouška");
        std::fs::write(dest.with_extension("custom"), history::protect(&[0], true)?)?;
        assert_ne!(expected, check::inspect(&dest, &ticket)?);
        Ok(())
    }
    #[test]
    fn encrypted_room_backup_roundtrip() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let ticket = Ticket(rand::random(), Route::Dht);
        let saved = Saved {
            title: "Klub".into(),
            code: ticket.code()?,
            pinned: true,
            icon: "K".into(),
            auto: Some("Jan".into()),
            nickname: Some("Jan".into()),
        };
        let mut a = Archive::new(&ticket);
        let photo = crate::picture::fixture(true);
        for i in 0..45 {
            let raw = a.create(
                "Jan",
                &format!("zálohováno {i}"),
                if i == 0 { &photo } else { &[] },
                None,
            )?;
            a.insert(raw, Origin::Local)?;
        }
        let id = a.entries[0].id;
        let vote = a.toggle(id, "👍")?;
        a.react(&vote, a.public())?;
        a.set_name("Janek")?;
        let portrait = crate::picture::avatar(&photo)?;
        a.set_avatar(portrait.clone())?;
        let source = root.join("one.dpapi");
        segments::commit(&source, &a.entries, a.graph.freeze(a.scope))?;
        let backup = root.join("a.bwroom");
        let target = root.join("two.dpapi");
        let hfile = root.join("rooms.dpapi");
        let mut rooms = history::History::open(hfile.clone());
        let password = "dobré heslo jen pro test";
        assert_eq!(write_backup(&backup, password, saved.clone(), &source)?, 45);
        let previous_backup = std::fs::read(&backup)?;
        durable::FAIL_RENAME.set(Some("bwroom"));
        let failed = write_backup(&backup, password, saved.clone(), &source);
        assert!(durable::FAIL_RENAME.take().is_none() && failed.is_err());
        assert_eq!(std::fs::read(&backup)?, previous_backup);
        let v1 = root.join("old.wrroom");
        write_format(&v1, password, saved.clone(), &source, MAGIC)?;
        let before = v1.metadata()?.len();
        let after = backup.metadata()?.len();
        eprintln!("45 posts and a reaction: backup v1 {before}, v4 {after}");
        assert!(after * 2 < before);
        let mut previous = history::History::open(root.join("previous.dpapi"));
        let old = root.join("old.dpapi");
        assert_eq!(
            import_to(&v1, password, &mut previous, |_| Ok(old.clone()))?,
            45
        );
        assert_eq!(load(&old, &a.scope)?.2.heads(), a.graph.heads());
        let v3 = root.join("v3.wrroom");
        write_format(&v3, password, saved.clone(), &source, V3)?;
        let compat = root.join("v3.dpapi");
        let mut h = history::History::open(root.join("v3-rooms.dpapi"));
        assert_eq!(
            import_to(&v3, password, &mut h, |_| Ok(compat.clone()))?,
            45
        );
        assert_eq!(load(&compat, &a.scope)?.2.groups.len(), 1);
        let v2 = root.join("v2.wrroom");
        write_format(&v2, password, saved.clone(), &source, V2)?;
        let compat = root.join("v2.dpapi");
        let mut h = history::History::open(root.join("v2-rooms.dpapi"));
        assert_eq!(
            import_to(&v2, password, &mut h, |_| Ok(compat.clone()))?,
            45
        );
        assert_eq!(load(&compat, &a.scope)?.2.heads(), a.graph.heads());
        let mut bytes = std::fs::read(&backup)?;
        assert!(
            !bytes
                .windows(saved.code.len())
                .any(|w| w == saved.code.as_bytes())
        );
        let import = |password: &str, h: &mut history::History| {
            import_to(&backup, password, h, |_| Ok(target.clone()))
        };
        assert!(import("chybné heslo pro test", &mut rooms).is_err());
        let n = bytes.len();
        bytes[n - 1] ^= 1;
        std::fs::write(&backup, &bytes)?;
        assert!(import(password, &mut rooms).is_err());
        assert!(
            !target.exists()
                && !target.with_extension("posts").exists()
                && rooms.entries.is_empty()
        );
        bytes[n - 1] ^= 1;
        std::fs::write(&backup, &bytes)?;
        durable::TEST_SPACE.set(Some(0));
        let fail = import(password, &mut rooms);
        durable::TEST_SPACE.set(None);
        assert!(fail.unwrap_err().to_string().contains("Nedostatek místa"));
        assert!(!target.exists() && rooms.entries.is_empty());
        durable::FAIL_RENAME.set(Some("dag"));
        let fail = import(password, &mut rooms);
        assert!(durable::FAIL_RENAME.take().is_none());
        assert!(fail.is_err() && rooms.entries.is_empty());
        assert!(target.with_extension("posts").exists());
        assert!(target.with_extension("importing").exists());
        assert_eq!(import(password, &mut rooms)?, 45);
        assert!(!target.with_extension("importing").exists());
        let restored = history::History::open(hfile);
        let item = &restored.entries[0];
        assert_eq!(item.code, saved.code);
        assert!(item.pinned && item.auto.is_none() && item.nickname.is_none());
        let (_, posts, g) = load(&target, &a.scope)?;
        assert_eq!(g.heads(), a.graph.heads());
        assert_eq!(g.groups.len(), 1);
        assert_eq!(g.names.get(&a.public()), Some("Janek"));
        assert_eq!(g.names.avatar(&a.public()).unwrap().pixels(), portrait);
        assert_eq!(posts.len(), 45);
        for (exported, imported) in a.entries.iter().zip(&posts) {
            assert_eq!(exported.bytes()?, imported.bytes()?);
        }
        assert_eq!(
            posts[0]
                .post(&a.scope, a.secret.public(), None)?
                .details
                .counts[16],
            1
        );
        assert!(posts.iter().all(|e| !e.mine));
        assert!(posts.iter().any(|e| {
            e.post(&a.scope, a.secret.public(), None)
                .unwrap()
                .image
                .as_deref()
                == Some(&photo)
        }));
        assert!(import(password, &mut rooms).is_err());
        assert!(target.with_extension("dirty").exists());
        assert_eq!(segments::prune::run(&source, a.scope, &a.secret)?, 1);
        let packed = root.join("packed.bwroom");
        let dest = root.join("packed.dpapi");
        write_backup(&packed, password, saved.clone(), &source)?;
        let mut h = history::History::open(root.join("packed-rooms.dpapi"));
        assert_eq!(
            import_to(&packed, password, &mut h, |_| Ok(dest.clone()))?,
            45
        );
        let (_, posts, restored) = load(&dest, &a.scope)?;
        assert_eq!(restored.groups.permanent(), 1);
        assert_eq!(restored.heads(), a.graph.heads());
        for p in posts {
            p.post(&a.scope, a.secret.public(), None)?;
        }
        assert!(packed.metadata()?.len() < backup.metadata()?.len());

        Ok(())
    }

    #[test]
    #[ignore = "Uses a separate release executable and disposable application profiles"]
    fn verify_release_restore() -> Result<()> {
        let exe = PathBuf::from(std::env::var("BITWAVE_VERIFY_EXE")?).canonicalize()?;
        let temp = tempfile::tempdir()?;
        let ticket = crate::net::password::create("Test chráněné místnosti!", false)?;
        let mut saved = Saved {
            title: "Zkouška přenosu".into(),
            code: ticket.code()?,
            pinned: true,
            icon: "Z".into(),
            auto: None,
            nickname: None,
        };
        let mut a = Archive::new(&ticket);
        let photo = crate::picture::fixture(true);
        for i in 0..45 {
            let raw = a.create(
                "Jan",
                &format!("zpráva {i}"),
                if i == 0 { &photo } else { &[] },
                None,
            )?;
            a.insert(raw, Origin::Local)?;
        }
        let id = a.entries[0].id;
        let vote = a.toggle(id, "👍")?;
        a.react(&vote, a.public())?;
        let edit = a.revise(a.entries[1].id, Some("úprava"))?;
        a.insert(edit, Origin::Local)?;
        let gone = a.revise(a.entries[2].id, None)?;
        a.insert(gone, Origin::Local)?;
        let raw = a.create("Jan", "odpověď", &[], Some(id))?;
        a.insert(raw, Origin::Local)?;
        a.set_name("Janek")?;
        a.set_avatar(crate::picture::avatar(&photo)?)?;
        let a_scope = a.scope;
        let (managed, _) = epoch::rotate(
            &ticket,
            &mut a,
            epoch::Request {
                password: Zeroizing::new("Nové heslo místnosti pro test".into()),
                transfer: None,
                expected: a_scope,
            },
        )?;
        a.graph.set_epoch(epoch::Fence::from_ticket(&managed))?;
        let raw = a.create("Jan", "Po změně hesla", &[], Some(id))?;
        a.insert(raw, Origin::Local)?;
        let (next, _) = epoch::rotate(
            &managed,
            &mut a,
            epoch::Request {
                password: Zeroizing::new("Druhá změna hesla pro test".into()),
                transfer: None,
                expected: managed.access().unwrap().id(),
            },
        )?;
        saved.code = next.code()?;
        a.graph.set_epoch(epoch::Fence::from_ticket(&next))?;
        let raw = a.create("Jan", "Po druhé změně hesla", &[], None)?;
        a.insert(raw, Origin::Local)?;
        let source = temp.path().join("room.dpapi");
        segments::commit(&source, &a.entries, a.graph.freeze(a.scope))?;
        let file = temp.path().join("přenos místnosti.bwroom");
        let password = "heslo pro ověření 🐳";
        for permanent in 0..=1 {
            if permanent == 1 {
                assert_eq!(segments::prune::run(&source, a.scope, &a.secret)?, 1);
                let mut settings = custom::Store::open(&next, None, &a.secret, false)?;
                let edit = settings.view.edit(
                    settings.view.owner().unwrap(),
                    custom::Value::Style(custom::Style {
                        title: "Klub po obnově".into(),
                        ..Default::default()
                    }),
                );
                settings.edit(&next, &a.secret, edit)?;
                let rows = settings.view.records().map(Arc::as_ref).collect::<Vec<_>>();
                std::fs::write(
                    custom::alongside(&next, &source),
                    history::protect(&postcard::to_allocvec(&rows)?, true)?,
                )?;
            }
            let expected = write_verified(
                &file,
                password,
                saved.clone(),
                &source,
                if permanent == 0 { V4_BACKUP } else { V5 },
                Some(&exe),
            )?;
            assert_eq!(expected.permanent, permanent);
            let restored = check::verify_with(&exe, &file, password)?;
            assert_eq!(restored, expected);
            eprintln!(
                "Cold profile + restart: {} records, {} events, {} permanent groups",
                restored.records, restored.events, restored.permanent
            );
        }
        assert!(check::verify_with(&exe, &file, "chybné heslo pro ověření").is_err());
        Ok(())
    }
}
