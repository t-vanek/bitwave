//! Bound in-flight data independently of file size or the number of sources.
//! The writer consumes blocks in order, preserving the resumable .bwpart format.
use super::*;
use crate::files::Job;
use std::collections::{HashSet, VecDeque};
use tokio::task::JoinSet;

const ORIGIN: &str = "Autor musí být online a původní soubor musí zůstat na stejném místě.";
const PER_PEER: usize = 4;
const REFRESH: Duration = Duration::from_secs(3);

// Do not treat a concurrent I/O or authorization failure as a pause.
#[derive(Debug)]
struct PauseRequested;
impl std::fmt::Display for PauseRequested {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pozastavuji stahování…")
    }
}

pub(super) struct Transfer {
    pub scope: Hash,
    pub owner: Hash,
    pub author: Hash,
    pub id: Hash,
    pub meta: Arc<Meta>,
    pub swarm: Option<Swarm>,
    pub bus: mpsc::Sender<Incoming>,
}
struct Provider {
    remote: Remote,
    until: u32,
}
struct Flight {
    index: u32,
    serial: u64,
    task: tokio::task::JoinHandle<Result<Vec<u8>>>,
}
impl Drop for Flight {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn wait<T>(
    future: impl std::future::Future<Output = Result<T>>,
    check: &impl Fn() -> Result<()>,
) -> Result<T> {
    tokio::runtime::Handle::current().block_on(async {
        tokio::pin!(future);
        loop {
            check()?;
            if let Ok(result) = timeout(Duration::from_millis(100), &mut future).await {
                return result;
            }
        }
    })
}
async fn fetch(peer: Remote, index: u32, len: usize) -> Result<Vec<u8>> {
    timeout(Duration::from_secs(40), peer.get(index, len))
        .await
        .map_err(|_| Work::unavailable("Vypršel čas přenosu."))?
}

impl Transfer {
    async fn peers(&self) -> Result<Vec<Remote>> {
        let (tx, rx) = oneshot::channel();
        timeout(Duration::from_secs(5), async {
            self.bus
                .send(Incoming::FilePeers(self.id, self.meta.clone(), tx))
                .await
                .map_err(|_| Work::unavailable(OFFLINE))?;
            rx.await.map_err(|_| Work::unavailable(OFFLINE))?
        })
        .await
        .map_err(|_| Work::unavailable("Místnost neodpovídá."))?
    }

    async fn discover(
        &self,
        excluded: &HashSet<u64>,
        known: &[Provider],
        cursor: u32,
    ) -> Result<Vec<Provider>> {
        let total = self.meta.blocks();
        let mut available = Vec::new();
        let mut probes = JoinSet::new();
        for peer in self.peers().await? {
            if excluded.contains(&peer.serial) {
                continue;
            }
            if peer.author {
                // Older senders understand LIST and numbered blocks but not HAVE.
                available.push(Provider {
                    remote: peer,
                    until: total,
                });
            } else if let Some(previous) = known
                .iter()
                .find(|p| p.remote.serial == peer.serial && p.until > cursor)
            {
                // Don't queue a fresh availability probe behind several MiB
                // of outstanding data on slow links. Recheck the room roster
                // every time, and query growing prefixes at their boundary.
                available.push(Provider {
                    remote: peer,
                    until: previous.until,
                });
            } else {
                probes.spawn(async move {
                    let data = peer.clone().get(HAVE, 4).await.ok()?;
                    let until = u32::from_le_bytes(data.try_into().ok()?);
                    (1..=total).contains(&until).then_some(Provider {
                        remote: peer,
                        until,
                    })
                });
            }
        }
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let grace = if available.is_empty() {
                remaining
            } else {
                remaining.min(Duration::from_millis(250))
            };
            let Ok(Some(outcome)) = timeout(grace, probes.join_next()).await else {
                break;
            };
            if let Ok(Some(provider)) = outcome {
                available.push(provider);
            }
        }
        // Give a short prefix work before the download passes it.
        available.sort_by_key(|source| source.until);
        Ok(available)
    }

