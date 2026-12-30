//! Signed room records. Never deserialize local ownership from the network.
use super::*;
use iroh::{EndpointId, SecretKey, Signature};
#[cfg(test)]
use std::io::Write;
use std::time::Instant;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

pub(crate) const COUNT: usize = 128;
pub(crate) const BUDGET: usize = 12 * 1024 * 1024;
pub(super) const MAX: usize = crate::picture::LIMIT + CONTROL_MAX + 32 * VOTE_MAX;
const VOTE_MAX: usize = hybrid::LEN + 1536;
pub type Hash = [u8; 32];
const DOMAIN: &[u8] = b"WaveRoom/chat/v1\0";
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
pub(super) fn digest(data: &[u8]) -> Hash {
    ring::digest::digest(&ring::digest::SHA256, data)
        .as_ref()
        .try_into()
        .unwrap()
}
pub(super) fn scope(ticket: &Ticket) -> Hash {
    if ticket.anchor().is_some(){
        return continuity::tag(&ticket.0,b"BitWave/chat/members/1");
    }
    if matches!(ticket.1, Route::Pair) {
        return continuity::tag(&ticket.0, b"BitWave/chat/contacts/1");
    }
    if let Some(a) = ticket.access() {
        return a.scope();
    }
    if let Some(env) = ticket.envelope() {
        return continuity::tag(
            &ticket.0,
            if env.live_only {
                b"BitWave/chat/locked/live/1"
            } else {
                b"BitWave/chat/locked/shared/1"
            },
        );
    }
    continuity::tag(
        &ticket.0,
        if ticket.listing().is_some() {
            b"BitWave/chat/public/1"
        } else if ticket.live_only() {
            b"WaveRoom/chat/live/1"
        } else if ticket.direct() {
            b"WaveRoom/chat/oz5/1"
        } else {
            b"WaveRoom/chat/oz4/1"
        },
    )
}
fn path(ticket: &Ticket) -> Option<PathBuf> {
    archive_path(
        ticket
            .access()
            .and_then(|a| a.slot)
            .unwrap_or_else(|| scope(ticket)),
    )
}
fn archive_path(room: Hash) -> Option<PathBuf> {
    Some(
        crate::vault::root()
            .ok()?
            .join("chat")
            .join(format!("{}.dpapi", B64.encode(room))),
    )
}
pub(super) fn matches_snapshot(t: &Ticket, count: u64, root: Hash, heads: Hash) -> Result<bool> {
    let file = path(t).context("Chybí cesta k historii.")?;
    if !file.try_exists()? || file.with_extension("dirty").try_exists()? {
        return Ok(false);
    }
    let (_, entries, graph) = load(&file, &scope(t))?;
    Ok(graph.len() as u64 == count
        && graph.conflicts() == 0
        && graph.outstanding() == 0
        && digest(graph.heads().as_flattened()) == heads
        && digest(graph.snapshot_ids().as_flattened()) == root
        && entries.iter().all(|e| entry_in_graph(&graph, e)))
}
fn entry_in_graph(graph: &dag::Graph, e: &Entry) -> bool {
    e.meta.node.map_or_else(
        || graph.confirmed(e.author, e.meta.payload),
        |id| graph.known(&id),
    ) && e.meta.votes.iter().all(|id| graph.known(id))
}
pub(super) fn forget(code: &str) -> std::io::Result<()> {
    let mut _guard = None;
    if !cfg!(test)
        && let Ok(t) = parse_ticket(code)
    {
        _guard = succession::lock(&t).map_err(std::io::Error::other)?;
        if t.anchor().is_none() {
            custom::forget(&t)?;
        }
    }
    if !cfg!(test)
        && let Ok(ticket) = parse_ticket(code)
        && let Some(file) = path(&ticket)
        && (file.try_exists()?
            || (file.with_extension("pin").try_exists()?
                || file.with_extension("pin2").try_exists()?))
    {
        let room = scope(&ticket);
        // Current archives never hold the identity secret. A damaged
        // segment must not prevent explicitly forgetting the room.
        let old = if (file.with_extension("pin").try_exists()?
            || file.with_extension("pin2").try_exists()?)
            && identity::view()
                .map_err(std::io::Error::other)?
                .items
                .iter()
                .any(|i| i.room == room)
        {
            None
        } else {
            load(&file, &room).map_err(std::io::Error::other)?.0
        };
        identity::reset_device(room, old.as_ref(), nearby::label(nearby::tag(&ticket)))
            .map_err(std::io::Error::other)?;
        segments::prune::clear_stage(&file, room).map_err(std::io::Error::other)?;
        segments::forget(&file)?;
    }
    if !cfg!(test)
        && let Ok(ticket) = parse_ticket(code)
    {
        crate::files::store::forget(scope(&ticket)).map_err(std::io::Error::other)?;
        if ticket.anchor().is_some() {
            succession::forget(&ticket).map_err(std::io::Error::other)?;
        }
    }
    Ok(())
}
#[derive(Serialize, Deserialize)]
struct Message<'a> {
    author: EndpointId,
    stamp: u64,
    nonce: [u8; 16],
    name: &'a str,
    text: &'a str,
    image: &'a [u8],
}
#[derive(Default, Serialize, Deserialize, Clone, Copy)]
struct Revision {
    number: u64,
    deleted: bool,
    reply: Option<Hash>,
}
#[derive(Default, Clone)]
pub struct Details {
    // Local-only association with the signed revision shown in this row.
    pub payload: Hash,
    pub markdown: bool,
    pub file: Option<Box<crate::files::Meta>>,
    // Local provenance only. Restored rows, edits and votes are not new deliveries.
    pub newly_synced: bool,
    // Only the first successful import of a remote document or its new revision.
    pub receipt_due: bool,
    pub sender: Option<Id>,
    pub classical: bool,
    pub missing_image: bool,
    pub id: Hash,
    pub reply: Option<Hash>,
    pub revision: u64,
    pub deleted: bool,
    pub editable: bool,
    pub counts: [u8; 32],
    pub extra: Vec<(String, u8, bool)>,
    pub selected: u32,
}
pub const PIN: &str = "📌";
impl Details {
    pub fn stoppable_file(&self, mine: bool) -> Option<&crate::files::Meta> {
        self.file
            .as_deref()
            .filter(|file| mine && self.editable && !self.deleted && !file.expired())
    }
    pub fn pin(&self) -> Option<bool> {
        self.extra
            .iter()
            .find(|(emoji, _, _)| emoji == PIN)
            .map(|(_, _, mine)| *mine)
    }
}
pub enum Change {
    Reply(Hash, String, Option<Frame>),
    Edit(Hash, String),
    Delete(Hash),
    StopSharing(Hash),
    React(Hash, String),
}
pub struct Post {
    pub details: Details,
    pub key: Hash,
    pub name: String,
    pub stamp: u64,
    pub body: String,
    pub image: Option<Frame>,
    pub mine: bool,
    pub historical: bool,
}
const V2: &[u8] = b"WaveRoom/chat/v2\0";
const FILE_V2: &[u8] = b"WaveRoom/store/v2\0";
const BUNDLE: &[u8] = b"WaveRoom/bundle/v2\0";
const V3: &[u8] = b"BitWave/chat/v3\0";
const V4: &[u8] = b"BitWave/chat/v4\0";
type Attachment = Option<(Hash, u32)>;

fn document_id(scope: &Hash, m: &Message<'_>, r: Revision) -> Result<Hash> {
    Ok(digest(&postcard::to_allocvec(&(
        V2, scope, m.author, m.stamp, m.nonce, m.name, r.reply,
    ))?))
}
fn event(target: Hash, r: Revision, payload: Hash) -> dag::Event {
    let action = if r.deleted {
        dag::Action::Delete
    } else if r.number > 0 {
        dag::Action::Edit
    } else if let Some(reply) = r.reply {
        dag::Action::Reply(reply)
    } else {
        dag::Action::Message
    };
    dag::Event {
        action,
        target,
        revision: r.number,
        payload,
    }
}
#[cfg(test)]
fn sign(scope: Hash, sk: &hybrid::Signer, m: &Message<'_>, state: Revision) -> Result<Frame> {
    let body = postcard::to_allocvec(&(scope, m, state))?;
    let signed = [V3, &body].concat();
    let mut raw = V3.to_vec();
    raw.extend(sk.sign(&signed)?);
    raw.extend(body);
    Ok(Arc::new(raw))
}
struct Document<'a> {
    message: Message<'a>,
    revision: Revision,
    id: Hash,
    legacy: bool,
    hybrid: bool,
    proof: Option<dag::Node>,
    attachment: Attachment,
    payload: Hash,
}
// The high half of the revision space is reserved for withdrawn offers.
// V4 clients compare revision numbers too. An offline caption edit cannot
// restore an offer. The remaining text can still be edited and deleted.
const FILE_STOPPED: u64 = 1 << 63;

// Signed content markers, following the existing file envelope convention.
// The original nonce, document ID and proof are retained across revisions.
const MARKDOWN: [u8; 4] = *b"BWM1";

pub(super) fn bulk_text(raw: &[u8]) -> bool {
    // Check the serialized frame including the signature, leaving space for the wire envelope.
    raw.len() > CONTROL_MAX - 256
}

