//! Source snapshots use the existing authenticated four-byte HAVE reply.
//! No block data, filenames or paths are sent during discovery.
use super::*;
use crate::files::{Probe, Sources};
use std::sync::atomic::AtomicBool;
use tokio::task::JoinSet;

impl Serving {
    pub(super) fn allow_availability(&mut self) -> bool {
        let (start, count) = self.availability.get_or_insert((Instant::now(), 0));
        if start.elapsed() >= Duration::from_secs(5) {
            *start = Instant::now();
            *count = 0;
        }
        // Separate budget from LIST and block requests. Leave headroom for
        // providers refreshing their verified prefix during a transfer.
        if *count >= 24 {
            return false;
        }
        *count += 1;
        true
    }
}

struct Access {
    id: Hash,
    scope: Hash,
    owner: Hash,
    original: bool,
    swarm: Option<Swarm>,
    media: watch::Receiver<MediaIntent>,
    epoch: u64,
    revoked: Arc<AtomicBool>,
}

impl Access {
    fn new(mesh: &mut Mesh, id: Hash, author: Hash) -> Self {
        let media = mesh.ui.media.clone();
        let epoch = media.borrow().lock_epoch;
        let owner = mesh.archive.public();
        Self {
            id,
            scope: mesh.archive.scope,
            owner,
            original: author == owner,
            swarm: mesh.allow_swarm().then(|| mesh.swarm.clone()),
            media,
            epoch,
            revoked: mesh.archive.watch_file(id),
        }
    }

    fn check(&self) -> Result<()> {
        ensure!(unlocked(&self.media, self.epoch), "Místnost není dostupná.");
        ensure!(
            !self.revoked.load(Ordering::Acquire),
            "Sdílení souboru bylo ukončeno."
        );
        Ok(())
    }

    // Always run the archive and local file checks off the mesh thread.
    fn local(&self, token: Hash, read: impl FnOnce() -> Result<Meta>) -> Result<(Meta, u32)> {
        self.check()?;
        let meta = read()?;
        ensure!(meta.token == token, "Nabídka se změnila.");
        meta.ensure_active()?;
        let count = if self.original {
            store::open(self.scope, &meta).map_or(0, |source| source.available())
        } else if let Some(swarm) = &self.swarm
            && files::sharing()
            && !meta.original_only()
        {
            if let Some(live) = swarm.get(&self.id).1 {
                live.available(&meta)
            } else {
                store::replica(self.scope, self.id, self.owner, &meta)
                    .map_or(0, |source| source.available())
            }
        } else {
            0
        };
        self.check()?;
        meta.ensure_active()?;
        Ok((
            meta,
            if self.original || files::sharing() {
                count
            } else {
                0
            },
        ))
    }

    async fn count(
        self,
        token: Hash,
        read: impl FnOnce() -> Result<Meta> + Send + 'static,
        peers: Vec<Remote>,
    ) -> Result<Sources> {
        let local = tokio::task::spawn_blocking(move || {
            self.local(token, read)
                .map(|(meta, blocks)| (self, meta, blocks))
        });
        let checked = timeout(Duration::from_secs(3), local)
            .await
            .context("Místní soubor neodpovídá.")?;
        let (access, meta, blocks) = checked??;
        let total = meta.blocks();
        access.check()?;
        meta.ensure_active()?;
        let mut tasks = JoinSet::new();
        for peer in peers {
            if !meta.original_only() || peer.author {
                tasks.spawn(async move {
                    let data = peer.get(HAVE, 4).await.ok()?;
                    Some(u32::from_le_bytes(data.try_into().ok()?))
                });
            }
        }
        let mut result = Sources {
            unanswered: tasks.len(),
            ..Sources::default()
        };
        // A slow peer cannot hold up counts from the rest of the room.
        let _ = timeout(Duration::from_secs(2), async {
            while let Some(answer) = tasks.join_next().await {
                if let Ok(Some(n)) = answer
                    && n <= total
                {
                    result.unanswered -= 1;
                    record(&mut result, n, total);
                }
            }
        })
        .await;
        access.check()?;
        meta.ensure_active()?;
        if blocks > 0 && (access.original || files::sharing()) {
            result.local = true;
            record(&mut result, blocks, total);
        }
        Ok(result)
    }
}

impl Mesh {
    // serve_file already checked membership, live-only publication, block
    // policy and the requesting peer's query budget.
    pub(super) fn answer_have(
        &mut self,
        id: Hash,
        token: Hash,
        reply: oneshot::Sender<Option<Frame>>,
    ) {
        let Some(stamp) = self.archive.file_stamp(id) else {
            return;
        };
        let Ok((author, read)) = self.archive.probe_offer(stamp, id) else {
            return;
        };
        let access = Access::new(self, id, author);
        tokio::task::spawn_blocking(move || {
            if !reply.is_closed()
                && let Ok((_, blocks)) = access.local(token, read)
            {
                // A verified offer with no local copy is different from a
                // timeout or an unreadable reply.
                let _ = reply.send(Some(Arc::new(blocks.to_le_bytes().to_vec())));
            }
        });
    }

    pub(in crate::net::mesh) fn probe_file(&mut self, probe: Probe) {
        let Probe {
            id,
            stamp,
            token,
            reply,
        } = probe;
        let (author, read) = match self.archive.probe_offer(stamp, id) {
            Ok(item) => item,
            Err(error) => {
                let _ = reply.send(Err(error.to_string()));
                crate::wake_background();
                return;
            }
        };
        let access = Access::new(self, id, author);
        let peers = self.file_candidates(id, token, author, access.swarm.is_some());
        tokio::spawn(async move {
            let result = access.count(token, read, peers).await;
            let _ = reply.send(result.map_err(|e| e.to_string()));
            crate::wake_background();
        });
    }
}

fn record(result: &mut Sources, n: u32, total: u32) {
    if n == total {
        result.full += 1;
    } else if n > 0 {
        result.partial += 1;
    }
}
