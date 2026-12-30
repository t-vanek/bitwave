//! A file request is a reserved four-word message on the encrypted history
//! stream. It never contains a filesystem path. Re-authorize every block.
use super::*;
use crate::files::{self, Meta, Request, Work, partial::Partial, store};
use std::path::Path;
use std::sync::{OnceLock, atomic::Ordering};
pub(super) const MARKER: Hash = *b"BitWave/file/request/v1.........";
const LIST: u32 = u32::MAX;
const HAVE: u32 = u32::MAX - 1;
#[path = "file_swarm.rs"]
mod swarm;
pub(super) use swarm::Swarm;
#[path = "file_download.rs"]
mod download;
#[path = "file_sources.rs"]
mod sources;
const OFFLINE: &str =
    "Chybí dostupný zdroj souboru. Zkus pokračovat, až bude připojený někdo s kopií.";

// LIST always carries at least one hash (even for an empty file), HAVE
// always four bytes. Only for these requests can an authenticated empty
// payload mean "busy". Older clients reject the length as unavailable.
fn throttled(index: u32, reply: oneshot::Sender<Option<Frame>>) {
    if matches!(index, LIST | HAVE) {
        let _ = reply.send(Some(Arc::new(Vec::new())));
    }
}

fn checked_reply(index: u32, len: usize, data: Vec<u8>) -> Result<Vec<u8>> {
    if matches!(index, LIST | HAVE) && data.is_empty() {
        return Err(Work::unavailable("Zdroj je dočasně vytížený."));
    }
    ensure!(data.len() == len, "Zdroj odeslal neplatnou délku dat.");
    Ok(data)
}

pub(super) struct Ready {
    scope: Hash,
    meta: Meta,
    reply: Option<Hash>,
    caption: String,
    work: Work,
    epoch: u64,
    saved: bool,
}
impl Drop for Ready {
    fn drop(&mut self) {
        if !self.saved {
            store::remove(self.scope, &self.meta);
        }
    }
}
#[derive(Default)]
pub(super) struct Serving {
    // Keep manifests for three parallel downloads plus one in transition.
    // Reopening on every interleaved chunk would consume the lookup budget.
    cached: Vec<Cached>,
    queries: Option<(Instant, u32)>,
    availability: Option<(Instant, u32)>,
}
struct Cached {
    revision: u64,
    original: bool,
    id: Hash,
    stamp: u64,
    version: Hash,
    meta: Meta,
    source: Arc<OnceLock<store::Source>>,
    revoked: Arc<std::sync::atomic::AtomicBool>,
}
fn unlocked(media: &watch::Receiver<MediaIntent>, epoch: u64) -> bool {
    let state = media.borrow();
    !state.locked && state.lock_epoch == epoch && !media_blocked() && media.has_changed().is_ok()
}

