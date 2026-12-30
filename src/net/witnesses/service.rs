//! Dedicated Windows witness, one persistent signing seat per directory.
//! The private key and the last-write witness are kept outside the replica
//! backup. Restoring a stale database alone disables signing.
use super::*;
use consensus::*;
use std::os::windows::fs::OpenOptionsExt;
use transport::{call, recv, send};

fn marker(key: Hash) -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Chybí LOCALAPPDATA.")?)
            .join("BitWaveWitness")
            .join(B64.encode(key)),
    )
}
fn lock(path: &Path) -> Result<fs::File> {
    Ok(fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .share_mode(0)
        .open(path)?)
}
const MAX_DB: u64 = 128 * 1024 * 1024;
struct Disk {
    dir: PathBuf,
    mark: PathBuf,
    _lock: fs::File,
}
impl Disk {
    fn open(dir: &Path, key: Hash) -> Result<Self> {
        let mark = marker(key)?;
        fs::create_dir_all(&mark)?;
        let _lock = lock(&mark.join("lock"))?;
        Ok(Self {
            dir: dir.into(),
            mark,
            _lock,
        })
    }
    fn save(&self, r: &Replica) -> Result<()> {
        let mut raw = Zeroizing::new(legacy::MAGIC.to_vec());
        raw.extend(bytes(r)?);
        let data = history::dpapi(&raw, true)?;
        ensure!(data.len() as u64 <= MAX_DB, "Plný protokol ověřovatele.");
        let pending = self.dir.join("pending");
        durable::atomic(&pending, &data)?;
        durable::atomic(
            &self.mark.join("head"),
            &history::dpapi(&digest(&data), true)?,
        )?;
        durable::publish(&pending, &self.dir.join("state"), true)?;
        Ok(())
    }
    fn load(&self) -> Result<Replica> {
        self.read(None)
    }
    fn read(&self, upgrade: Option<&Group>) -> Result<Replica> {
        let expected = history::dpapi(&fs::read(self.mark.join("head"))?, false)?;
        for name in ["state", "pending"] {
            let file = self.dir.join(name);
            if file.try_exists()? && file.metadata()?.len() <= MAX_DB {
                let b = fs::read(&file)?;
                if digest(&b).as_slice() == expected {
                    if name == "pending" {
                        durable::publish(&file, &self.dir.join("state"), true)?;
                    }
                    let plain = Zeroizing::new(history::dpapi(&b, false)?);
                    if let Some(raw) = plain.strip_prefix(legacy::MAGIC) {
                        return decode(raw);
                    }
                    let group = upgrade
                        .context("Nejdřív proveď řízený převod pomocí --witness-upgrade.")?;
                    let replica = legacy::migrate(&plain, group)?;
                    self.save(&replica)?;
                    return Ok(replica);
                }
            }
        }
        bail!("Vrácení staršího stavu. Hlasování je zablokované.")
    }
}
pub(super) struct Server {
    pub key: SecretKey,
    pub group: Group,
    pub replica: Replica,
    pub since: Instant,
    clock: (Instant, u64),
    pub failed: bool,
    disk: Option<Disk>,
}
impl Server {
    #[cfg(test)]
    pub fn test(key: SecretKey, group: Group, replica: Replica) -> Self {
        Self {
            key,
            group,
            replica,
            since: Instant::now(),
            clock: (Instant::now(), archive::now()),
            failed: false,
            disk: None,
        }
    }
    // Two distinct peer-authenticated sources for an identical committed
    // checkpoint imply at least one honest source. A single peer can only
    // advance us with a full commit certificate against our immediate tip.
    pub(super) fn catch_up(
        &mut self,
        peer: Hash,
        other: Hash,
        state: State,
        seal: Option<Seal>,
    ) -> Result<()> {
        ensure!(
            !self.failed
                && peer != other
                && self.group.contains(&peer)
                && self.group.contains(&other)
                && peer != *self.key.public().as_bytes()
                && other != *self.key.public().as_bytes()
        );
        let h = state.head;
        let old = self.replica.state.head;
        ensure!(
            h.height > old.height
                && h.room == old.room
                && h.group == self.group.id()
                && h.phase != Phase::Empty
        );
        let t = parse_ticket(&state.code)?;
        ensure!(
            t.control_scope() == h.era
                && archive::scope(&t) == old.room
                && t.witnesses().as_ref() == Some(&self.group)
        );
        state.bundle.trail.verify(&t)?;
        ensure!(state.bundle.trail.id() == h.trail && state.bundle.ledger.id() == h.ledger);
        let grant = state.grant.as_ref().context("Chybí registr.")?;
        if h.phase == Phase::Active {
            ensure!(t.guardians().is_some());
            state.bundle.ledger.check(&t)?;
            state.bundle.ledger.validate_register(&grant.state, false)?;
        }
        grant.verify_register(&t)?;
        ensure!(
            grant.key == [0; 24] && hash(&grant.id()) == h.grant && digest(&state.rules) == h.rules
        );
        ensure!(custom::validate(&t, &state.rules)?.council_bytes()? == state.rules);
        if matches!(h.phase, Phase::Sealed(_)) {
            ensure!(seal.as_ref().is_some_and(|s| s.certified(&self.group, h)));
        }
        let mut replica = Replica::new(&t)?;
        replica.state = state;
        replica.seal = seal;
        if let Some(db) = &self.disk {
            self.failed = true;
            db.save(&replica)?;
            self.failed = false;
        }
        self.replica = replica;
        self.since = Instant::now();
        Ok(())
    }
    fn package(&self) -> Option<Package> {
        if self.failed {
            return None;
        }
        Some(Package {
            code: self.replica.state.target.clone()?,
            seal: self.replica.seal.clone()?,
            bundle: self.replica.state.bundle.clone(),
        })
    }
    pub fn process(&mut self, req: Request, remote: Hash) -> Result<Reply> {
        ensure!(!self.failed);
        match &req {
            Request::Read(nonce) => return self.replica.status(&self.key, *nonce, self.group.id()),
            Request::Inspect(code, cutoff, sig) => {
                let t = parse_ticket(code)?;
                let signer = EndpointId::from_bytes(&t.ruler().context("Chybí správce.")?.2)?;
                signer.verify(
                    &hash(&(PROTOCOL, b"inspect", remote, t.control_scope(), *cutoff)),
                    &Signature::from_bytes(sig.as_slice().try_into()?),
                )?;
                let mut state = self.replica.state.clone();
                let board = custom::validate(&parse_ticket(&state.code)?, &state.rules)?;
                let due = state.expire_before_transfer(&board, *cutoff);
                state.transition(&self.group, &Change::Freeze(code.clone()), true)?;
                return Ok(Reply::Inspected(t.control_scope(), due));
            }
            Request::Transfer(target, sig) => {
                let p = self
                    .package()
                    .or_else(|| self.replica.inbox.clone())
                    .context("Chybí snímek.")?;
                ensure!(p.seal.manifest.target == *target);
                let t = parse_ticket(&p.code)?;
                let signer = EndpointId::from_bytes(&t.ruler().context("Chybí nová správa.")?.2)?;
                signer.verify(
                    &hash(&(PROTOCOL, b"handoff", remote, *target)),
                    &Signature::from_bytes(sig.as_slice().try_into()?),
                )?;
                return Ok(Reply::Transfer(p));
            }
            Request::Deliver(p) => {
                let base = parse_ticket(&self.replica.state.code)?;
                let t = parse_ticket(&p.code)?;
                ensure!(
                    self.replica.state.head.phase == Phase::Empty
                        && t.witnesses().as_ref() == Some(&self.group)
                );
                p.check(&base, &t)?;
                if let Some(old) = &self.replica.inbox {
                    ensure!(old.seal.tip == p.seal.tip);
                } else {
                    self.replica.inbox = Some(p.clone());
                    if let Some(db) = &self.disk {
                        self.failed = true;
                        db.save(&self.replica)?;
                        self.failed = false;
                    }
                }
                return Ok(Reply::Done(p.seal.tip));
            }
            Request::Fetch(..) => ensure!(self.group.contains(&remote)),
            Request::Promise(g, ..)
            | Request::Prepare(g, ..)
            | Request::Commit(g, ..)
            | Request::Publish(g, ..) => ensure!(g == &self.group),
            _ => {}
        }
        if matches!(&req,Request::Prepare(_,_,Change::Expire(..)|Change::ConfirmTime(..),reports) if reports.iter().all(|r|r.lock.is_none()))
        {
            let (start, utc) = self.clock;
            ensure!(
                archive::now()
                    .checked_sub(utc)
                    .is_some_and(|d| d.abs_diff(start.elapsed().as_millis() as u64) < 5000),
                "Nejistý čas uzlu. Zkontroluj synchronizaci hodin."
            );
        }
        let phase = self.replica.state.head.phase;
        let ready = self.since.elapsed() >= WAIT;
        let out = self.replica.handle(&self.key, req, ready, |r| {
            if let Some(d) = &self.disk {
                self.failed = true;
                d.save(r)?;
                self.failed = false;
            }
            Ok(())
        })?;
        if phase != self.replica.state.head.phase {
            self.since = Instant::now();
        }
        Ok(out)
    }
}
type Shared = Arc<std::sync::Mutex<Server>>;
pub(super) async fn serve(ep: Endpoint, node: Shared) -> Result<()> {
    let mut tasks = tokio::task::JoinSet::new();
    let mut tick = tokio::time::interval(Duration::from_secs(3));
    let mut syncing = None::<tokio::task::JoinHandle<()>>;
    let delivered = Arc::new(std::sync::atomic::AtomicBool::new(false));
    loop {
        tokio::select! {
            incoming=ep.accept()=>{
                let Some(incoming)=incoming else{break};
                if tasks.len()>=32{incoming.refuse();continue}
                let state=node.clone();
                tasks.spawn(async move{
                    let work=async{
                        let conn=incoming.await?;
                        ensure!(security::verified(&conn));
                        let(mut tx,mut rx)=conn.accept_bi().await?;
                        let req=recv(&mut rx).await?;
                        let peer=*conn.remote_id().as_bytes();
                        let result=tokio::task::spawn_blocking(move||state.lock().unwrap().process(req,peer)).await??;
                        send(&mut tx,&bytes(&result)?).await?;
                        let _=tx.stopped().await;
                        Ok::<_,anyhow::Error>(())
                    };
                    let _=timeout(Duration::from_secs(8),work).await;
                });
            }
            _=tasks.join_next(),if !tasks.is_empty()=>{}
            _=tick.tick(),if syncing.as_ref().is_none_or(|h|h.is_finished())=>{
                let node=node.clone();
                let ep=ep.clone();
                let delivered=delivered.clone();
                syncing=Some(tokio::spawn(async move{
                    // The retiring group can supply the certified package even
                    // when the initiating process disappeared after Seal.
                    if !delivered.load(std::sync::atomic::Ordering::Acquire) {
                        let package={node.lock().unwrap().package()};
                        if let Some(p)=package && p.seal.manifest.old!=p.seal.manifest.new
                           && let Ok(t)=parse_ticket(&p.code) && let Some(group)=t.witnesses(){
                            let mut deliveries=tokio::task::JoinSet::new();
                            if let Ok(data)=bytes(&Request::Deliver(p.clone())){
                                let data=Arc::new(data);
                                for peer in group.0{
                                    let ep=ep.clone();let data=data.clone();
                                    deliveries.spawn(async move{timeout(Duration::from_secs(2),call(ep,peer,data)).await});
                                }
                                let mut n=0;
                                while let Some(answer)=deliveries.join_next().await{
                                    if let Ok(Ok(Ok((_,Reply::Done(tip)))))=answer && tip==p.seal.tip{n+=1;}
                                }
                                if n>=QUORUM { delivered.store(true,std::sync::atomic::Ordering::Release); }
                            }
                        }
                    }
                    // Pull only committed decisions directly from pinned peers.
                    for _ in 0..16{
                        let (group,head)={let s=node.lock().unwrap();(s.group.clone(),s.replica.state.head)};
                        let parent=head.tip;
                        let mut seen=BTreeMap::new();
                        let mut changed=false;
                        let mut jobs=tokio::task::JoinSet::new();
                        for p in group.0{
                            if p.key==*ep.id().as_bytes(){continue}
                            let ep=ep.clone();
                            jobs.spawn(async move{timeout(Duration::from_secs(2),call(ep,p,Arc::new(bytes(&Request::Fetch(parent,head.height)).unwrap()))).await});
                        }
                        while let Some(answer)=jobs.join_next().await{
                            if let Ok(Ok(Ok((peer,reply))))=answer{
                                match reply{
                                    Reply::History(g,d) if d.proof.ballot.parent==parent=>{
                                        changed=node.lock().unwrap().process(Request::Publish(g,d),peer).is_ok();
                                    }
                                    Reply::Snapshot(state,seal)=>{
                                        if let Some(other)=seen.insert(hash(&(state.head,&state.code,&state.grant,&state.rules,&state.target,state.successor,state.bundle.ledger.id(),state.bundle.trail.id())),peer){
                                            changed=node.lock().unwrap().catch_up(peer,other,state,seal).is_ok();
                                        }
                                    }
                                    _=>{}
                                }
                                if changed{break}
                            }
                        }
                        if !changed{break}
                    }
                }));
            }
        }
    }
    Ok(())
}
fn execute(dir: &Path, init: bool) -> Result<()> {
    let arg = |i| std::env::args_os().nth(i).context("Chybí argument");
    if init {
        let addr: SocketAddr = arg(3)?.to_str().context("Adresa")?.parse()?;
        ensure!(addr.port() != 0);
        let code = succession::read_invite(Path::new(&arg(4)?))?;
        let base = parse_ticket(&code)?;
        fs::create_dir_all(dir)?;
        let _guard = lock(&dir.join("setup.lock"))?;
        ensure!(!dir.join("node").try_exists()? && !dir.join("state").try_exists()?);
        let seed = Zeroizing::new(rand::random::<Hash>());
        let key = *SecretKey::from_bytes(&seed).public().as_bytes();
        let db = Disk::open(dir, key)?;
        durable::atomic(
            &db.mark.join("seed"),
            &history::dpapi(seed.as_slice(), true)?,
        )?;
        db.save(&Replica::new(&base)?)?;
        durable::atomic(&dir.join("node"), &bytes(&(key, addr))?)?;
        durable::atomic(
            &dir.join("contact.txt"),
            format!("{}@{}\n", B64.encode(key), addr).as_bytes(),
        )?;
        return Ok(());
    }
    let (key, addr): (Hash, SocketAddr) = decode(&fs::read(dir.join("node"))?)?;
    let db = Disk::open(dir, key)?;
    let group = Group::parse(&fs::read_to_string(Path::new(&arg(3)?))?)?;
    ensure!(group.0.iter().any(|p| p.key == key && p.addr == addr));
    let pin = db.mark.join("group");
    if pin.try_exists()? {
        ensure!(history::dpapi(&fs::read(&pin)?, false)? == group.id())
    } else {
        durable::atomic(&pin, &history::dpapi(&group.id(), true)?)?;
    }
    let seed = Zeroizing::new(history::dpapi(&fs::read(db.mark.join("seed"))?, false)?);
    let sk = SecretKey::from_bytes(seed.as_slice().try_into()?);
    ensure!(*sk.public().as_bytes() == key);
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--witness-upgrade")
    {
        db.read(Some(&group))?;
        return Ok(());
    }
    let replica = db.load()?;
    let node = Server {
        key: sk.clone(),
        group,
        replica,
        since: Instant::now(),
        clock: (Instant::now(), archive::now()),
        failed: false,
        disk: Some(db),
    };
    transport::run(async move {
        let ep = security::endpoint(presets::Minimal)
            .secret_key(sk)
            .bind_addr(if addr.is_ipv4() {
                format!("0.0.0.0:{}", addr.port())
            } else {
                format!("[::]:{}", addr.port())
            })?
            .alpns(vec![PROTOCOL.to_vec()])
            .bind()
            .await?;
        serve(ep, Arc::new(std::sync::Mutex::new(node))).await
    })
}
pub(crate) fn command(init: bool) -> i32 {
    let Some(dir) = std::env::args_os().nth(2).map(PathBuf::from) else {
        return 2;
    };
    match execute(&dir, init) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e:#}");
            1
        }
    }
}

#[test]
fn witnesses_stale_replica_cannot_resume_signing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Disk {
        dir: dir.path().into(),
        mark: dir.path().into(),
        _lock: lock(&dir.path().join("lock"))?,
    };
    let mut r = Replica::new(&membership::create(false, true)?)?;
    db.save(&r)?;
    let previous = fs::read(db.dir.join("state"))?;
    r.state.head.height = 1;
    db.save(&r)?;
    assert_eq!(db.load()?.state.head.height, 1);
    fs::write(db.dir.join("state"), previous)?;
    assert!(db.load().is_err());
    Ok(())
}

#[cfg(test)]
pub(super) fn restart(r: &Replica) -> Result<Replica> {
    let dir = tempfile::tempdir()?;
    let db = Disk {
        dir: dir.path().into(),
        mark: dir.path().into(),
        _lock: lock(&dir.path().join("lock"))?,
    };
    db.save(r)?;
    db.load()
}
