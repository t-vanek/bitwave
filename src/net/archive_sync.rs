//! Negotiated DAG4 catch-up. Only signed nodes cross the wire; the remote
//! cursor and order are transport hints, never trusted local checkpoints.
use super::*;
use archive::dag::{Graph, Node, PAGE};

const WINDOW: usize = 8;
#[derive(Default)]
pub(super) struct Sync {
    pub ranges: bool,
    pub total: u64,
    transferring: bool,
    pub tried_page: bool,
    pub deferred: Option<Vec<Hash>>,
    cursor: Option<(u64, Hash)>,
    request: Option<(Instant, u64, usize)>,
    serving: Option<(Instant, u16)>,
    rate: Option<(Instant, u16)>,
    retry: Option<Instant>,
}

impl Sync {
    pub fn allow_request(&mut self) -> bool {
        let rate = self.rate.get_or_insert((Instant::now(), 0));
        if rate.0.elapsed() >= Duration::from_secs(1) {
            *rate = (Instant::now(), 0);
        }
        if rate.1 >= 26 {
            return false;
        }
        rate.1 += 1;
        true
    }
    pub fn remaining(&self) -> u64 {
        if !self.transferring {
            return 0;
        }
        self.total.saturating_sub(self.cursor.unwrap_or_default().0)
    }
    pub fn done(&mut self) {
        self.request = None;
        self.tried_page = false;
        self.transferring = false;
    }
    pub fn pull(&mut self, link: &Link<Wire>, graph: &Graph) -> bool {
        if self
            .retry
            .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
            || self
                .request
                .is_some_and(|(t, _, _)| t.elapsed() < Duration::from_secs(3))
        {
            return true;
        }
        // One small tip/parent page usually covers a live edit, even
        // when the two peers integrated simultaneous events differently.
        if !self.tried_page && self.total <= graph.len() as u64 + PAGE as u64 {
            return false;
        }
        let (offset, prefix) = self.cursor.unwrap_or_else(|| {
            let n = if (graph.len() as u64) < self.total {
                graph.len()
            } else {
                0
            };
            (n as u64, graph.prefix(n).unwrap())
        });
        let (offset, prefix) = if offset >= self.total {
            (0, [0; 32])
        } else {
            (offset, prefix)
        };
        self.transferring = true;
        self.cursor = Some((offset, prefix));
        if !self.allow_request() {
            return true;
        }
        let token = rand::random();
        self.request = Some((Instant::now(), token, 0));
        link.control(Wire::Pull(token, offset, prefix));
        true
    }
    fn receive(
        &mut self,
        room: &Hash,
        graph: &mut Graph,
        token: u64,
        start: u64,
        nodes: Vec<Node>,
        last: bool,
    ) -> Result<bool> {
        let Some((_, expected, n)) = self.request else {
            return Ok(false);
        };
        if expected != token {
            return Ok(false);
        }
        ensure!(n < WINDOW && !nodes.is_empty() && nodes.len() <= PAGE);
        let (mut offset, mut prefix) = self.cursor.context("Chybí pozice přenosu.")?;
        if start == 0 && n == 0 {
            offset = 0;
            prefix = [0; 32];
        }
        ensure!(start == offset && start.checked_add(nodes.len() as u64).is_some());
        for node in nodes {
            let hash = node.id();
            ensure!(
                node.dependencies().all(|h| graph.known(&h)),
                "Chybí předchůdce v dávce."
            );
            graph.receive(room, node)?;
            ensure!(graph.known(&hash));
            prefix = archive::digest(&[prefix, hash].concat());
            offset += 1;
        }
        self.cursor = Some((offset, prefix));
        self.request = if last {
            None
        } else {
            Some((Instant::now(), expected, n + 1))
        };
        Ok(last)
    }
}
impl Peer {
    pub(super) fn offer_graph(&mut self, graph: &Graph) {
        self.chat.tips = graph.heads();
        self.link.control(if self.chat.sync.ranges {
            Wire::Frontier(self.chat.tips.clone(), graph.len() as u64)
        } else {
            Wire::Heads(self.chat.tips.clone())
        });
    }
}
impl Mesh {
    pub(in crate::net::mesh) fn send_range(
        &mut self,
        who: Id,
        token: u64,
        start: u64,
        prefix: Hash,
    ) {
        let Some(p) = self.peers.get_mut(&who) else {
            return;
        };
        if !p.chat.enabled || !p.chat.sync.ranges {
            return;
        }
        let rate = p.chat.sync.serving.get_or_insert((Instant::now(), 0));
        if rate.0.elapsed() >= Duration::from_secs(1) {
            *rate = (Instant::now(), 0);
        }
        if rate.1 >= 32 {
            return;
        }
        rate.1 += 1;
        let graph = &self.archive.graph;
        let Ok(start) = usize::try_from(start) else {
            return;
        };
        let mut i = if graph.prefix(start) == Some(prefix) {
            start
        } else {
            0
        };
        let end = graph.len().min(i.saturating_add(PAGE * WINDOW));
        for part in 1..=WINDOW {
            if i >= end {
                break;
            }
            let Ok(mut page) = graph.range(i, PAGE.min(end - i)) else {
                self.chat_error("Segment historie nelze přečíst. Zkontroluj místní archiv.");
                return;
            };
            // Bound batches by encoded bytes as well as count. Reserve space
            // for the migration attestation and control envelope.
            let mut used = 0;
            let fit = page
                .iter()
                .take_while(|node| {
                    used += postcard::to_allocvec(node).map_or(CONTROL_MAX, |v| v.len());
                    used <= 48 * 1024
                })
                .count();
            page.truncate(fit);
            let next = i + page.len();
            let Ok(page) = self.archive.seal_page(page) else {
                return;
            };
            p.link.control(Wire::Slice(
                token,
                i as u64,
                page,
                next == end || part == WINDOW,
            ));
            i = next;
        }
    }
    pub(in crate::net::mesh) fn accept_range(
        &mut self,
        who: Id,
        token: u64,
        start: u64,
        nodes: Vec<Node>,
        last: bool,
    ) {
        let Some(p) = self.peers.get_mut(&who) else {
            return;
        };
        if !p.chat.enabled || !p.chat.sync.ranges || !self.archive.writable() {
            return;
        }
        let before = (self.archive.graph.len(), self.archive.graph.conflicts());
        let res = p.chat.sync.receive(
            &self.archive.scope,
            &mut self.archive.graph,
            token,
            start,
            nodes,
            last,
        );
        if res.is_err() {
            p.chat.sync.request = None;
            p.chat.sync.retry = Some(Instant::now());
        }
        if before != (self.archive.graph.len(), self.archive.graph.conflicts()) {
            for post in self.archive.purge_deleted() {
                self.show_post(post);
            }
            self.archive.checkpoint();
        }
        match res {
            Err(e) => self.chat_error(&format!("Dávka historie byla odmítnuta. {e}")),
            Ok(true) => self.ask_graph(who),
            Ok(false) => {}
        }
    }
}