    async fn manifest(
        &self,
        sources: &mut Vec<Provider>,
        bad: &mut HashSet<u64>,
    ) -> Result<Arc<[Hash]>> {
        let mut requests = JoinSet::new();
        let mut peers = sources.iter().rev();
        let mut rejected = None;
        let len = self.meta.blocks() as usize * 32;
        // Avoid duplicate large hash lists when the first source is slow.
        let parallel = if len > files::WINDOW_BYTES { 1 } else { 2 };
        loop {
            while requests.len() < parallel
                && let Some(provider) = peers.next()
            {
                let peer = provider.remote.clone();
                requests.spawn(async move { (peer.serial, fetch(peer, LIST, len).await) });
            }
            let Some(response) = requests.join_next().await else {
                return Err(rejected.unwrap_or_else(|| Work::unavailable(OFFLINE)));
            };
            let (serial, result) = response?;
            match result {
                Ok(data) => {
                    let hashes = data.as_chunks::<32>().0;
                    if hashes.len() == self.meta.blocks() as usize
                        && files::root(hashes) == self.meta.root
                    {
                        sources.retain(|p| !bad.contains(&p.remote.serial));
                        return Ok(hashes.into());
                    }
                    rejected = Some(anyhow::anyhow!(
                        "Nesouhlasí kontrolní součet seznamu bloků."
                    ));
                }
                Err(e) if !Job::retryable_error(&e) => rejected = Some(e),
                Err(_) => {}
            }
            bad.insert(serial);
        }
    }
    pub(super) fn receive(
        &self,
        path: &Path,
        work: &Work,
        check: impl Fn() -> Result<()>,
    ) -> Result<bool> {
        check()?;
        // Never open the sender's manifest merely because another participant
        // repeated its token. Only the original signing identity owns that record.
        let local = if self.owner == self.author {
            store::open(self.scope, &self.meta).ok()
        } else {
            None
        };
        if self.owner == self.author && self.meta.original_only() {
            ensure!(local.is_some(), ORIGIN);
        }
        let mut pool = Pool::default();
        // Cancel waits promptly, including a stalled remote. The outer
        // worker handles the pause after dropping outstanding futures.
        let running = || {
            check()?;
            ensure!(!work.pause_requested(), PauseRequested);
            Ok(())
        };
        let hashes: Arc<[Hash]> = if let Some(source) = &local {
            source.hashes().into()
        } else {
            loop {
                work.pause_point(&check)?;
                let result = pool.initial_manifest(self, &running);
                if result.as_ref().is_err_and(|e| e.is::<PauseRequested>()) {
                    pool = Pool::default();
                    continue;
                }
                break result?;
            }
        };
        // Rechecking a saved prefix is local disk activity, not download
        // throughput. Keep the digest and open partial across a live pause.
        work.verifying(true);
        let mut part = Partial::open(
            path,
            &self.meta,
            &hashes,
            || work.pause_point(&check),
            |n| work.progress(n),
        )?;
        work.verifying(false);
        let seed = self
            .swarm
            .as_ref()
            .filter(|_| self.owner != self.author && files::sharing());
        let registration = seed.map(|swarm| {
            // A manifest failure should not prevent a user-selected download.
            // Live readers are revoked by Partial even when the worker fails.
            // A second Save As must not replace a complete available copy
            // with a shorter partial if the user later cancels it.
            let keep = store::replica(self.scope, self.id, self.owner, &self.meta)
                .is_ok_and(|s| s.available() == self.meta.blocks());
            if !keep {
                let _ = store::remember(
                    self.scope,
                    self.id,
                    self.owner,
                    &self.meta,
                    &hashes,
                    part.path(),
                    true,
                );
            }
            if work.revoked() {
                store::unshare(self.scope, self.id, self.owner, &self.meta);
            }
            swarm.register(self.id, &self.meta, hashes.clone(), part.shared())
        });
        let mut last = (part.next() == 0).then(Instant::now);
        loop {
            check()?;
            if work.pause_requested() {
                // Dropping Flight aborts prefetched blocks. Preserve only
                // the verified prefix, not old peer links or failure state.
                pool = Pool::default();
                last = None;
                work.pause_point(&check)?;
                continue;
            }
            let index = part.next();
            if index == self.meta.blocks() {
                if work.begin_finish() {
                    break;
                }
                continue;
            }
            let expected = hashes[index as usize];
            let result = (|| -> Result<()> {
                if last.is_none_or(|t| t.elapsed() >= REFRESH) {
                    if local.is_none() {
                        pool.refresh(self, index, &running)?;
                    } else {
                        wait(self.peers(), &running)?;
                    }
                    last = Some(Instant::now());
                }
                if let Some(source) = &local {
                    let data = source.read(index)?;
                    running()?;
                    part.append(&data, expected)
                } else {
                    pool.append(self, &mut part, expected, work, &running)
                }
            })();
            if result.as_ref().is_err_and(|e| e.is::<PauseRequested>()) {
                continue;
            }
            result?;
            work.downloaded(
                (u64::from(part.next()) * self.meta.block_size() as u64).min(self.meta.size),
            );
        }
        check()?;
        // Recheck the latest verified revision, including deletions that arrived
        // during the last window, before the destination name becomes visible.
        let peers = wait(self.peers(), &check)?;
        if self.meta.original_only() {
            // The final window can already be in memory when the author
            // disconnects or moves the file. Require a fresh confirmation.
            if let Some(source) = &local {
                source.confirm_origin()?;
            } else {
                let origin = peers
                    .into_iter()
                    .find(|p| p.author)
                    .ok_or_else(|| Work::unavailable(ORIGIN))?;
                let response = wait(fetch(origin, HAVE, 4), &check).context(ORIGIN)?;
                ensure!(response == self.meta.blocks().to_le_bytes(), ORIGIN);
            }
        }
        check()?;
        part.finish_checked(&check)?;
        let saved = registration.is_none()
            || work.revoked()
            || !files::sharing()
            || store::remember(
                self.scope, self.id, self.owner, &self.meta, &hashes, path, false,
            )
            .is_ok();
        // A withdrawal can race with saving the final replica manifest.
        if registration.is_some() && work.revoked() {
            store::unshare(self.scope, self.id, self.owner, &self.meta);
        }
        drop(registration);
        work.sources(0);
        Ok(saved)
    }
}