impl Document<'_> {
    fn markdown(&self) -> bool {
        self.proof.is_some()
            && (self.message.nonce.starts_with(&MARKDOWN)
                || self
                    .message
                    .nonce
                    .starts_with(&crate::files::MARKDOWN_MAGIC))
    }
    fn file(&self) -> Option<(crate::files::Meta, &str)> {
        if self.revision.number < FILE_STOPPED
            && self.proof.is_some()
            && self.hybrid
            && self.attachment.is_none()
            && !self.revision.deleted
            && self.message.image.is_empty()
            && (self
                .message
                .nonce
                .starts_with(&crate::files::MARKDOWN_MAGIC)
                || self.message.nonce.starts_with(&crate::files::MAGIC)
                || self.message.nonce.starts_with(&crate::files::LEGACY_MAGIC))
        {
            let (meta, caption) = crate::files::Meta::decode(self.message.text)?;
            let legacy = meta.validity == crate::files::Validity::Legacy;
            (legacy == self.message.nonce.starts_with(&crate::files::LEGACY_MAGIC))
                .then_some((meta, caption))
        } else {
            None
        }
    }
    fn missing_image(&self) -> bool {
        self.attachment.is_some() && self.message.image.is_empty()
    }
    fn rank(&self, data: &[u8]) -> (bool, bool, u64, Hash, bool, bool, Hash) {
        // Equivalent proofs are one revision. Prefer an available attachment
        // before comparing proof representations, then converge on one copy.
        let key = self
            .proof
            .as_ref()
            .map_or_else(|| digest(data), dag::Node::id);
        (
            self.hybrid,
            self.revision.deleted,
            self.revision.number,
            key,
            !self.missing_image(),
            self.proof.as_ref().is_some_and(dag::Node::grouped),
            digest(data),
        )
    }
}
fn verify<'a>(scope: &Hash, raw: &'a [u8]) -> Result<Document<'a>> {
    ensure!(raw.len() <= MAX);
    let mut proof = None;
    let mut attachment = None;
    let mut payload = digest(raw);
    let hybrid = raw.starts_with(V3) || raw.starts_with(V4);
    let (m, revision, legacy) = if let Some(data) = raw.strip_prefix(V4) {
        let (node, body) = postcard::take_from_bytes::<dag::Node>(data)?;
        let ((room, mut m, r, spec), image) =
            postcard::take_from_bytes::<(Hash, Message, Revision, Attachment)>(body)?;
        ensure!(room == *scope && m.image.is_empty());
        let meta = postcard::to_allocvec(&(room, &m, r, spec))?;
        ensure!(
            meta == body[..body.len() - image.len()]
                && postcard::to_allocvec(&node)? == data[..data.len() - body.len()]
        );
        if let Some((hash, len)) = spec {
            ensure!(!r.deleted && (1..=crate::picture::LIMIT).contains(&(len as usize)));
            ensure!(image.is_empty() || (len as usize == image.len() && digest(image) == hash));
            m.image = image;
        } else {
            ensure!(image.is_empty());
        }
        payload = digest(&[V4, &meta].concat());
        node.verify_document(
            scope,
            m.author,
            &event(document_id(scope, &m, r)?, r, payload),
        )?;
        proof = Some(node);
        attachment = spec;
        (m, r, false)
    } else {
        let (start, legacy) = if hybrid {
            (V3.len() + hybrid::LEN, false)
        } else {
            let start = 64 + DOMAIN.len();
            ensure!(start <= raw.len());
            let legacy = &raw[64..start] == DOMAIN;
            ensure!(legacy || &raw[64..start] == V2);
            (start, legacy)
        };
        ensure!(raw.get(start..start + 32) == Some(scope.as_slice()));
        let (m, tail) = postcard::take_from_bytes::<Message>(&raw[start + 32..])?;
        let revision = if legacy {
            ensure!(tail.is_empty());
            Revision::default()
        } else {
            let (r, rest) = postcard::take_from_bytes::<Revision>(tail)?;
            ensure!(rest.is_empty());
            r
        };
        if hybrid {
            hybrid::verify(
                m.author,
                &[V3, &raw[start..]].concat(),
                &raw[V3.len()..start],
            )?;
        } else {
            m.author
                .verify(&raw[64..], &Signature::from_bytes(raw[..64].try_into()?))?;
        }
        (m, revision, legacy)
    };
    ensure!(valid_name(m.name) && m.name.trim() == m.name);
    ensure!(m.stamp >= 1_700_000_000_000 && m.stamp <= now() + 300_000);
    if m.text.chars().count() > CHAT_LIMIT {
        // Count the caption without the generated, verified file descriptor.
        ensure!(
            proof.is_some()
                && m.text.len() <= 4 * CHAT_LIMIT + 2048
                && (m.nonce.starts_with(&crate::files::MARKDOWN_MAGIC)
                    || m.nonce.starts_with(&crate::files::MAGIC))
        );
        if revision.number == FILE_STOPPED {
            let (name, caption) = m
                .text
                .strip_prefix("📎 ")
                .and_then(|s| s.split_once("\nSdílení ukončeno.\n"))
                .context("Neplatný popisek ukončeného sdílení.")?;
            ensure!(
                name.len() <= 1024 && !name.contains('\n') && caption.chars().count() <= CHAT_LIMIT
            );
        } else {
            ensure!(revision.number < FILE_STOPPED && crate::files::Meta::decode(m.text).is_some());
        }
    }
    if revision.deleted {
        ensure!(revision.number > 0 && m.text.is_empty() && m.image.is_empty());
    } else {
        ensure!(!m.text.trim().is_empty() || !m.image.is_empty() || attachment.is_some());
    }
    ensure!(m.image.len() <= crate::picture::LIMIT);
    ensure!(
        !m.text
            .chars()
            .chain(m.name.chars())
            .any(|c| matches!(c,'\0'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    );
    if !m.image.is_empty() {
        crate::picture::format(m.image)?;
    }
    // Edits can only stay under the same ID with the original signing key.
    let id = if legacy {
        digest(raw)
    } else {
        document_id(scope, &m, revision)?
    };
    ensure!(revision.reply != Some(id));
    Ok(Document {
        proof,
        attachment,
        payload,
        hybrid,
        message: m,
        revision,
        id,
        legacy,
    })
}
pub mod backup;
mod content;
pub(crate) mod dag;
mod file_scan;
pub(crate) mod names;
mod reactions;
mod segments;
pub mod storage;
use content::Body;
pub(crate) use content::{Cursor, Direction, PAGE, PAGE_BYTES, Page, Scan};
pub(crate) use file_scan::{FilePage, FileScan};
use reactions::{Bundle, Vote};
// Run on a bounded blocking worker before admitting any fetched media.
pub(super) fn checked_page(
    scope: Hash,
    cursor: Cursor,
    id: Hash,
    size: u32,
    raw: Frame,
) -> Result<Frame> {
    ensure!(raw.len() == size as usize);
    let b = Bundle::parse(&scope, &raw)?;
    ensure!((b.doc.message.stamp, b.doc.id) == cursor);
    ensure!(digest(&raw) == id);
    Ok(raw)
}
pub(crate) mod transfer;
#[cfg(test)]
use transfer::open_history;
pub(super) fn validate_fetch(scope: Hash, expected: Hash, raw: Frame) -> Result<Frame> {
    ensure!(digest(&raw) == expected);
    let bundle = Bundle::parse(&scope, &raw)?;
    let m = bundle.doc.message;
    if !m.image.is_empty() {
        crate::picture::decode(m.image)?;
    }
    Ok(raw)
}
#[derive(Clone)]
struct Entry {
    deleted: bool,
    author: EndpointId,
    document: Hash,
    meta: content::Meta,
    id: Hash,
    stamp: u64,
    hash: Hash,
    mine: bool,
    size: usize,
    raw: Arc<Mutex<Body>>,
}
impl Entry {
    fn file_meta(&self, scope: &Hash) -> Result<crate::files::Meta> {
        let bytes = self.bytes()?;
        let b = Bundle::parse(scope, &bytes)?;
        ensure!(
            b.doc.id == self.id
                && b.doc.message.stamp == self.stamp
                && digest(b.raw) == self.document
                && b.doc.message.author == self.author
        );
        let (file, _) = b.doc.file().context("Nedostupná nabídka")?;
        Ok(file)
    }
}
type Snapshot = Vec<Entry>;
type Checkpoint = (Snapshot, segments::Frozen, Option<usize>, hybrid::Signer);
const FILE_V3: &[u8] = b"WaveRoom/store/v3\0";
#[cfg(test)]
fn save(file: &Path, entries: &[Entry], nodes: &[Arc<dag::Node>]) -> Result<()> {
    let dir = file.parent().context("Chybí složka")?;
    std::fs::create_dir_all(dir)?;
    let records = entries
        .iter()
        .map(|e| Ok((e.mine, e.bytes()?.as_ref().clone())))
        .collect::<Result<Vec<_>>>()?;
    let mut data = FILE_V3.to_vec();
    let headers = nodes.iter().map(Arc::as_ref).collect::<Vec<_>>();
    data.extend(postcard::to_allocvec(&(records, headers))?);
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(&history::protect(&data, true)?)?;
    temp.as_file_mut().sync_all()?;
    temp.persist(file)?;
    Ok(())
}
fn load(file: &Path, scope: &Hash) -> Result<(Option<SecretKey>, Snapshot, dag::Graph)> {
    let Some(plain) = segments::read(file, *scope)? else {
        return Ok((None, vec![], dag::Graph::default()));
    };
    let plain = zeroize::Zeroizing::new(plain);
    let mut graph = dag::Graph::default();
    let (secret, records) = if let Some(rows) = segments::restore(file, scope, &plain, &mut graph)?
    {
        if segments::paged(&plain) {
            return Ok((
                None,
                content::open(file, scope, rows, graph.journal_mut().proofs.clone())?,
                graph,
            ));
        }
        (None, rows)
    } else if let Some(data) = plain.strip_prefix(FILE_V3) {
        let ((rows, headers), tail) =
            postcard::take_from_bytes::<(Vec<(bool, &[u8])>, Vec<dag::Node>)>(data)?;
        ensure!(tail.is_empty() && headers.len() <= 16_384);
        for node in headers {
            graph.receive(scope, node)?;
        }
        ensure!(graph.outstanding() == 0, "Chybí část místního grafu.");
        (None, rows)
    } else if let Some(data) = plain.strip_prefix(FILE_V2) {
        let (key, records): ([u8; 32], Vec<(bool, &[u8])>) = postcard::from_bytes(data)?;
        (Some(SecretKey::from_bytes(&key)), records)
    } else {
        (None, postcard::from_bytes(plain.as_slice())?)
    };
    ensure!(records.len() <= COUNT);
    let mut total = 0;
    let entries = records
        .into_iter()
        .map(|(mine, data)| {
            total += data.len();
            ensure!(total <= BUDGET);
            let bundle = Bundle::parse(scope, data)?;
            let stamp = bundle.doc.message.stamp;
            Ok(Entry {
                deleted: bundle.doc.revision.deleted,
                author: bundle.doc.message.author,
                document: digest(bundle.raw),
                meta: content::Meta::from_bundle(&bundle)?,
                id: bundle.doc.id,
                stamp,
                hash: digest(data),
                mine,
                size: data.len(),
                raw: Body::new(Arc::new(data.to_vec())),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((secret, entries, graph))
}

// Only a replay hint. Old or corrupt hints must never authorize data.
fn read_progress(path: &Path, room: Hash) -> Result<usize> {
    ensure!(path.metadata()?.len() < 65536);
    let bytes = history::protect(&std::fs::read(path)?, false)?;
    let (key, start): (Hash, usize) = postcard::from_bytes(&bytes)?;
    ensure!(key == room);
    Ok(start)
}
fn flush_checkpoint(path: &Path, snapshot: Checkpoint, files: &mut content::Files) -> Result<()> {
    let (entries, frozen, resume, signer) = snapshot;
    let marker = path.with_extension("resume");
    if let Some(start) = resume {
        let data = postcard::to_allocvec(&(frozen.room(), start))?;
        segments::atomic(&marker, &history::protect(&data, true)?)?;
    }
    segments::write_checkpoint(path, &entries, frozen, files, &signer)?;
    if resume.is_none() && marker.try_exists()? {
        std::fs::remove_file(marker)?;
    }
    Ok(())
}
// Keep a single pending snapshot so disk I/O and DPAPI never stall QUIC audio.
struct Writer {
    failed: Arc<AtomicBool>,
    pending: Arc<Mutex<Option<Checkpoint>>>,
    wake: Option<stdq::SyncSender<()>>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Writer {
    fn new(path: PathBuf, events: stdq::SyncSender<Output>) -> Result<Self> {
        let marker = path.with_extension("dirty");
        std::fs::create_dir_all(path.parent().context("Chybí složka.")?)?;
        use std::os::windows::fs::OpenOptionsExt;
        let guard = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .share_mode(0)
            .open(&marker)?;
        guard.sync_all()?;
        let failed = Arc::new(AtomicBool::new(false));
        let broken = failed.clone();
        let pending = Arc::new(Mutex::new(None::<Checkpoint>));
        let current = pending.clone();
        let (wake, rx) = stdq::sync_channel(1);
        let worker = std::thread::Builder::new()
            .name("chat-store".into())
            .spawn(move || {
                let mut files=content::Files::default();
                let mut closing=None;
                while rx.recv().is_ok() {
                    // Coalesce bursts. Closing the channel flushes immediately.
                    let deadline = Instant::now() + Duration::from_millis(150);
                    while Instant::now() < deadline
                        && rx
                            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                            .is_ok()
                    {}
                    let Some(snapshot) = current.lock().unwrap().take() else {
                        continue;
                    };
                    closing=Some((snapshot.1.room(),snapshot.3.clone(),snapshot.1.can_prune()));
                    if flush_checkpoint(&path,snapshot,&mut files).is_err() {
                        broken.store(true,Ordering::Release);
                        let _ = events
                            .try_send(Output::ChatError("Archiv nelze uložit. Podepisování je pozastaveno. Zkontroluj volné místo a znovu se připoj.".into()));
                        crate::wake_background();
                    }
                }
                if let Some((room,key,true))=closing && storage::permanent_enabled()
                    && !broken.load(Ordering::Acquire) && segments::prune::run(&path,room,&key).is_err(){
                    let _=storage::Footprint::report(&path,None);
                    let _=events.try_send(Output::ChatError("Trvalá kompakce se nedokončila. Zkontroluj místo na disku a znovu otevři místnost.".into()));
                }
                drop(guard);
                if !broken.load(Ordering::Acquire){let _=std::fs::remove_file(marker);}
            })?;
        Ok(Self {
            failed,
            pending,
            wake: Some(wake),
            worker: Some(worker),
        })
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        self.wake.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
#[derive(Clone)]
pub(super) struct Credentials {
    signer: hybrid::Signer,
    device: SecretKey,
    scope: Hash,
}
impl Credentials {
    pub fn bind(&self, endpoint: EndpointId, channel: Hash) -> Result<Vec<u8>> {
        let author = *self.signer.public().as_bytes();
        let device = *self.device.public().as_bytes();
        let body = postcard::to_allocvec(&(
            b"BitWave/device/2",
            self.scope,
            endpoint,
            channel,
            author,
            device,
        ))?;
        Ok(postcard::to_allocvec(&(
            author,
            device,
            self.signer.sign(&body)?,
            self.device.sign(&body).to_bytes().to_vec(),
        ))?)
    }
}
pub(super) struct Archive {
    secret: hybrid::Signer,
    legacy: Option<hybrid::Signer>,
    device: SecretKey,
    pub graph: dag::Graph,
    pub scope: Hash,
    entries: Snapshot,
    cleanup: storage::Cleanup,
    recent: VecDeque<Hash>,
    // Only active workers and the per-peer read cache keep these flags alive.
    file_watches: BTreeMap<Hash, Weak<AtomicBool>>,
    writer: Option<Writer>,
    resume: Option<usize>,
    repair: Option<segments::repair::Repair>,
    pub restored: Vec<Post>,
}
pub(super) enum Origin<'a> {
    Local,
    Direct(Hash, &'a str, bool),
    History,
    Page,
}
impl Bundle<'_> {
    fn check_epoch(&self, graph: &dag::Graph) -> Result<()> {
        if graph.fence.is_some() {
            if let Some(node) = &self.doc.proof {
                graph.check_epoch(node)?;
            } else {
                ensure!(
                    graph.confirmed(self.doc.message.author, self.doc.payload),
                    "Chybí potvrzení staré zprávy."
                );
            }
            for vote in self.votes.values() {
                graph.check_epoch(&vote.proof()?.context("Chybí důkaz reakce.")?)?;
            }
        }
        Ok(())
    }
}
#[cfg(test)]
pub(crate) fn receipt_profile(pixels: Vec<u8>) -> (Hash, names::Names) {
    let mut room = Archive::new(&Ticket(rand::random(), Route::Dht));
    room.set_avatar(pixels).unwrap();
    (room.public(), room.names().clone())
}
impl Archive {
    pub fn new(ticket: &Ticket) -> Self {
        Self {
            legacy: None,
            secret: hybrid::Signer::fresh(),
            device: SecretKey::from_bytes(&rand::random()),
            graph: dag::Graph::for_ticket(ticket),
            scope: scope(ticket),
            entries: vec![],
            cleanup: Default::default(),
            recent: VecDeque::new(),
            file_watches: BTreeMap::new(),
            writer: None,
            resume: None,
            repair: None,
            restored: vec![],
        }
    }
    #[cfg(test)]
    pub(super) fn set_test_profile(&mut self, signer: hybrid::Signer) {
        self.secret = signer;
    }
    pub(super) fn custom_signer(&self) -> &hybrid::Signer {
        &self.secret
    }
    pub fn use_profile(&mut self) -> Result<()> {
        self.secret = identity::profile_key()?;
        Ok(())
    }
    fn signing_key(&self, author: EndpointId) -> Option<&hybrid::Signer> {
        if self.secret.public() == author {
            Some(&self.secret)
        } else {
            self.legacy.as_ref().filter(|k| k.public() == author)
        }
    }
    fn restore(&mut self, ticket: &Ticket) -> Result<PathBuf> {
        let file = path(ticket).context("Chybí složka")?;
        let (old, entries, graph) = load(&file, &self.scope)?;
        self.graph = graph;
        self.graph.set_epoch(epoch::Fence::from_ticket(ticket))?;
        let progress = file.with_extension("resume");
        if progress.try_exists()? {
            let start = read_progress(&progress, self.scope).unwrap_or_default();
            self.resume = Some(start.min(self.graph.len()));
        }
        (self.secret, self.device, self.legacy) =
            identity::acquire(self.scope, old.as_ref(), nearby::label(nearby::tag(ticket)))?;
        self.restored = self.install_records(entries)?;
        Ok(file)
    }
    pub fn persist(&mut self, ticket: &Ticket, events: stdq::SyncSender<Output>) -> Result<()> {
        if let Some(file) = path(ticket) {
            backup::ready(&file, ticket)?;
        }
        if let Some(file) = path(ticket)
            && (file.with_extension("prune").try_exists()?
                || file.with_extension("scratch").try_exists()?)
        {
            // A second process may see the retirement journal during a
            // running migration. Respect the writer's exclusive room lock.
            use std::os::windows::fs::OpenOptionsExt;
            let _guard = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .share_mode(0)
                .open(file.with_extension("dirty"))?;
            segments::prune::resume(&file, self.scope)?;
        }
        let file = match self.restore(ticket) {
            Ok(path) => path,
            Err(error) => {
                let file = path(ticket).context("Chybí složka.")?;
                let Ok(repair) = segments::repair::Repair::plan(&file, self.scope) else {
                    return Err(error);
                };
                (self.secret, self.device, self.legacy) =
                    identity::acquire(self.scope, None, nearby::label(nearby::tag(ticket)))?;
                self.repair = Some(repair);
                let _=events.try_send(Output::ChatError("Poškozený segment historie. Čekám na ověřenou kopii od členů. Podepisování je pozastaveno.".into()));
                file
            }
        };
        let interrupted = file.with_extension("dirty").try_exists()? || !file.try_exists()?;
        let writer = Writer::new(file, events)?;
        if interrupted {
            // The crash may have happened after dispatch but before flush.
            // Never reuse a possibly consumed counter on this device.
            let title = nearby::label(nearby::tag(ticket));
            identity::reset_device(self.scope, None, title.clone())?;
            (self.secret, self.device, self.legacy) = identity::acquire(self.scope, None, title)?;
        }
        self.writer = Some(writer);
        self.compact_groups(2)?;
        self.checkpoint();
        Ok(())
    }
    pub(super) fn administrative_device(&self)->SecretKey{self.device.clone()}
    pub fn device(&self) -> Hash {
        *self.device.public().as_bytes()
    }
    pub fn seal_page(&self, nodes: Vec<dag::Node>) -> Result<dag::Batch> {
        dag::Batch::new(&self.secret, self.scope, nodes)
    }
    pub fn credentials(&self) -> Result<Credentials> {
        self.secret.remember()?;
        if let Some(key) = &self.legacy {
            key.remember()?;
        }
        Ok(Credentials {
            signer: self.secret.clone(),
            device: self.device.clone(),
            scope: self.scope,
        })
    }
    pub fn check_binding(
        &self,
        endpoint: EndpointId,
        channel: Hash,
        bytes: &[u8],
    ) -> Result<(Hash, Hash)> {
        ensure!(bytes.len() <= hybrid::LEN + 256);
        let ((author, device, a, d), tail) =
            postcard::take_from_bytes::<(Hash, Hash, Vec<u8>, Vec<u8>)>(bytes)?;
        ensure!(tail.is_empty() && author != device);
        let body = postcard::to_allocvec(&(
            b"BitWave/device/2",
            self.scope,
            endpoint,
            channel,
            author,
            device,
        ))?;
        let root = EndpointId::from_bytes(&author)?;
        let key = EndpointId::from_bytes(&device)?;

        key.verify(&body, &Signature::from_bytes(d.as_slice().try_into()?))?;
        ensure!(
            !self.repair.as_ref().is_some_and(|r| r.blocked((root, key)))
                && !self.graph.blocked(root, key),
            "Pozastavený klíč zařízení."
        );
        hybrid::verify(root, &body, &a)?;
        Ok((author, device))
    }
    // A verified deletion is authoritative even when the small content cache
    // of every online peer has already evicted the signed tombstone.
    pub fn purge_deleted(&mut self) -> Vec<Post> {
        self.file_watches.retain(|_, flag| flag.strong_count() > 0);
        let mut updates = vec![];
        self.entries.retain(|entry| {
            if entry.deleted {
                return true;
            }
            // The DAG may reach us before the updated message body.
            if self.file_watches.contains_key(&entry.id)
                && self.graph.stale(entry.author, entry.id, FILE_STOPPED - 1)
                && let Some(flag) = self
                    .file_watches
                    .remove(&entry.id)
                    .and_then(|w| w.upgrade())
            {
                flag.store(true, Ordering::Release);
            }
            let Some(revision) = self.graph.deleted(entry.author, entry.id) else {
                return true;
            };
            if let Ok(bytes) = entry.bytes()
                && let Ok(bundle) = Bundle::parse(&self.scope, &bytes)
            {
                updates.push(Post {
                    details: Details {
                        id: entry.id,
                        revision,
                        deleted: true,
                        ..Default::default()
                    },
                    key: *entry.author.as_bytes(),
                    name: bundle.doc.message.name.to_owned(),
                    stamp: entry.stamp,
                    body: String::new(),
                    image: None,
                    mine: entry.mine,
                    historical: true,
                });
            }
            false
        });
        updates
    }
    #[cfg(test)]
    pub fn test_damage(&mut self, file: &Path) -> Result<()> {
        segments::commit(file, &self.entries, self.graph.freeze(self.scope))?;
        let path = std::fs::read_dir(file.with_extension("dag"))?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().unwrap() == "seg")
            .unwrap();
        std::fs::write(&path, b"torn")?;
        self.repair = Some(segments::repair::Repair::plan(file, self.scope)?);
        self.graph = Default::default();
        Ok(())
    }
    #[cfg(test)]
    pub fn test_compact(&mut self, file: &Path) -> Result<()> {
        ensure!(self.writer.is_none());
        segments::commit(file, &self.entries, self.graph.freeze(self.scope))?;
        ensure!(segments::prune::run(file, self.scope, &self.secret)? == 1);
        (_, self.entries, self.graph) = load(file, &self.scope)?;
        Ok(())
    }
    #[cfg(test)]
    pub fn seed(&mut self, n: usize) {
        for i in 0..n {
            let target = digest(&i.to_le_bytes());
            self.graph
                .append(
                    self.scope,
                    &self.secret,
                    &self.device,
                    dag::Event {
                        action: dag::Action::Message,
                        target,
                        revision: 0,
                        payload: target,
                    },
                )
                .unwrap();
        }
    }
    pub fn repairing(&self) -> bool {
        self.repair.is_some()
    }
    pub fn repair_request(&self) -> Vec<Hash> {
        self.repair.as_ref().map_or_else(Vec::new, |r| r.request())
    }
    pub fn repair_accept(&mut self, ids: &[Hash], nodes: Vec<dag::Node>) -> Result<()> {
        if let Some(r) = &mut self.repair {
            r.accept(ids, nodes)?;
        }
        Ok(())
    }
    pub fn repair_poll(&mut self) -> Result<Option<Vec<Post>>> {
        let Some(repair) = self.repair.as_mut() else {
            return Ok(None);
        };
        let Some((entries, graph)) = repair.poll()? else {
            return Ok(None);
        };
        // Build a detached archive: a failed replay cannot replace the last
        // committed state or grant permission to sign.
        let mut candidate = Self {
            secret: self.secret.clone(),
            legacy: self.legacy.clone(),
            device: self.device.clone(),
            scope: self.scope,
            graph,
            entries: vec![],
            cleanup: Default::default(),
            recent: VecDeque::new(),
            file_watches: BTreeMap::new(),
            writer: None,
            resume: None,
            repair: None,
            restored: vec![],
        };
        candidate.graph.set_epoch(self.graph.fence.clone())?;
        let posts = candidate.install_records(entries)?;
        candidate.writer = self.writer.take();
        *self = candidate;
        self.checkpoint();
        Ok(Some(posts))
    }
    pub(super) fn rotation_snapshot(&mut self) -> Result<(hybrid::Signer, Vec<Hash>, Vec<Hash>)> {
        ensure!(
            self.writable()
                && self.resume.is_none()
                && self.graph.outstanding() == 0
                && self.graph.conflicts() == 0
                && self.entries.iter().all(|e| entry_in_graph(&self.graph, e))
                && self
                    .graph
                    .fence
                    .as_ref()
                    .is_none_or(|f| f.complete(&self.graph)),
            "Počkej na ověření celé historie bez konfliktů."
        );
        ensure!(
            cfg!(test) || self.writer.is_some(),
            "Nejdřív ulož místnost."
        );
        let ids = self.graph.snapshot_ids();
        let heads = self.graph.heads();
        self.checkpoint();
        if let Some(w) = self.writer.take() {
            let failure = w.failed.clone();
            drop(w);
            ensure!(
                !failure.load(Ordering::Acquire),
                "Zápis historie selhal. Změna nebyla provedena."
            );
        }
        Ok((self.secret.clone(), ids, heads))
    }
    pub fn writable(&self) -> bool {
        !self.repairing()
            && self
                .writer
                .as_ref()
                .is_none_or(|w| !w.failed.load(Ordering::Acquire))
    }
    pub fn begin_catchup(&mut self) -> usize {
        let start = *self.resume.get_or_insert(self.graph.len());
        self.checkpoint();
        start
    }
    pub fn end_catchup(&mut self) {
        if self.resume.take().is_some() {
            self.checkpoint();
        }
    }
    pub fn compact_groups(&mut self, limit: usize) -> Result<usize> {
        if !self.writable() {
            return Ok(0);
        }
        let mut count = self.graph.certify(&self.secret, &self.device, limit)?;
        if let Some(key) = &self.legacy {
            count += self.graph.certify(key, &self.device, limit - count)?;
        }
        Ok(count)
    }
    pub fn checkpoint(&self) {
        if !self.writable() {
            return;
        }
        if let Some(writer) = &self.writer {
            *writer.pending.lock().unwrap() = Some((
                self.entries.clone(),
                self.graph.freeze(self.scope),
                self.resume,
                self.secret.clone(),
            ));
            let _ = writer.wake.as_ref().unwrap().try_send(());
        }
    }
    pub fn revoke(&mut self, device: Hash) -> Result<()> {
        ensure!(
            device != self.device()
                && self
                    .graph
                    .devices(self.secret.public())
                    .contains(&(device, false)),
            "Neznámé nebo aktivní zařízení."
        );
        ensure!(
            self.writable(),
            "Archiv nelze uložit. Podepisování je pozastaveno."
        );
        self.graph.append(
            self.scope,
            &self.secret,
            &self.device,
            dag::Event {
                action: dag::Action::Revoke(device),
                target: device,
                revision: 0,
                payload: [0; 32],
            },
        )?;
        self.checkpoint();
        Ok(())
    }
    pub fn is_blocked(&self, key: Hash, device: Hash) -> bool {
        match (
            EndpointId::from_bytes(&key),
            EndpointId::from_bytes(&device),
        ) {
            (Ok(k), Ok(d)) => self.graph.blocked(k, d),
            _ => true,
        }
    }
    pub fn status(&self, members: Vec<(String, Hash, Hash)>) -> identity::Status {
        let heads = self.graph.heads();
        identity::Status {
            storage: self.usage(),
            room: self.scope,
            own: self.public(),
            device: self.device(),
            members,
            devices: self.graph.devices(self.secret.public()),
            heads: heads.len(),
            events: self.graph.len(),
            classical: self.graph.classical_count(),
            wait_for_trust: false,
            archived: self.graph.archived(),
            remaining: 0,
            syncing: false,
            older: false,
            persistent: self.writer.is_some(),
            failed: !self.writable() && !self.repairing(),
            repairing: self.repair.as_ref().map(|r| r.remaining()),
            missing: self.graph.outstanding(),
            conflicts: self.graph.conflicts(),
            edits: self.graph.edit_conflicts(),
            confirmed: self
                .entries
                .iter()
                .filter(|e| self.graph.confirmed(e.author, e.meta.payload))
                .count(),
            records: self.entries.len(),
            checkpoint: digest(heads.as_flattened()),
        }
    }
    fn receipt_entry(&self, r: super::receipts::Revision) -> Option<&Entry> {
        if !r.valid() {
            return None;
        }
        let entry = &self.entries[self
            .entries
            .binary_search_by_key(&(r.stamp, r.id), Entry::cursor)
            .ok()?];
        (!entry.deleted && entry.meta.payload == r.payload).then_some(entry)
    }
    pub(super) fn receipt_for(&self, r: super::receipts::Revision, author: Hash) -> bool {
        self.receipt_entry(r)
            .is_some_and(|e| *e.author.as_bytes() == author)
    }
    pub(super) fn retry_post(&self, r: super::receipts::Revision) -> Result<(Frame, bool)> {
        let entry = self
            .receipt_entry(r)
            .context("Zpráva už byla změněna nebo smazána.")?;
        ensure!(*entry.author.as_bytes() == self.public() && entry.mine);
        let bytes = entry.bytes()?;
        let b = Bundle::parse(&self.scope, &bytes)?;
        ensure!(b.doc.id == r.id && b.doc.payload == r.payload);
        Ok((Arc::new(b.raw.to_vec()), !b.doc.message.image.is_empty()))
    }
    #[cfg(test)]
    pub fn ids(&self) -> Vec<Hash> {
        self.select(Direction::Latest).ids()
    }
    pub fn has(&self, hash: &Hash) -> bool {
        self.recent.contains(hash)
            || self
                .entries
                .iter()
                .any(|e| &e.hash == hash || e.meta.evicted.as_ref() == Some(hash))
    }
    pub fn indexed(&self, cursor: Cursor) -> Option<Hash> {
        self.entries
            .binary_search_by_key(&cursor, Entry::cursor)
            .ok()
            .map(|i| self.entries[i].hash)
    }
    pub fn stored(&self, hash: &Hash) -> bool {
        self.entries.iter().any(|e| &e.hash == hash)
    }
    pub fn public(&self) -> Hash {
        *self.secret.public().as_bytes()
    }
    fn find(&self, id: Hash) -> Result<Frame> {
        let entry = self
            .entries
            .iter()
            .find(|e| e.id == id)
            .context("Zpráva už není v historii.")?;
        entry.bytes()
    }
    fn prepare_document(&mut self, mut m: Message<'_>, r: Revision) -> Result<Frame> {
        let signer = self
            .signing_key(m.author)
            .context("Tuto zprávu nemůžeš změnit.")?
            .clone();
        let image = std::mem::take(&mut m.image);
        ensure!(image.len() <= crate::picture::LIMIT);
        let spec = (!image.is_empty()).then(|| (digest(image), image.len() as u32));
        let meta = postcard::to_allocvec(&(self.scope, &m, r, spec))?;
        let e = event(
            document_id(&self.scope, &m, r)?,
            r,
            digest(&[V4, &meta].concat()),
        );
        let node = self.graph.prepare(self.scope, &signer, &self.device, e)?;
        Ok(Arc::new(
            [V4, &postcard::to_allocvec(&node)?, &meta, image].concat(),
        ))
    }
    pub fn create(
        &mut self,
        name: &str,
        text: &str,
        image: &[u8],
        reply: Option<Hash>,
    ) -> Result<Frame> {
        self.create_post(name, text, image, reply, false)
    }
    // Called on the mesh thread immediately after validating the signed offer.
    pub fn watch_file(&mut self, id: Hash) -> Arc<AtomicBool> {
        if let Some(flag) = self.file_watches.get(&id).and_then(Weak::upgrade) {
            return flag;
        }
        self.file_watches.retain(|_, flag| flag.strong_count() > 0);
        let flag = Arc::new(AtomicBool::new(false));
        self.file_watches.insert(id, Arc::downgrade(&flag));
        flag
    }

    pub fn stop_sharing(&mut self, id: Hash) -> Result<Frame> {
        let bytes = self.find(id)?;
        let doc = Bundle::parse(&self.scope, &bytes)?.doc;
        ensure!(
            self.signing_key(doc.message.author).is_some(),
            "Sdílení může ukončit jen odesílatel souboru."
        );
        let (file, caption) = doc.file().context("Soubor se už nesdílí.")?;
        ensure!(
            !self.graph.stale(doc.message.author, id, FILE_STOPPED - 1),
            "Soubor se už nesdílí."
        );
        // Plain text is also safe to display on older clients. The signed
        // replacement no longer contains a file descriptor, token or hashes.
        let mut text = format!("📎 {}\nSdílení ukončeno.", file.name);
        if !caption.is_empty() {
            text.push('\n');
            text.push_str(caption);
        }
        let mut revision = doc.revision;
        revision.number = FILE_STOPPED;
        self.prepare_document(
            Message {
                text: &text,
                ..doc.message
            },
            revision,
        )
    }

    // A long download must not scan the whole archive for every MiB.
    pub fn file_current(&self, id: Hash, stamp: u64, version: Hash) -> bool {
        self.entries
            .binary_search_by_key(&(stamp, id), |e| (e.stamp, e.id))
            .is_ok_and(|i| {
                let e = &self.entries[i];
                !e.deleted
                    && e.document == version
                    && !self.graph.stale(e.author, id, FILE_STOPPED - 1)
            })
    }
    pub fn file_stamp(&self, id: Hash) -> Option<u64> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.id == id && !e.deleted)
            .map(|e| e.stamp)
    }
    // Snapshot one signed record on the mesh thread. Disk access and signature
    // verification are deferred to the caller's blocking worker.
    pub fn probe_offer(
        &self,
        stamp: u64,
        id: Hash,
    ) -> Result<(
        Hash,
        impl FnOnce() -> Result<crate::files::Meta> + Send + 'static + use<>,
    )> {
        let index = self
            .entries
            .binary_search_by_key(&(stamp, id), |e| (e.stamp, e.id))
            .ok()
            .context("Nedostupná nabídka")?;
        let entry = self.entries[index].clone();
        ensure!(
            !entry.deleted && !self.graph.stale(entry.author, id, FILE_STOPPED - 1),
            "Sdílení souboru bylo ukončeno."
        );
        let scope = self.scope;
        Ok((*entry.author.as_bytes(), move || entry.file_meta(&scope)))
    }
    pub fn offered_file(&self, id: Hash) -> Result<(Hash, u64, Hash, crate::files::Meta)> {
        let entry = self
            .entries
            .iter()
            .rev()
            .find(|e| e.id == id && !e.deleted)
            .context("Nedostupná nabídka")?;
        ensure!(
            !self.graph.stale(entry.author, id, FILE_STOPPED - 1),
            "Sdílení souboru bylo ukončeno."
        );
        let file = entry.file_meta(&self.scope)?;
        Ok((*entry.author.as_bytes(), entry.stamp, entry.document, file))
    }
    pub fn create_post(
        &mut self,
        name: &str,
        text: &str,
        image: &[u8],
        reply: Option<Hash>,
        file: bool,
    ) -> Result<Frame> {
        if let Some(id) = reply {
            ensure!(
                !Bundle::parse(&self.scope, &self.find(id)?)?
                    .doc
                    .revision
                    .deleted,
                "Zpráva byla smazána."
            );
        }
        let mut nonce: [u8; 16] = rand::random();
        // Offers without captions need no Markdown marker and remain readable
        // by previous clients. New formatted captions use the versioned tag.
        let marker = if !file {
            MARKDOWN
        } else if crate::files::Meta::decode(text).is_some_and(|(_, caption)| caption.is_empty()) {
            crate::files::MAGIC
        } else {
            crate::files::MARKDOWN_MAGIC
        };
        nonce[..4].copy_from_slice(&marker);
        let m = Message {
            author: self.secret.public(),
            stamp: now(),
            nonce,
            name,
            text,
            image,
        };
        self.prepare_document(
            m,
            Revision {
                reply,
                ..Default::default()
            },
        )
    }
    pub fn revise(&mut self, id: Hash, text: Option<&str>) -> Result<Frame> {
        let bytes = self.find(id)?;
        let bundle = Bundle::parse(&self.scope, &bytes)?;
        ensure!(
            text.is_none() || !bundle.doc.missing_image(),
            "Nejdřív znovu stáhni přílohu."
        );
        let offer = bundle.doc.file();
        if let Some(body) = text {
            if offer.is_some() {
                ensure!(
                    !self
                        .graph
                        .stale(bundle.doc.message.author, id, FILE_STOPPED - 1),
                    "Sdílení souboru bylo ukončeno."
                );
            } else if bundle.doc.revision.number >= FILE_STOPPED {
                ensure!(
                    crate::files::Meta::decode(body.trim()).is_none(),
                    "Pro nové sdílení vyber soubor znovu."
                );
            }
        }
        let encoded;
        let text = if let (Some((file, _)), Some(caption)) = (offer, text) {
            encoded = file.encode(caption)?;
            Some(encoded.as_str())
        } else {
            text
        };
        let Document {
            mut message,
            mut revision,
            legacy,
            ..
        } = bundle.doc;
        ensure!(!legacy && !revision.deleted, "Tuto zprávu nemůžeš změnit.");
        revision.number = revision.number.checked_add(1).context("Limit úprav")?;
        revision.deleted = text.is_none();
        message.text = text.unwrap_or_default();
        if revision.deleted {
            message.image = &[];
        }
        ensure!(
            revision.deleted || !message.text.trim().is_empty() || !message.image.is_empty(),
            "Prázdnou zprávu nelze uložit."
        );
        self.prepare_document(message, revision)
    }
    pub fn toggle(&mut self, id: Hash, emoji: &str) -> Result<Vec<u8>> {
        let bytes = self.find(id)?;
        let bundle = Bundle::parse(&self.scope, &bytes)?;
        ensure!(
            self.writable() && !bundle.doc.revision.deleted,
            "Reakci nelze uložit."
        );
        let mut vote = Vote::toggle(&self.secret, bundle.votes.get(&self.secret.public()), emoji)?;
        let event = vote.event(&self.scope, &id)?;
        let proof = self
            .graph
            .prepare(self.scope, &self.secret, &self.device, event)?;
        vote.set_proof(&proof)?;
        Ok(postcard::to_allocvec(&(id, vote))?)
    }
    pub fn react(&mut self, bytes: &[u8], author: Hash) -> Result<Option<Post>> {
        ensure!(author == self.public());
        self.apply_reaction(bytes, author, true)
    }
    pub fn apply_reaction(
        &mut self,
        bytes: &[u8],
        author: Hash,
        local: bool,
    ) -> Result<Option<Post>> {
        ensure!(bytes.len() <= VOTE_MAX);
        let ((id, vote), tail) = postcard::take_from_bytes::<(Hash, Vote)>(bytes)?;
        ensure!(tail.is_empty() && vote.author.as_bytes() == &author && vote.hybrid());
        let original = self.find(id)?;
        let mut bundle = Bundle::parse(&self.scope, &original)?;
        let proof = vote.proof()?.context("Chybí podpis uzlu reakce.")?;
        ensure!(!self.graph.blocked(vote.author, proof.signer().1));
        bundle.apply(&self.scope, vote)?;
        let raw = bundle.pack()?;

        if local && !self.has(&digest(&raw)) {
            ensure!(
                self.writable(),
                "Archiv nelze uložit. Podepisování je pozastaveno."
            );
            self.graph.commit_document(proof, self.device.public())?;
            let _ = self.compact_groups(1);
        }
        self.insert(raw, Origin::History)
    }
    // Private visits never spill to disk. Pin the latest page and let the UI
    // own any old pages being read, which can be requested again from peers.
    pub fn trim_volatile(&mut self) {
        if self.writer.is_some() {
            return;
        }
        let mut bytes = 0;
        let keep = self
            .entries
            .iter()
            .rev()
            .take(768)
            .take_while(|e| {
                bytes += e.size;
                bytes <= 4 * PAGE_BYTES
            })
            .count();
        self.entries.drain(..self.entries.len() - keep);
    }
    pub fn insert(&mut self, raw: Frame, origin: Origin<'_>) -> Result<Option<Post>> {
        self.insert_checked(raw,origin,None)
    }
    pub fn insert_checked(&mut self,raw:Frame,origin:Origin<'_>,board:Option<&custom::Board>)->Result<Option<Post>> {
        ensure!(!self.repairing(), "Probíhá obnova historie.");
        let incoming = digest(&raw);
        if self.has(&incoming) && (!matches!(origin, Origin::Page) || self.stored(&incoming)) {
            return Ok(None);
        }
        let mut bundle = Bundle::parse(&self.scope, &raw)?;
        bundle.check_epoch(&self.graph)?;
        if matches!(origin, Origin::Direct(..) | Origin::Local) {
            ensure!(
                bundle.doc.proof.is_some()
                    && !bundle.doc.missing_image()
                    && bundle.votes.values().all(Vote::hybrid),
                "Chybí hybridní podpis."
            );
        }
        if let Origin::Direct(author, name, photo) = origin {
            let doc = &bundle.doc;
            // A peer may relay an older key's signed revision of a known document.
            // Bundle::parse verified the signature and room-bound document ID.
            let known_edit = doc.revision.number > 0
                && self
                    .entries
                    .iter()
                    .any(|e| e.id == doc.id && e.author == doc.message.author);
            ensure!(doc.hybrid && (doc.message.author.as_bytes() == &author || known_edit));
            ensure!(doc.revision.number > 0 || doc.message.name == name);
            ensure!(photo == (!doc.message.image.is_empty() || bulk_text(&raw)));
        }
        let id = bundle.doc.id;
        let old = self.entries.iter().position(|e| e.id == id);
        let info = bundle.doc.revision;
        if let Some(board)=board {
            use custom::moderation as md;
            let author=*bundle.doc.message.author.as_bytes();
            // The signed document and each vote have independent authors.
            // A relay is not the author. A deletion remains possible.
            let attachment=!bundle.doc.message.image.is_empty() || bundle.doc.attachment.is_some() || bundle.doc.file().is_some();
            if !info.deleted && (board.hidden(author,id) || board.blocked(author,md::CHAT) ||
                attachment && board.blocked(author,md::FILES)) {return Ok(None);}
            bundle.votes.retain(|key,_|!board.blocked(*key.as_bytes(),md::REACT));
        }
        // An older envelope can carry newer signed votes. Merge those into
        // the cached document without replacing its higher revision.
        if !info.deleted
            && old.is_none()
            && self.graph.stale(bundle.doc.message.author, id, info.number)
        {
            return Ok(None);
        }
        if matches!(origin, Origin::Local) {
            let signer = self
                .signing_key(bundle.doc.message.author)
                .context("Neznámý autor.")?
                .clone();
            ensure!(signer.public() == self.secret.public() || (info.number > 0 && old.is_some()));
            ensure!(
                self.writable(),
                "Archiv nelze uložit. Podepisování je pozastaveno."
            );
            self.graph.commit_document(
                bundle.doc.proof.clone().context("Chybí podpis uzlu.")?,
                self.device.public(),
            )?;
        }
        let mut legacy_mine = false;
        let mut removed_file = None;
        let previous_bytes;
        if let Some(i) = old {
            let previous = &self.entries[i];
            legacy_mine = previous.mine;
            // Background reconciliation must merge reactions without
            // silently refilling a deliberately discarded image.
            if previous.meta.evicted.is_some()
                && previous.meta.payload == bundle.doc.payload
                && !matches!(origin, Origin::Page)
                && bundle.doc.attachment.is_some()
            {
                bundle.raw = &bundle.raw[..bundle.raw.len() - bundle.doc.message.image.len()];
                bundle.doc.message.image = &[];
            }
            previous_bytes = previous.bytes()?;
            let previous = Bundle::parse(&self.scope, &previous_bytes)?;
            let prior_offer = previous.doc.file().map(|(m, _)| m);
            bundle.merge(previous);
            if prior_offer.is_some() && bundle.doc.file().map(|(m, _)| m) != prior_offer {
                removed_file = prior_offer;
            }
        }
        bundle
            .votes
            .retain(|key, v| !self.graph.stale_vote(*key, id, v.version));
        let document = digest(bundle.raw);
        let packed = bundle.pack()?;
        let hash = digest(&packed);
        if old.is_some_and(|i| self.entries[i].hash == hash) {
            self.recent.push_back(incoming);
            if self.recent.len() > 1024 {
                self.recent.pop_front();
            }
            return Ok(None);
        }
        let mut details = bundle.details(
            self.secret.public(),
            self.legacy.as_ref().map(hybrid::Signer::public),
        );
        let mine = details.editable || (bundle.doc.legacy && legacy_mine);
        details.receipt_due = !mine
            && !details.deleted
            && matches!(origin, Origin::Direct(..) | Origin::History)
            && old.is_none_or(|i| self.entries[i].meta.payload != details.payload);
        details.newly_synced = old.is_none() && matches!(origin, Origin::History);
        let historical = old.is_some()
            || details.revision != 0
            || matches!(origin, Origin::History | Origin::Page);
        let mut meta = content::Meta::from_bundle(&bundle)?;
        if let Some(i) = old
            && self.entries[i].meta.payload == meta.payload
        {
            let previous = &self.entries[i].meta;
            if previous.image == meta.image {
                meta.cached_at = previous.cached_at;
            }
            if meta.missing {
                meta.evicted = previous.evicted;
            }
        }
        let body = bundle
            .doc
            .file()
            .map_or(bundle.doc.message.text, |(_, caption)| caption)
            .to_owned();
        let m = bundle.doc.message;
        let stamp = m.stamp;
        let author = m.author;
        let post = Post {
            details,
            key: *m.author.as_bytes(),
            stamp,
            mine,
            historical,
            name: m.name.to_owned(),
            body,
            image: (!m.image.is_empty()).then(|| Arc::new(m.image.to_vec())),
        };
        if let Some(i) = old {
            self.entries.remove(i);
        }
        let index = self
            .entries
            .partition_point(|e| (e.stamp, e.id) < (stamp, id));
        self.entries.insert(
            index,
            Entry {
                deleted: post.details.deleted,
                author,
                document,
                meta,
                id,
                stamp,
                hash,
                mine,
                size: packed.len(),
                raw: Body::new(packed),
            },
        );
        if let Some(file) = removed_file {
            if let Some(flag) = self.file_watches.remove(&id).and_then(|w| w.upgrade()) {
                flag.store(true, Ordering::Release);
            }
            let scope = self.scope;
            let owner = self.public();
            let mine = post.mine;
            let cleanup = move || {
                if mine {
                    crate::files::store::remove(scope, &file);
                }
                crate::files::store::unshare(scope, id, owner, &file);
            };
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn_blocking(cleanup);
            } else {
                cleanup();
            }
        }
        self.recent.push_back(incoming);
        if self.recent.len() > 1024 {
            self.recent.pop_front();
        }
        if !matches!(origin, Origin::Page) {
            self.trim_volatile();
        }
        // An optional seal failure must not undo an already accepted message.
        // The background migration retries it and reports errors.
        if matches!(origin, Origin::Local) {
            let _ = self.compact_groups(1);
        }
        self.checkpoint();
        Ok(self.entries.iter().any(|e| e.hash == hash).then_some(post))
    }
}

pub(crate) fn migrate() -> Result<()> {
    if cfg!(test) {
        return Ok(());
    }
    for entry in history::History::load().entries {
        let ticket = parse_ticket(&entry.code)?;
        let Some(file) = path(&ticket) else { continue };
        if !file.try_exists()? {
            continue;
        }
        let room = scope(&ticket);
        if identity::view()?.items.iter().any(|i| i.room == room) {
            continue;
        }
        let (old, records, graph) = load(&file, &room)?;
        identity::acquire(room, old.as_ref(), entry.title)?;
        if old.is_some() {
            segments::commit(&file, &records, graph.freeze(room))?;
        }
    }
    Ok(())
}
pub(crate) struct Reader(Archive,custom::Board);
impl Reader {
    pub fn names(&self) -> names::Names {
        self.0.names().clone()
    }
    pub fn first(&mut self) -> Page {
        Page {
            direction: Direction::Latest,
            older: self.0.select_visible(Direction::Latest,&self.1).more(),
            newer: false,
            posts: std::mem::take(&mut self.0.restored),
        }
    }
    pub fn page(&self, dir: Direction) -> Result<Page> {
        self.0.select_visible(dir,&self.1).read()
    }
}
pub(crate) fn offline(code: &str) -> Result<Reader> {
    let ticket = parse_ticket(code)?;
    let mut archive = Archive::new(&ticket);
    archive.restore(&ticket)?;
    let names = std::mem::take(&mut archive.graph.names);
    archive.graph = Default::default();
    archive.graph.names = names;
    let board=custom::offline_board(&ticket)?;
    if board.active(now()).any(|o|matches!(o.action,custom::moderation::Action::Hide(_))){
        archive.restored=archive.select_visible(Direction::Latest,&board).read()?.posts;
    }
    Ok(Reader(archive,board))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn secret() -> hybrid::Signer {
        hybrid::Signer::fresh()
    }
    #[test]
    fn receipts_require_current_revision_room_and_author() -> Result<()> {
        use crate::net::receipts::Revision as Version;
        let t = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&t);
        let mut b = Archive::new(&t);
        let raw = a.create("Eva", "Zdravím", &[], None)?;
        let p = a.insert(raw.clone(), Origin::Local)?.unwrap();
        let k = Version::of(&p);
        assert!(a.receipt_for(k, a.public()) && !a.receipt_for(k, b.public()));
        assert!(!b.receipt_for(k, a.public()));
        let received = b.insert(raw, Origin::History)?.unwrap();
        assert!(received.details.receipt_due && b.receipt_for(k, a.public()));
        assert!(b.retry_post(k).is_err());
        let next = a.revise(p.details.id, Some("Změna"))?;
        let edit = a.insert(next.clone(), Origin::Local)?.unwrap();
        assert!(a.retry_post(k).is_err() && !a.receipt_for(k, a.public()));
        assert!(a.retry_post(Version::of(&edit)).is_ok());
        assert!(
            b.insert(next, Origin::History)?
                .unwrap()
                .details
                .receipt_due
        );
        assert!(!b.receipt_for(k, a.public()));
        let del = a.revise(p.details.id, None)?;
        a.insert(del, Origin::Local)?;
        assert!(!a.receipt_for(Version::of(&edit), a.public()));
        Ok(())
    }
    #[test]
    fn hybrid_binding_and_history_are_channel_and_scope_bound() -> Result<()> {
        let t = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&t);
        let b = Archive::new(&t);
        let ep = secret().public();
        let binding = a.credentials()?.bind(ep, [1; 32])?;
        assert_eq!(b.check_binding(ep, [1; 32], &binding)?.0, a.public());
        assert!(b.check_binding(ep, [2; 32], &binding).is_err());
        assert!(
            b.check_binding(secret().public(), [1; 32], &binding)
                .is_err()
        );
        let raw = a.create("Eva", "Nová", &[], None)?;
        let hash = digest(&raw);
        let sealed = a.seal_history(hash, raw.clone())?;
        assert_eq!(
            open_history(a.scope, a.public(), hash, (*sealed).clone())?,
            raw
        );
        assert!(open_history(a.scope, b.public(), hash, (*sealed).clone()).is_err());
        assert!(open_history(a.scope, a.public(), hash, (*raw).clone()).is_err());
        Ok(())
    }
    #[test]
    fn pre_upgrade_document_can_be_read_and_revised_but_not_sent_live() -> Result<()> {
        let t = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&t);
        let seed = rand::random();
        let ed = SecretKey::from_bytes(&seed);
        a.secret = hybrid::Signer::from_seeds(&seed, &rand::random())?;
        let msg = Message {
            author: ed.public(),
            stamp: now(),
            nonce: rand::random(),
            name: "Jan",
            text: "Původní",
            image: &[],
        };
        let data = [
            V2,
            &a.scope,
            &postcard::to_allocvec(&(&msg, Revision::default()))?,
        ]
        .concat();
        let raw = Arc::new([ed.sign(&data).to_bytes().as_slice(), &data].concat());
        assert!(
            a.insert(raw.clone(), Origin::Direct(a.public(), "Jan", false))
                .is_err()
        );
        let h = digest(&raw);
        let b = Archive::new(&t);
        assert!(
            open_history(
                a.scope,
                b.public(),
                h,
                (*b.seal_history(h, raw.clone())?).clone()
            )
            .is_err()
        );
        let from_author = open_history(a.scope, a.public(), h, (*a.seal_history(h, raw)?).clone())?;
        let p = a.insert(from_author, Origin::History)?.unwrap();
        assert!(p.details.classical && !p.details.markdown);
        let edit = a.revise(p.details.id, Some("Změněná"))?;
        let p2 = a.insert(edit, Origin::Local)?.unwrap();
        assert!(!p2.details.classical);
        assert_eq!(p.details.id, p2.details.id);
        Ok(())
    }
    #[test]
    fn migrated_author_can_only_revise_own_old_posts() -> Result<()> {
        let t = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&t);
        let mut b = Archive::new(&t);
        let raw = a.create("Eva", "před", &[], None)?;
        let post = a.insert(raw.clone(), Origin::Local)?.unwrap();
        let id = post.details.id;
        b.insert(raw.clone(), Origin::History)?;
        assert!(b.revise(id, None).is_err());
        a.legacy = Some(std::mem::replace(&mut a.secret, secret()));
        assert_ne!(post.key, a.public());
        let next = a.create("E", "teď", &[], None)?;
        assert_eq!(a.insert(next, Origin::Local)?.unwrap().key, a.public());
        for body in [Some("po"), None] {
            let edit = a.revise(id, body)?;
            let changed = a.insert(edit.clone(), Origin::Local)?.unwrap();
            assert!(changed.mine && changed.details.editable && changed.key == post.key);
            let mut stranger = Archive::new(&t);
            assert!(
                stranger
                    .insert(edit.clone(), Origin::Direct(a.public(), "E", false))
                    .is_err()
            );
            let got = b
                .insert(edit, Origin::Direct(a.public(), "E", false))?
                .unwrap();
            assert_eq!(got.details.deleted, body.is_none());
            assert!(!got.mine);
        }
        Ok(())
    }
    #[test]
    fn stopped_file_dominates_offline_edits_and_replayed_offers() -> Result<()> {
        let t = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&t);
        let mut offline = Archive::new(&t);
        offline.secret = a.secret.clone();
        let mut peer = Archive::new(&t);
        let meta = crate::files::Meta {
            name: "notes.txt".into(),
            validity: crate::files::Validity::Original,
            size: 9,
            hash: [1; 32],
            token: rand::random(),
            root: [3; 32],
        };
        let caption = "č".repeat(CHAT_LIMIT);
        let text = meta.encode(&caption)?;
        let original = a.create_post("Eva", &text, &[], None, true)?;
        let id = a
            .insert(original.clone(), Origin::Local)?
            .unwrap()
            .details
            .id;
        peer.insert(original.clone(), Origin::History)?;
        offline.insert(original.clone(), Origin::History)?;
        let (_, stamp, version, _) = peer.offered_file(id)?;
        let flag = peer.watch_file(id);
        let vote = a.toggle(id, PIN)?;
        a.react(&vote, a.public())?;
        let stopped = a.stop_sharing(id)?;
        let post = a.insert(stopped.clone(), Origin::Local)?.unwrap();
        assert_eq!(post.details.pin(), Some(true));
        assert!(post.body.ends_with(&caption));
        assert!(post.details.file.is_none() && !post.body.contains("BitWave.File/"));
        assert!(a.stop_sharing(id).is_err());
        assert!(a.revise(id, Some(&text)).is_err());

        // A second device has not seen the stop yet.
        let mut edited = original.clone();
        for caption in ["one", "two", "three"] {
            edited = offline.revise(id, Some(caption))?;
            offline.insert(edited.clone(), Origin::Local)?;
        }
        offline.insert(stopped.clone(), Origin::History)?;
        assert!(offline.offered_file(id).is_err());
        // DAG-only sync must cut off both in-flight and cached readers.
        for n in a.graph.snapshot() {
            peer.graph.receive(&peer.scope, (*n).clone())?;
        }
        peer.purge_deleted();
        assert!(flag.load(Ordering::Acquire));
        assert!(!peer.file_current(id, stamp, version));
        assert!(peer.offered_file(id).is_err());
        peer.insert(stopped, Origin::History)?;
        peer.insert(edited, Origin::History)?;
        peer.recent.clear();
        peer.insert(original, Origin::Page)?;
        assert!(peer.offered_file(id).is_err());
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("archive");
        save(&path, &a.entries, &a.graph.snapshot())?;
        let (_, entries, graph) = load(&path, &a.scope)?;
        let mut reopened = Archive::new(&t);
        reopened.secret = a.secret.clone();
        reopened.device = a.device.clone();
        reopened.graph = graph;
        let restored = reopened.install_records(entries)?.remove(0);
        assert!(restored.body.contains("Sdílení ukončeno") && restored.details.file.is_none());
        assert_eq!(restored.details.pin(), Some(true));
        assert!(reopened.offered_file(id).is_err());
        let next = reopened.revise(id, Some("Archivováno"))?;
        reopened.insert(next.clone(), Origin::Local)?;
        let updated = peer.insert(next, Origin::History)?.unwrap();
        assert!(updated.details.file.is_none() && updated.body == "Archivováno");
        assert!(a.stop_sharing(id).is_err());
        Ok(())
    }

    #[test]
    fn missing_tombstone_drops_old_copy_and_concurrent_edits_resolve() -> Result<()> {
        let t = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&t);
        let mut b = Archive::new(&t);
        b.secret = a.secret.clone();
        let original = a.create("Eva", "starý obsah", &[], None)?;
        let id = a
            .insert(original.clone(), Origin::Local)?
            .unwrap()
            .details
            .id;
        b.insert(original.clone(), Origin::History)?;
        let first = a.revise(id, Some("jedna"))?;
        let second = b.revise(id, Some("dvě"))?;
        a.insert(first.clone(), Origin::Local)?;
        b.insert(second.clone(), Origin::Local)?;
        for n in b.graph.snapshot() {
            a.graph.receive(&a.scope, (*n).clone())?;
        }
        for n in a.graph.snapshot() {
            b.graph.receive(&b.scope, (*n).clone())?;
        }
        a.insert(second, Origin::History)?;
        b.insert(first, Origin::History)?;
        assert_eq!(a.ids(), b.ids());
        assert_eq!(a.graph.edit_conflicts(), 1);
        let deleted = a.revise(id, None)?;
        a.insert(deleted, Origin::Local)?;
        for n in a.graph.snapshot() {
            b.graph.receive(&b.scope, (*n).clone())?;
        }
        assert_eq!(b.graph.edit_conflicts(), 0);
        let updates = b.purge_deleted();
        assert!(updates[0].details.deleted && updates[0].body.is_empty());
        b.recent.clear();
        assert!(b.insert(original, Origin::History)?.is_none() && b.ids().is_empty());
        Ok(())
    }
    #[test]
    fn signatures_scope_and_ownership() -> Result<()> {
        let t = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&t);
        let key = secret();
        let data = sign(
            a.scope,
            &key,
            &Message {
                author: key.public(),
                stamp: now(),
                nonce: rand::random(),
                name: "Jana",
                text: "Ahoj 🔥",
                image: &[],
            },
            Revision::default(),
        )?;
        assert!(verify(&scope(&Ticket(t.0, Route::Live)), &data).is_err());
        assert!(verify(&scope(&Ticket(t.0, Route::Legacy)), &data).is_err());
        assert!(verify(&scope(&Ticket(rand::random(), Route::Dht)), &data).is_err());
        let mut changed = (*data).clone();
        changed[0] ^= 1;
        assert!(verify(&a.scope, &changed).is_err());
        assert!(
            a.insert(
                data.clone(),
                Origin::Direct(*secret().public().as_bytes(), "Jana", false)
            )
            .is_err()
        );
        assert!(
            a.insert(
                data.clone(),
                Origin::Direct(*key.public().as_bytes(), "Jan", false)
            )
            .is_err()
        );
        assert!(
            a.insert(
                data.clone(),
                Origin::Direct(*key.public().as_bytes(), "Jana", true)
            )
            .is_err()
        );
        let post = a.insert(data.clone(), Origin::History)?.unwrap();
        assert!(!post.mine && post.historical && post.body == "Ahoj 🔥");
        // The live copy may arrive after history sync during relay failover.
        assert!(
            a.insert(
                data.clone(),
                Origin::Direct(*key.public().as_bytes(), "Jana", false)
            )?
            .is_none()
        );
        assert!(a.insert(data, Origin::History)?.is_none());
        let junk = a.create("Jana", "", b"GIF89a", None)?;
        assert!(validate_fetch(a.scope, digest(&junk), junk).is_err());
        let good = a.create("Jana", "", &crate::picture::fixture(false), None)?;
        assert!(validate_fetch(a.scope, [0; 32], good.clone()).is_err());
        assert!(
            a.insert(
                good,
                Origin::Direct(*key.public().as_bytes(), "Jana", false)
            )
            .is_err()
        );
        Ok(())
    }
    #[test]
    fn offline_sync_progress_survives_writer_shutdown() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("archive.dpapi");
        let progress = file.with_extension("resume");
        let ticket = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&ticket);
        let (tx, _) = stdq::sync_channel(4);
        a.writer = Some(Writer::new(file.clone(), tx.clone())?);
        let msg = a.create("Eva", "před synchronizací", &[], None)?;
        a.insert(msg, Origin::Local)?;
        // The first message also registers its device.
        assert_eq!(a.begin_catchup(), 2);
        let msg = a.create("Eva", "po připojení", &[], None)?;
        a.insert(msg, Origin::Local)?;
        drop(a.writer.take());
        assert_eq!(read_progress(&progress, a.scope)?, 2);
        assert!(read_progress(&progress, rand::random()).is_err());
        assert_eq!(load(&file, &a.scope)?.2.len(), 3);
        a.writer = Some(Writer::new(file, tx)?);
        a.end_catchup();
        drop(a);
        assert!(!progress.try_exists()?);
        Ok(())
    }
    #[test]
    fn closing_writer_flushes_latest_snapshot() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("chat.dpapi");
        let (tx, _) = stdq::sync_channel(4);
        let mut a = Archive::new(&Ticket(rand::random(), Route::Dht));
        let scope = a.scope;
        a.writer = Some(Writer::new(file.clone(), tx)?);
        for n in 0..8 {
            let raw = a.create(
                "Jana",
                &format!("Fotka {n}"),
                &crate::picture::fixture(false),
                None,
            )?;
            a.insert(raw, Origin::Local)?;
        }
        drop(a);
        let records = load(&file, &scope)?.1;
        assert_eq!(records.len(), 8);
        assert!(
            records
                .iter()
                .any(|e| verify(&scope, &e.bytes().unwrap()).unwrap().message.text == "Fotka 7")
        );
        Ok(())
    }
    #[test]
    fn bounded_and_encrypted() -> Result<()> {
        let mut a = Archive::new(&Ticket(rand::random(), Route::Dht));

        for n in 0..COUNT + 5 {
            let raw = a.create("Eva", &format!("zkušební text {n}"), &[], None)?;
            a.insert(raw, Origin::Local)?;
        }
        assert_eq!(a.ids().len(), PAGE);
        assert_eq!(a.entries.len(), COUNT + 5);
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("chat.dpapi");
        segments::commit(&file, &a.entries, a.graph.freeze(a.scope))?;
        let mut bytes = std::fs::read(&file)?;
        let needle = "zkušební text".as_bytes();
        assert!(!bytes.windows(needle.len()).any(|w| w == needle));
        let restored = load(&file, &a.scope)?.1;
        assert!(restored.iter().all(|e| e.mine));
        assert_eq!(restored.len(), COUNT + 5);
        assert!(load(&file, &[0; 32]).is_err());
        std::fs::remove_file(file.with_extension("mirror"))?;
        bytes.truncate(bytes.len() / 2);
        std::fs::write(&file, bytes)?;
        assert!(load(&file, &a.scope).is_err());
        Ok(())
    }
}

