//! Pull older signed bodies only in response to local navigation. The
//! metadata from each peer is an untrusted, strictly bounded offer.
use super::*;
use archive::{Cursor, Direction, PAGE, PAGE_BYTES};
type Offer = (Cursor, Hash, u32);
pub(super) struct Request {
    token: u64,
    specific: Option<Cursor>,
    dir: Direction,
    start: Instant,
    waiting: BTreeSet<Id>,
    rows: Vec<(Id, Offer)>,
    more: bool,
}
impl Mesh {
    fn local_page(&self, dir: Direction, more: bool) {
        let selection = self.archive.select_visible(dir,&self.custom.view);
        let events = self.ui.events.clone();
        tokio::task::spawn_blocking(move || {
            let result = selection
                .read()
                .map(|mut p| {
                    if matches!(dir, Direction::Newer(_)) {
                        p.newer |= more;
                    } else {
                        p.older |= more;
                    }
                    p
                })
                .map_err(|e| format!("Historii nelze načíst. {e}"));
            let _ = events.send(Output::Page(result));
            crate::wake_background();
        });
    }
    pub(in crate::net::mesh) fn browse(&mut self, dir: Direction, specific: Option<Cursor>) {
        if specific.is_some()
            && (self.transfers.browse.is_some()
                || self.net.ticket.live_only()
                || self.archive.repairing())
        {
            return self.chat_error("Přílohu teď nelze vyžádat. Zkus to později.");
        }
        let (cursor, forward) = match dir {
            Direction::Latest if specific.is_some() => (specific.unwrap(), false),
            Direction::Older(c) => (c, false),
            Direction::Newer(c) => (c, true),
            Direction::Latest | Direction::At(_) => return self.local_page(dir, false),
        };
        if self.net.ticket.live_only() || self.archive.repairing() {
            return self.local_page(dir, false);
        }
        let mut r = Request {
            specific,
            dir,
            token: rand::random(),
            start: Instant::now(),
            waiting: BTreeSet::new(),
            rows: vec![],
            more: false,
        };
        for (&who, p) in &self.peers {
            if p.joined
                && p.chat.enabled
                && p.chat.paged
                && !self.archive.is_blocked(p.chat.key, p.chat.device)
            {
                r.waiting.insert(who);
                p.link.control(if let Some((_, id)) = specific {
                    Wire::Locate(r.token, id)
                } else {
                    Wire::Browse(r.token, cursor, forward)
                });
            }
        }
        if r.waiting.is_empty() {
            if specific.is_some() {
                return self.chat_error("Pro stažení přílohy musí být online člen s její kopií.");
            }
            return self.local_page(dir, false);
        }
        self.transfers.browse = Some(r);
    }
    pub(in crate::net::mesh) fn offer_page(
        &mut self,
        who: Id,
        token: u64,
        c: Cursor,
        forward: bool,
        specific: Option<Hash>,
    ) {
        let p = self.peers.get_mut(&who).unwrap();
        if self.net.ticket.live_only()
            || !p.chat.enabled
            || !p.chat.paged
            || self.archive.repairing()
            || self.archive.is_blocked(p.chat.key, p.chat.device)
        {
            return;
        }
        let rate = p.chat.query_at.get_or_insert((Instant::now(), 0));
        if rate.0.elapsed() >= Duration::from_secs(1) {
            *rate = (Instant::now(), 0);
        }
        if rate.1 >= 32 {
            return;
        }
        rate.1 += 1;
        if let Some(id) = specific {
            p.link.control(Wire::Offers(
                token,
                self.archive.attachment(id,&self.custom.view).into_iter().collect(),
                false,
            ));
            return;
        }
        let selection = self.archive.select_visible(if forward {
            Direction::Newer(c)
        } else {
            Direction::Older(c)
        },&self.custom.view);
        p.link
            .control(Wire::Offers(token, selection.offers(), selection.more()));
    }
    pub(in crate::net::mesh) fn offers(
        &mut self,
        who: Id,
        token: u64,
        offers: Vec<Offer>,
        more: bool,
    ) {
        if self.peers[&who]
            .chat
            .catchup
            .as_ref()
            .is_some_and(|s| s.query.is_some_and(|(_, id)| id == token))
        {
            self.catchup_offer(who, offers, more);
            return;
        }
        let Some(r) = &mut self.transfers.browse else {
            return;
        };
        if self.net.ticket.live_only()
            || (r.specific.is_some() && offers.len() > 1)
            || r.token != token
            || !r.waiting.contains(&who)
            || offers.len() > PAGE
            || !offers.windows(2).all(|p| p[0].0 > p[1].0)
            || offers.iter().any(|(c, _, n)| {
                (match r.dir {
                    Direction::Older(x) => *c >= x,
                    Direction::Newer(x) => *c <= x,
                    Direction::Latest => r.specific != Some(*c),
                    Direction::At(_) => true,
                }) || *n < 64
                    || *n as usize > archive::MAX
            })
            || offers.iter().map(|(_, _, n)| *n as usize).sum::<usize>() > PAGE_BYTES
        {
            return;
        }
        r.waiting.remove(&who);
        r.rows.extend(offers.into_iter().map(|o| (who, o)));
        r.more |= more;
        self.flush_browse();
    }
    pub(super) fn flush_browse(&mut self) {
        let Some(r) = &self.transfers.browse else {
            return;
        };
        if !r.waiting.is_empty() && r.start.elapsed() < Duration::from_secs(3) {
            return;
        }
        let mut r = self.transfers.browse.take().unwrap();
        if r.specific.is_none() {
            let local = self.archive.select_visible(r.dir,&self.custom.view);
            r.more |= local.more() || !r.waiting.is_empty();
            r.rows
                .extend(local.offers().into_iter().map(|o| (self.me, o)));
        }
        if matches!(r.dir, Direction::Newer(_)) {
            r.rows.sort_by_key(|a| a.1.0);
        } else {
            r.rows.sort_by_key(|a| std::cmp::Reverse(a.1.0));
        }
        let mut bytes = 0;
        let mut seen = BTreeSet::new();
        let mut tasks = vec![];
        for (who, (c, hash, size)) in r.rows {
            if seen.contains(&c) {
                continue;
            }
            if seen.len() >= PAGE || bytes + size as usize > PAGE_BYTES {
                r.more = true;
                break;
            }
            if who != self.me && !self.archive.stored(&hash) {
                let Some(p) = self.peers.get(&who) else {
                    continue;
                };
                if self.archive.is_blocked(p.chat.key, p.chat.device) {
                    continue;
                }
                tasks.push((
                    who,
                    p.serial,
                    p.link.conn.clone(),
                    p.link.history.clone(),
                    p.chat.key,
                    c,
                    hash,
                    size,
                ));
            }
            seen.insert(c);
            bytes += size as usize;
        }
        if tasks.is_empty() {
            if r.specific.is_some() {
                return self.chat_error("Žádný dostupný člen nemá kopii této přílohy.");
            }
            return self.local_page(r.dir, r.more);
        }
        let bus = self.net.bus.clone();
        let scope = self.archive.scope;
        let traffic = self.transfers.traffic.clone();
        tokio::spawn(async move {
            let mut rows = vec![];
            let total = tasks.len();
            let _ = timeout(Duration::from_secs(20), async {
                tasks.sort_by_key(|t| t.0);
                for group in tasks.chunk_by(|a, b| a.0 == b.0) {
                    let (who, serial, conn, history, witness, ..) = &group[0];
                    let offers: Vec<_> = group.iter().map(|t| (t.5, t.6, t.7)).collect();
                    let ids: Vec<_> = offers.iter().map(|o| o.1).collect();
                    let Ok(batch) = fetch(conn, history, &ids, scope, *witness, &traffic).await
                    else {
                        continue;
                    };
                    let checked = tokio::task::spawn_blocking(move || -> Result<Vec<Frame>> {
                        ensure!(batch.len() == offers.len());
                        batch
                            .into_iter()
                            .zip(offers)
                            .filter_map(|(raw, (c, h, n))| {
                                raw.map(|raw| archive::checked_page(scope, c, h, n, raw))
                            })
                            .collect()
                    })
                    .await;
                    if let Ok(Ok(frames)) = checked {
                        rows.extend(frames.into_iter().map(|bytes| (*who, *serial, bytes)));
                    }
                }
            })
            .await;
            let failed = rows.len() < total;
            let _ = bus
                .send(Incoming::Browsed(r.dir, rows, r.more, failed))
                .await;
        });
    }
    pub(in crate::net::mesh) fn browsed(
        &mut self,
        dir: Direction,
        rows: Vec<(Id, u64, Frame)>,
        more: bool,
        mut failed: bool,
    ) {
        if !self.net.ticket.live_only() {
            for (who, serial, raw) in rows {
                if self.peers.get(&who).is_some_and(|p| {
                    p.serial == serial
                        && p.joined
                        && p.chat.enabled
                        && !self.archive.is_blocked(p.chat.key, p.chat.device)
                }) {
                    match self.archive.insert_checked(raw, Origin::Page, Some(&self.custom.view)) {
                        Ok(Some(post)) if dir == Direction::Latest => {
                            failed |= post.details.missing_image;
                            self.show_post(post);
                        }
                        Ok(None) if dir == Direction::Latest => failed = true,
                        Err(_) => failed = true,
                        _ => {}
                    }
                } else {
                    failed = true;
                }
            }
        }
        if dir == Direction::Latest {
            if failed {
                self.chat_error("Přílohu se nepodařilo stáhnout a ověřit.");
            }
        } else if failed {
            let _ = self.ui.events.try_send(Output::Page(Err(
                "Starší zprávy zatím nejsou dostupné. Zkus načtení znovu.".into(),
            )));
            crate::wake_background();
        } else {
            self.local_page(dir, more);
        }
        self.archive.trim_volatile();
    }
}