#[derive(Default)]
struct Pool {
    sources: Vec<Provider>,
    bad: HashSet<u64>,
    pending: VecDeque<Flight>,
    turn: usize,
}
impl Pool {
    fn initial_manifest(
        &mut self,
        transfer: &Transfer,
        check: &impl Fn() -> Result<()>,
    ) -> Result<Arc<[Hash]>> {
        self.refresh(transfer, 0, check)?;
        if transfer.meta.original_only() && self.sources.is_empty() {
            return Err(Work::unavailable(ORIGIN));
        }
        let first = wait(transfer.manifest(&mut self.sources, &mut self.bad), check);
        let Err(first_error) = first else {
            return first;
        };
        check()?;
        if transfer.meta.original_only() {
            return Err(first_error.context(ORIGIN));
        }
        if self.bad.is_empty() {
            return Err(first_error);
        }
        // An unavailable author must not mask slower replica replies. If
        // none can help, retain any prior integrity error or denial.
        self.refresh(transfer, 0, check)?;
        match wait(transfer.manifest(&mut self.sources, &mut self.bad), check) {
            Err(e) if Job::retryable_error(&e) => Err(first_error),
            result => result,
        }
    }

    fn refresh(
        &mut self,
        transfer: &Transfer,
        cursor: u32,
        check: &impl Fn() -> Result<()>,
    ) -> Result<()> {
        self.sources = wait(transfer.discover(&self.bad, &self.sources, cursor), check)?;
        self.pending.retain(|f| {
            self.sources
                .iter()
                .any(|s| s.remote.serial == f.serial && f.index < s.until)
        });
        Ok(())
    }

    fn remove(&mut self, serial: u64) {
        self.bad.insert(serial);
        self.sources.retain(|p| p.remote.serial != serial);
    }

    fn schedule(&mut self, start: u32, meta: &Meta, work: &Work) {
        let window = files::WINDOW_BYTES / meta.block_size();
        let end = meta.blocks().min(start + window as u32);
        for index in start..end {
            if self.pending.iter().any(|f| f.index == index) {
                continue;
            }
            let n = self.sources.len();
            let Some(i) = (0..n).map(|offset| (self.turn + offset) % n).find(|&i| {
                let p = &self.sources[i];
                p.until > index
                    && self
                        .pending
                        .iter()
                        .filter(|f| f.serial == p.remote.serial)
                        .count()
                        < PER_PEER
            }) else {
                break;
            };
            let peer = self.sources[i].remote.clone();
            self.turn = (i + 1) % n;
            let serial = peer.serial;
            let len = meta.chunk_len(index).unwrap();
            let task = tokio::spawn(fetch(peer, index, len));
            let slot = self.pending.partition_point(|f| f.index < index);
            self.pending.insert(
                slot,
                Flight {
                    index,
                    serial,
                    task,
                },
            );
        }
        let count = self
            .sources
            .iter()
            .filter(|p| self.pending.iter().any(|f| f.serial == p.remote.serial))
            .count();
        work.sources(count);
    }
    fn append(
        &mut self,
        transfer: &Transfer,
        part: &mut Partial,
        expected: Hash,
        work: &Work,
        check: &impl Fn() -> Result<()>,
    ) -> Result<()> {
        use ring::digest::{self, SHA256};
        let index = part.next();
        let mut refreshed = false;
        let mut rejected = None;
        loop {
            check()?;
            self.schedule(index, &transfer.meta, work);
            if self.pending.front().is_none_or(|f| f.index != index) {
                if refreshed {
                    if let Some(error) = rejected {
                        return Err(error);
                    }
                    if transfer.meta.original_only() {
                        return Err(Work::unavailable(ORIGIN));
                    }
                    return Err(Work::unavailable(format!(
                        "Chybí zdroj bloku {}. Čekám na připojení člena s kopií.",
                        index + 1
                    )));
                }
                self.pending.clear();
                self.refresh(transfer, index, check)?;
                refreshed = true;
                continue;
            }
            let mut next = self.pending.pop_front().unwrap();
            let serial = next.serial;
            let response = wait(async { (&mut next.task).await? }, check);
            check()?;
            match response {
                Ok(data) => match part.append(&data, expected) {
                    Ok(()) => {
                        #[cfg(test)]
                        work.received(serial);
                        return Ok(());
                    }
                    Err(err) if digest::digest(&SHA256, &data).as_ref() == expected => {
                        return Err(err);
                    }
                    Err(err) => rejected = Some(err),
                },
                Err(e) if !Job::retryable_error(&e) => rejected = Some(e),
                Err(_) => {}
            }
            // Never commit a bad block. Retire this connection and refill the
            // gap from a different source. A reconnect gets a fresh serial.
            self.remove(serial);
            self.pending.clear();
            refreshed = false;
        }
    }
}