#[cfg(test)]
mod revisions {
    use super::*;
    #[test]
    fn offline_merge_survives_restart_and_old_copies() -> Result<()> {
        let t = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&t);
        let mut b = Archive::new(&t);
        let original = a.create("Eva", "Popis", &crate::picture::fixture(true), None)?;
        let id = a
            .insert(original.clone(), Origin::Local)?
            .unwrap()
            .details
            .id;
        b.insert(original.clone(), Origin::History)?;
        assert!(b.revise(id, None).is_err());
        let vote = b.toggle(id, "🔥")?;
        assert!(a.react(&vote, a.public()).is_err());
        b.react(&vote, b.public())?;
        assert_eq!(b.get(&digest(&original)), Some(original.clone()));
        let older = b.entries[0].bytes()?;
        let cleared = b.toggle(id, "🔥")?;
        b.react(&cleared, b.public())?;
        let other = b.toggle(id, "👍")?;
        b.react(&other, b.public())?;
        let custom = b.toggle(id, "👍🏽")?;
        b.react(&custom, b.public())?;
        assert!(b.toggle(id, "text").is_err());
        let mine = a.toggle(id, "🔥")?;
        a.react(&mine, a.public())?;
        let edit = a.revise(id, Some("Nový popis"))?;
        a.insert(edit, Origin::Local)?;
        let a_copy = a.entries[0].bytes()?;
        let b_copy = b.entries[0].bytes()?;
        let merged = a.insert(b_copy, Origin::History)?.unwrap();
        assert_eq!(merged.details.extra, vec![("👍🏽".to_owned(), 1, false)]);
        assert_eq!(merged.details.counts[27], 1);
        assert_eq!(merged.details.counts[16], 1);
        assert!(merged.details.editable && merged.image.is_some());
        b.insert(a_copy.clone(), Origin::History)?;
        assert_eq!(a.ids(), b.ids());
        assert!(a.insert(older, Origin::History)?.is_none());
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("archive");
        save(&file, &a.entries, &a.graph.snapshot())?;
        let (_, saved, graph) = load(&file, &a.scope)?;
        let mut reopened = Archive::new(&t);
        reopened.secret = a.secret.clone();
        reopened.device = a.device.clone();
        reopened.graph = graph;
        let post = reopened.install_records(saved)?.remove(0);
        assert!(post.details.editable && post.mine && post.details.selected == 1 << 27);
        let deleted = reopened.revise(id, None)?;
        let gone = b.insert(deleted.clone(), Origin::History)?.unwrap();
        assert!(gone.details.deleted && gone.image.is_none() && gone.body.is_empty());
        assert!(b.get(&digest(&original)).is_none());
        assert_eq!(gone.details.counts, [0; 32]);
        assert!(b.react(&vote, b.public()).is_err());
        let mut later = Archive::new(&t);
        later.insert(deleted, Origin::History)?;
        assert!(later.insert(original, Origin::History)?.is_none());
        assert!(later.insert(a_copy, Origin::History)?.is_none());
        assert_eq!(later.ids(), b.ids());
        assert!(later.create("Eva", "test", &[], Some(id)).is_err());
        Ok(())
    }
    #[test]
    fn legacy_dpapi_record_keeps_ownership_without_edit_rights() -> Result<()> {
        let t = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&t);
        let key = SecretKey::from_bytes(&rand::random());
        let message = Message {
            author: key.public(),
            stamp: now(),
            nonce: rand::random(),
            name: "Jan",
            text: "Původní",
            image: &[],
        };
        let mut raw = vec![0; 64];
        raw.extend(DOMAIN);
        raw.extend(a.scope);
        raw.extend(postcard::to_allocvec(&message)?);
        let sig = key.sign(&raw[64..]);
        raw[..64].copy_from_slice(&sig.to_bytes());
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("legacy");
        std::fs::write(
            &file,
            history::protect(&postcard::to_allocvec(&vec![(true, raw)])?, true)?,
        )?;
        let (saved_key, saved, _) = load(&file, &a.scope)?;
        assert!(saved_key.is_none());
        let post = a.install_records(saved)?.remove(0);
        assert!(post.mine && !post.details.editable);
        let id = post.details.id;
        assert!(a.revise(id, Some("změna")).is_err());
        let vote = a.toggle(id, "😀")?;
        let updated = a.react(&vote, a.public())?.unwrap();
        assert!(updated.mine && updated.details.counts[0] == 1);
        let answer = a.create("Jan", "Odpověď", &[], Some(id))?;
        assert_eq!(
            a.insert(answer, Origin::Local)?.unwrap().details.reply,
            Some(id)
        );
        Ok(())
    }
}
