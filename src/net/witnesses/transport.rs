use super::*;
use consensus::*;
const RPC: Duration = Duration::from_secs(2);
pub(super) fn run<F: std::future::Future<Output = Result<T>> + Send, T: Send>(f: F) -> Result<T> {
    // Callers include synchronous store mutations inside a single-thread mesh
    // runtime. RPC has its own executor, never nest a runtime on the caller.
    std::thread::scope(|s| {
        s.spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(f)
        })
        .join()
        .map_err(|_| anyhow::anyhow!(UNAVAILABLE))?
    })
}
pub(super) async fn recv<T: DeserializeOwned>(r: &mut RecvStream) -> Result<T> {
    let mut size = [0; 4];
    r.read_exact(&mut size).await?;
    let n = u32::from_be_bytes(size) as usize;
    ensure!(n > 0 && n <= LIMIT);
    let mut buf = vec![0; n];
    r.read_exact(&mut buf).await?;
    decode(&buf)
}
pub(super) async fn send(w: &mut SendStream, data: &[u8]) -> Result<()> {
    ensure!(data.len() <= LIMIT);
    w.write_all(&(data.len() as u32).to_be_bytes()).await?;
    w.write_all(data).await?;
    w.finish()?;
    Ok(())
}
pub(super) async fn call(ep: Endpoint, p: Peer, data: Arc<Vec<u8>>) -> Result<(Hash, Reply)> {
    let id = EndpointId::from_bytes(&p.key)?;
    let conn = ep
        .connect(EndpointAddr::new(id).with_ip_addr(p.addr), PROTOCOL)
        .await?;
    ensure!(conn.remote_id() == id && security::verified(&conn));
    let (mut w, mut r) = conn.open_bi().await?;
    send(&mut w, &data).await?;
    Ok((p.key, recv(&mut r).await?))
}
pub(super) struct Pool {
    pub ep: Endpoint,
    pub group: Group,
    progress: std::sync::Mutex<Vec<Progress>>,
    trails: std::sync::Mutex<Vec<Trail>>,
}
impl Pool {
    pub async fn new(group: Group) -> Result<Self> {
        Ok(Self {
            ep: security::endpoint(presets::Minimal).bind().await?,
            group,
            progress: Default::default(),
            trails: Default::default(),
        })
    }
    async fn ask(&self, req: Request) -> Result<Vec<(Hash, Reply)>> {
        let mut jobs = tokio::task::JoinSet::new();
        let data = Arc::new(bytes(&req)?);
        for p in &self.group.0 {
            let (ep, p, msg) = (self.ep.clone(), p.clone(), data.clone());
            jobs.spawn(async move { timeout(RPC, call(ep, p, msg)).await });
        }
        let mut replies = vec![];
        while let Some(answer) = jobs.join_next().await {
            if let Ok(Ok(Ok(v))) = answer {
                replies.push(v);
                if sufficient(&self.group, &req, &replies) {
                    if let Ok(Some(Ok(Ok(Ok(extra))))) =
                        timeout(Duration::from_millis(45), jobs.join_next()).await
                    {
                        replies.push(extra);
                    }
                    break;
                }
            }
        }
        Ok(replies)
    }
    pub async fn status(&self, session: Hash) -> Result<(Head, u64, Option<Seal>, usize)> {
        let nonce = hash(&(PROTOCOL, self.group.id(), session, rand::random::<Hash>()));
        let mut values = vec![];
        let mut proofs = vec![];
        let mut trails = vec![];
        for (k, r) in self.ask(Request::Read(nonce)).await? {
            if let Some(v) = consensus::status(&self.group, &k, nonce, &r) {
                if let Reply::Status(head, round, _, signature, trail) = r {
                    trails.push((head, trail));
                    proofs.push(Progress {
                        key: k,
                        nonce,
                        head,
                        round,
                        signature,
                    });
                }
                values.push(v);
            }
        }
        for (h, _, _) in &values {
            let mut matching = values
                .iter()
                .filter(|(other, ..)| h == other)
                .collect::<Vec<_>>();
            if matching.len() >= QUORUM {
                matching.sort_by_key(|v| v.1);
                // One dishonest replica must not force a view-number overflow.
                let round = matching[matching.len() - 2].1;
                let seal = matching
                    .iter()
                    .filter_map(|v| v.2.clone())
                    .find(|s| s.certified(&self.group, *h));
                *self.progress.lock().unwrap() = proofs;
                *self.trails.lock().unwrap() = trails
                    .into_iter()
                    .filter(|(k, _)| k == h)
                    .map(|(_, v)| v)
                    .collect();
                return Ok((*h, round, seal, matching.len()));
            }
        }
        bail!(UNAVAILABLE)
    }
    pub fn verify_trail(&self, t: &Ticket) -> Result<()> {
        ensure!(
            self.trails
                .lock()
                .unwrap()
                .iter()
                .any(|trail| trail.verify(t).is_ok()),
            "Chybí ověřená návaznost předání."
        );
        Ok(())
    }
    pub async fn inspect(&self, t: &Ticket, issuer: &SecretKey, h: Head, r: u64) -> Result<()> {
        let cutoff = archive::now().saturating_sub(60_000);
        let id = t.control_scope();
        let sig = issuer
            .sign(&hash(&(
                PROTOCOL,
                b"inspect",
                *self.ep.id().as_bytes(),
                id,
                cutoff,
            )))
            .to_bytes()
            .to_vec();
        let replies = self.ask(Request::Inspect(t.code()?, cutoff, sig)).await?;
        ensure!(
            replies
                .iter()
                .filter(|(_, r)| matches!(r,Reply::Inspected(x,_) if *x==id))
                .count()
                >= QUORUM,
            "Přenos zamítnut. Ověř zákazy vlastníka, zrušená členství, kapacitu a dostupnost uzlů."
        );
        if replies
            .iter()
            .filter(|(_, r)| matches!(r,Reply::Inspected(x,true) if *x==id))
            .count()
            >= 2
        {
            self.propose(h, r, Change::ConfirmTime(t.code()?, cutoff), issuer)
                .await?;
        }
        Ok(())
    }
    pub async fn manifest(&self, h: Head) -> Result<Manifest> {
        let mut seen = vec![];
        for (_, reply) in self.ask(Request::Manifest).await? {
            if let Reply::Manifest(m) = reply
                && m.freeze == h.tip
                && m.ledger == h.ledger
                && m.trail == h.trail
            {
                if seen.contains(&m) {
                    return Ok(m);
                }
                seen.push(m);
            }
        }
        bail!(UNAVAILABLE)
    }
    pub async fn transfer(
        &self,
        base: &Ticket,
        t: &Ticket,
        proposer: &SecretKey,
    ) -> Result<Package> {
        let target = t.control_scope();
        let sig = proposer
            .sign(&hash(&(
                PROTOCOL,
                b"handoff",
                *self.ep.id().as_bytes(),
                target,
            )))
            .to_bytes()
            .to_vec();
        for (_, r) in self.ask(Request::Transfer(target, sig)).await? {
            if let Reply::Transfer(p) = r
                && p.check(base, t).is_ok()
            {
                return Ok(p);
            }
        }
        bail!("Chybí úplný potvrzený snímek omezení.")
    }
    pub async fn deliver(&self, p: &Package) -> Result<()> {
        let replies = self.ask(Request::Deliver(p.clone())).await?;
        ensure!(
            replies
                .iter()
                .filter(|(_, r)| matches!(r,Reply::Done(id) if *id==p.seal.tip))
                .count()
                >= QUORUM,
            "Čekám na trvalé uložení snímku třemi uzly."
        );
        Ok(())
    }
    pub async fn rules(&self, grant: Hash, h: Head) -> Result<(Vec<u8>, RestrictionLedger)> {
        for (_, r) in self.ask(Request::Rules(grant)).await? {
            if let Reply::Rules(data, ledger) = r
                && digest(&data) == h.rules
                && ledger.id() == h.ledger
            {
                return Ok((data, ledger));
            }
        }
        bail!(UNAVAILABLE)
    }
    pub async fn propose(
        &self,
        h: Head,
        round: u64,
        mut op: Change,
        proposer: &SecretKey,
    ) -> Result<Hash> {
        let g = &self.group;
        let mut ballot = Ballot {
            group: g.id(),
            parent: h.tip,
            round: round.checked_add(1).context("Limit kol")?,
            tip: receipts::tip(h.tip, g.id(), &op)?,
        };
        let wanted = ballot.tip;
        let progress = self.progress.lock().unwrap().clone();
        let replies = self
            .ask(Request::Promise(
                g.clone(),
                ballot,
                op.clone(),
                proposer
                    .sign(&hash(&(PROTOCOL, b"proposal", ballot)))
                    .to_bytes()
                    .to_vec(),
                progress,
            ))
            .await?;
        let reports = choose(g, &mut ballot, &mut op, replies)?;
        let replies = self
            .ask(Request::Prepare(g.clone(), ballot, op.clone(), reports))
            .await?;
        let proof = votes(g, ballot, false, replies)?;
        let replies = self
            .ask(Request::Commit(
                g.clone(),
                Prepared {
                    proof,
                    value: op.clone(),
                },
            ))
            .await?;
        let proof = votes(g, ballot, true, replies)?;
        let results = self
            .ask(Request::Publish(g.clone(), Decision { proof, value: op }))
            .await?;
        ensure!(
            results
                .iter()
                .filter(|(_, r)| matches!(r,Reply::Done(t) if *t==ballot.tip))
                .count()
                >= QUORUM,
            UNAVAILABLE
        );
        ensure!(
            wanted == ballot.tip,
            "Dokončeno předchozí rozhodnutí. Zkontroluj stav a opakuj akci."
        );
        Ok(ballot.tip)
    }
}