// Returning replicas reconcile changes from the signed DAG. Keep the first
// visit lazy: do not download all pictures just because a room was opened.
pub(super) struct Catchup {
    from: usize,
    targets: BTreeSet<Hash>,
    before: Option<Cursor>,
    query: Option<(Instant, u64)>,
    retries: Vec<Hash>,
    failures: usize,
}
impl Catchup {
    pub fn new(from: usize) -> Self {
        Self {
            from,
            targets: Default::default(),
            before: Some((u64::MAX, [255; 32])),
            query: None,
            retries: vec![],
            failures: 0,
        }
    }
    pub fn retry(&mut self, ids: Vec<Hash>) {
        self.failures += 1;
        if self.failures <= 4 {
            self.retries.extend(ids);
        }
    }
}
impl Mesh {
    pub(super) fn resume_pages(&mut self) {
        if self.net.ticket.live_only() || !self.archive.writable() || self.archive.repairing() {
            return;
        }
        let g = &self.archive.graph;
        let mut completed = false;
        for peer in self.peers.values_mut() {
            let p = &mut peer.chat;
            let Some(state) = &mut p.catchup else {
                continue;
            };
            if !peer.joined
                || !p.frontier_seen
                || !p.enabled
                || self.archive.is_blocked(p.key, p.device)
                || p.remote.iter().any(|id| !g.known(id))
                || p.busy
                || !p.pending.is_empty()
            {
                continue;
            }
            if state
                .query
                .is_some_and(|(t, _)| t.elapsed() < Duration::from_secs(8))
            {
                continue;
            }
            if state.query.take().is_some() {
                state.failures += 1;
            }
            if state.failures > 4 {
                p.catchup = None;
                continue;
            }
            if !state.retries.is_empty() {
                p.pending.extend(state.retries.drain(..).map(|h| (h, None)));
                continue;
            }
            if state.from < g.len() {
                if let Ok(nodes) = g.range(state.from, 256) {
                    state.from += nodes.len();
                    state
                        .targets
                        .extend(nodes.iter().filter_map(|n| n.post_target()));
                } else {
                    p.catchup = None;
                    continue;
                }
                if state.from < g.len() {
                    continue;
                }
            }
            let Some(c) = state.before else {
                completed = true;
                p.catchup = None;
                continue;
            };
            if state.targets.is_empty() {
                completed = true;
                p.catchup = None;
                continue;
            }
            let token = rand::random();
            state.query = Some((Instant::now(), token));
            peer.link.control(Wire::Browse(token, c, false));
        }
        if completed && self.peers.values().all(|p| p.chat.catchup.is_none()) {
            self.archive.end_catchup();
        }
    }
    fn catchup_offer(&mut self, who: Id, offers: Vec<Offer>, more: bool) {
        let p = &mut self.peers.get_mut(&who).unwrap().chat;
        let Some(state) = &mut p.catchup else {
            return;
        };
        let Some(before) = state.before else {
            return;
        };
        if self.net.ticket.live_only()
            || !p.enabled
            || self.archive.is_blocked(p.key, p.device)
            || offers.len() > PAGE
            || (more && offers.is_empty())
            || !offers.windows(2).all(|a| a[0].0 > a[1].0)
            || offers
                .iter()
                .any(|(c, _, n)| *c >= before || *n < 64 || *n as usize > archive::MAX)
            || offers.iter().map(|(_, _, n)| *n as usize).sum::<usize>() > PAGE_BYTES
        {
            return;
        }
        state.query = None;
        state.before = offers.last().filter(|_| more).map(|r| r.0);
        for (c, h, _) in offers {
            if state.targets.remove(&c.1)
                && self.archive.indexed(c) != Some(h)
                && !p.pending.iter().any(|(hash, _)| *hash == h)
            {
                p.pending.push_back((h, None));
            }
        }
        self.download();
    }
}