impl Mesh {
    pub(super) fn clear_file_sources(&mut self) {
        for peer in self.peers.values_mut() {
            peer.chat.files.cached.clear();
        }
    }
    pub(super) fn transfer_file(&mut self, req: Request, work: Work) {
        let scope = self.archive.scope;
        let media = self.ui.media.clone();
        let epoch = media.borrow().lock_epoch;
        match req {
            Request::Upload {
                path,
                caption,
                reply,
                size,
                lifetime,
            } => {
                if self.custom.view.blocked(self.archive.public(),md::FILES|md::CHAT){
                    work.complete(Err(anyhow::anyhow!("Odesílání souborů je v místnosti omezené.")));
                    return;
                }
                let bus = self.net.bus.clone();
                tokio::task::spawn_blocking(move || {
                    let meta = match store::import_with(
                        scope,
                        &path,
                        work.cancel(),
                        |n| {
                            work.progress(n);
                            if !unlocked(&media, epoch) || bus.is_closed() {
                                work.cancel().store(true, Ordering::Release);
                            }
                        },
                        lifetime,
                    ) {
                        Ok(meta) => meta,
                        Err(err) => {
                            work.complete(Err(err));
                            return;
                        }
                    };
                    let offer = Box::new(Ready {
                        scope,
                        meta,
                        reply,
                        caption,
                        work,
                        epoch,
                        saved: false,
                    });
                    if size != offer.meta.size {
                        offer
                            .work
                            .complete(Err(anyhow::anyhow!("Velikost souboru se změnila.")));
                        return;
                    }
                    let _ = bus.blocking_send(Incoming::FileReady(offer));
                });
            }
            Request::Download { id, path, expected } => {
                let author = match self.archive.offered_file(id) {
                    Ok((author, _, _, meta)) if meta == expected => author,
                    _ => {
                        work.complete(Err(anyhow::anyhow!("Nabídka už není dostupná.")));
                        return;
                    }
                };
                let work = work.watch(self.archive.watch_file(id));
                let multi = self.allow_swarm() && !expected.original_only();
                let transfer = download::Transfer {
                    author,
                    scope,
                    id,
                    owner: self.archive.public(),
                    meta: Arc::new(expected),
                    swarm: multi.then(|| self.swarm.clone()),
                    bus: self.net.bus.clone(),
                };
                tokio::task::spawn_blocking(move || {
                    let check = || {
                        work.check()?;
                        transfer.meta.ensure_active()?;
                        // The room runtime may shut down while the UI still holds
                        // its media sender. A paused worker must release it too.
                        if transfer.bus.is_closed() || media.has_changed().is_err() {
                            return Err(Work::unavailable("Spojení s místností bylo přerušeno."));
                        }
                        ensure!(unlocked(&media, epoch), "Přenos byl zastaven.");
                        Ok(())
                    };
                    let result = transfer.receive(&path, &work, check);
                    work.complete(result.map(|saved| {
                        if saved {
                            format!("Uloženo · {}", path.display())
                        } else {
                            "Soubor uložen, ale nelze ho nabídnout dalším členům.".into()
                        }
                    }));
                });
            }
        }
    }
    pub(super) fn file_ready(&mut self, mut offer: Ready) {
        let result = (|| -> Result<String> {
            offer.work.check()?;
            offer.meta.ensure_active()?;
            ensure!(
                self.archive.scope == offer.scope && unlocked(&self.ui.media, offer.epoch),
                "Odesílání bylo zastaveno."
            );
            let text = offer.meta.encode(&offer.caption)?;
            let name = self.room.members[&self.me].name.clone();
            self.publish_post(&name, &text, &[], offer.reply, true)?;
            offer.saved = true;
            Ok(if self.allow_swarm() && !offer.meta.original_only() {
                "Soubor nabídnut. Zůstaň online, než ostatní stáhnou všechny bloky."
            } else {
                "Soubor nabídnut. Pro stažení zůstaň připojený a soubor nepřesouvej."
            }
            .into())
        })();
        offer.work.complete(result);
    }
    fn allow_swarm(&self) -> bool {
        !self.net.ticket.live_only()
            && self.ui.pair.is_none()
            && !matches!(self.net.ticket.1, Route::Pair)
    }
    pub(super) fn file_peers(&self, id: Hash, expected: &Meta) -> Result<Vec<Remote>> {
        let (author, _, _, meta) = self.archive.offered_file(id)?;
        ensure!(!self.custom.view.hidden(author,id) && !self.custom.view.blocked(author,md::FILES),"Sdílení souboru je omezené.");
        ensure!(meta == *expected, "Nabídka se změnila. Vyber soubor znovu.");
        meta.ensure_active()?;
        let multi = self.allow_swarm() && !meta.original_only();
        Ok(self.file_candidates(id, meta.token, author, multi))
    }

    fn file_candidates(&self, id: Hash, token: Hash, author: Hash, multi: bool) -> Vec<Remote> {
        self.peers
            .values()
            .filter(|p| {
                p.joined
                    && p.chat.enabled
                    && (multi || p.chat.key == author)
                    && !self.archive.is_blocked(p.chat.key, p.chat.device)
            })
            .map(|p| Remote {
                conn: p.link.conn.clone(),
                history: p.link.history.clone(),
                id,
                token,
                serial: p.serial,
                author: p.chat.key == author,
            })
            .collect()
    }

    pub(super) fn serve_file(
        &mut self,
        who: Id,
        ids: &[Hash],
        reply: oneshot::Sender<Option<Frame>>,
    ) {
        let [_, id, token, word] = ids else { return };
        let (id, token) = (*id, *token);
        if self.custom.view.active(archive::now()).any(|o|o.action.flag() & (md::FILES|md::BAN|md::HIDE)!=0)
            && self.archive.offered_file(id).is_ok_and(|(author,..)|self.custom.view.hidden(author,id)||self.custom.view.blocked(author,md::FILES)){return;}
        if word[4..].iter().any(|b| *b != 0) {
            return;
        }
        let index = u32::from_le_bytes(word[..4].try_into().unwrap());
        let allow = self.allow_swarm() && files::sharing();
        let Some(peer) = self.peers.get_mut(&who) else {
            return;
        };
        let chat = &mut peer.chat;
        let media = self.ui.media.clone();
        let epoch = media.borrow().lock_epoch;
        if !unlocked(&media, epoch)
            || self.archive.is_blocked(chat.key, chat.device)
            || (self.net.ticket.live_only() && !chat.published.iter().any(|(x, _)| *x == id))
        {
            return;
        }
        let files = &mut chat.files;
        // A visible list can query several different files while a large
        // transfer is in progress. Never evict its cached block manifest.
        if index == HAVE {
            if files.allow_availability() {
                self.answer_have(id, token, reply);
            } else {
                throttled(index, reply);
            }
            return;
        }
        let (start, count) = files.queries.get_or_insert((Instant::now(), 0));
        if start.elapsed() >= Duration::from_secs(5) {
            *start = Instant::now();
            *count = 0;
        }
        let owner = self.archive.public();
        let (revision, live) = self.swarm.get(&id);
        let hit = files
            .cached
            .iter()
            .position(|c| c.id == id)
            .map(|index| files.cached.remove(index))
            .filter(|c| {
                c.revision == revision && self.archive.file_current(id, c.stamp, c.version)
            });
        if let Some(cached) = hit {
            files.cached.push(cached);
        } else {
            if *count >= 24 {
                throttled(index, reply);
                return;
            }
            *count += 1;
            let Ok((author, stamp, version, meta)) = self.archive.offered_file(id) else {
                return;
            };
            let original = author == owner;
            if meta.token != token
                || meta.expired()
                || (!original && (!allow || meta.original_only()))
            {
                return;
            }
            if files.cached.len() == 4 {
                files.cached.remove(0);
            }
            files.cached.push(Cached {
                id,
                stamp,
                version,
                meta,
                original,
                revision,
                source: Arc::default(),
                revoked: self.archive.watch_file(id),
            });
        }
        let Some(cached) = files.cached.last() else {
            return;
        };
        if cached.meta.token != token
            || cached.meta.expired()
            || (!cached.original && (!allow || cached.meta.original_only()))
            || (index != LIST && cached.meta.chunk_len(index).is_none())
        {
            return;
        }
        if index == LIST {
            if *count >= 32 {
                throttled(index, reply);
                return;
            }
            *count += 1;
        }
        let shared = cached.source.clone();
        let revoked = cached.revoked.clone();
        let meta = cached.meta.clone();
        let scope = self.archive.scope;
        let original = cached.original;
        tokio::task::spawn_blocking(move || {
            let allowed = || {
                !reply.is_closed()
                    && !revoked.load(Ordering::Acquire)
                    && !meta.expired()
                    && unlocked(&media, epoch)
                    && (original || files::sharing())
            };
            if !allowed() {
                return;
            }
            let read = || -> Result<Vec<u8>> {
                if !original && let Some(live) = live {
                    return live.answer(&meta, index);
                }
                if shared.get().is_none() {
                    let source = if original {
                        store::open(scope, &meta)?
                    } else {
                        store::replica(scope, id, owner, &meta)?
                    };
                    let _ = shared.set(source);
                }
                let source = shared.get().context(OFFLINE)?;
                if index == LIST {
                    source.confirm_origin()?;
                    Ok(source.hashes().as_flattened().to_vec())
                } else {
                    source.read(index)
                }
            };
            let data = read();
            if allowed() {
                let _ = reply.send(data.ok().map(Arc::new));
            }
        });
    }
}
#[derive(Clone)]
pub(super) struct Remote {
    serial: u64,
    author: bool,
    conn: Connection,
    history: Arc<content::History>,
    id: Hash,
    token: Hash,
}
impl Remote {
    async fn get(self, index: u32, len: usize) -> Result<Vec<u8>> {
        let mut word = [0; 32];
        word[..4].copy_from_slice(&index.to_le_bytes());
        let request = [MARKER, self.id, self.token, word];
        let (mut tx, mut rx) = self
            .conn
            .open_bi()
            .await
            .map_err(|_| Work::unavailable(OFFLINE))?;
        let seq = tx.id().index();
        tx.write_all(&self.history.request(seq, &request)?)
            .await
            .map_err(|_| Work::unavailable(OFFLINE))?;
        tx.finish().map_err(|_| Work::unavailable(OFFLINE))?;
        let reply = rx
            .read_to_end(len + content::TAG)
            .await
            .map_err(|err| match err {
                noq::ReadToEndError::TooLong => {
                    anyhow::anyhow!("Zdroj odeslal příliš velkou odpověď.")
                }
                _ => Work::unavailable(OFFLINE),
            })?;
        // A connected server can explicitly decline a request (e.g. the
        // original file was moved). This is different from a broken stream.
        ensure!(
            reply.len() >= content::TAG,
            "Zdroj nemůže poskytnout požadovaná data."
        );
        let data = self.history.read_reply(seq, reply)?;
        checked_reply(index, len, data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_query_throttling_is_distinct_from_zero_length_chunks_and_rejections() {
        for (index, len) in [(LIST, 32), (HAVE, 4)] {
            let (tx, mut rx) = oneshot::channel();
            throttled(index, tx);
            let data = Arc::unwrap_or_clone(rx.try_recv().unwrap().unwrap());
            let busy = checked_reply(index, len, data).unwrap_err();
            assert!(files::Job::retryable_error(&busy));
            let malformed = checked_reply(index, len, vec![0]).unwrap_err();
            assert!(!files::Job::retryable_error(&malformed));
        }
        let (tx, mut rx) = oneshot::channel();
        throttled(0, tx);
        assert!(rx.try_recv().is_err());
        assert!(checked_reply(0, 0, Vec::new()).unwrap().is_empty());
        let truncated = checked_reply(0, 1, Vec::new()).unwrap_err();
        assert!(!files::Job::retryable_error(&truncated));
    }
}
