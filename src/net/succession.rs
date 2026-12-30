//! Room authority certificates, with optional mandatory witness confirmation.
//! The invitation's original discovery key and archive scope never change.
use super::*;
use archive::{Hash, digest};
use iroh::{EndpointId, SecretKey, Signature};
use membership::{Anchor, Book, Grant};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;
pub(super) mod files;
#[cfg(test)]
pub(super) mod tests;

pub(crate) const MAX_CODE: usize = 512 * 1024;
const MAX_STEPS: usize = 32;
const DOMAIN: &[u8] = b"BitWave/authority-transition/1";
const CONFLICT: &str =
    "Konflikt vlastnictví. Přenosy jsou pozastavené. Otevři nastavení identity a obnovu správy.";
#[derive(Serialize, Deserialize)]
pub(super) struct Certificate {
    pub origin: Anchor,
    steps: Vec<Step>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Change {
    room: Hash,
    epoch: u64,
    previous: Hash,
    owner: Hash,
    fp: Hash,
    issuer: Hash,
    roots: Vec<Hash>,
    resolves: Vec<Hash>,
    checkpoint: Option<Hash>,
    retain: bool,
}
impl Change {
    fn bytes(&self) -> Vec<u8> {
        postcard::to_allocvec(&(DOMAIN, self)).expect("bounded transition")
    }
    fn id(&self) -> Hash {
        digest(&self.bytes())
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct Step {
    change: Change,
    owner_proof: Vec<u8>,
    issuer_proof: Vec<u8>,
    predecessor: Vec<u8>,
    votes: BTreeMap<Hash, Vec<u8>>,
    evidence: Vec<Vec<u8>>,
}
fn check_signature(key: Hash, message: &[u8], signature: &[u8]) -> Result<()> {
    EndpointId::from_bytes(&key)?.verify(message, &Signature::from_bytes(signature.try_into()?))?;
    Ok(())
}
fn quorum(roots: &[Hash]) -> usize {
    if roots.len() == 3 { 2 } else { 1 }
}
impl Ticket {
    fn steps(&self) -> &[Step] {
        match &self.1 {
            Route::Certified(c) => &c.steps,
            _ => &[],
        }
    }
    pub(super) fn ruler(&self) -> Option<(Hash, Hash, Hash)> {
        let a = self.anchor()?;
        Some(self.steps().last().map_or((a.owner, a.fp, a.issuer), |s| {
            let c = &s.change;
            (c.owner, c.fp, c.issuer)
        }))
    }
    pub(super) fn era(&self) -> Option<Hash> {
        self.steps().last().map(|s| s.change.id())
    }
    pub(super) fn control_scope(&self) -> Hash {
        self.era().unwrap_or_else(|| archive::scope(self))
    }
    pub(super) fn successor_of(&self, base: &Ticket) -> bool {
        descends(self, base) && self.steps().len() == base.steps().len() + 1
    }
    pub(super) fn witnesses(&self) -> Option<witnesses::Group> {
        let s = self.steps().last()?;
        witnesses::Binding::parse(s.change.checkpoint, &s.evidence)
            .ok()
            .flatten()
            .map(|b| b.group)
    }
    pub(super) fn number(&self) -> u64 {
        self.steps().len() as u64
    }
    pub(super) fn guardians(&self) -> Option<witnesses::approval::Council> {
        let s = self.steps().last()?;
        witnesses::Binding::parse(s.change.checkpoint, &s.evidence)
            .ok()
            .flatten()?
            .guardians
    }
    pub(super) fn witness_steps(
        &self,
    ) -> Result<Vec<(Hash, Hash, Option<witnesses::Group>, witnesses::Group)>> {
        let mut out = vec![];
        let mut prev = None;
        for s in self.steps() {
            if let Some(b) = witnesses::Binding::parse(s.change.checkpoint, &s.evidence)? {
                if b.guardians.is_some() {
                    out.push((s.change.previous, s.change.id(), prev, b.group.clone()));
                }
                prev = Some(b.group);
            }
        }
        Ok(out)
    }
    pub(super) fn roots(&self) -> &[Hash] {
        self.steps().last().map_or(&[], |s| &s.change.roots)
    }
    fn next(&self, step: Step) -> Result<Ticket> {
        let mut steps = self.steps().to_vec();
        steps.push(step);
        let origin = postcard::from_bytes(&postcard::to_allocvec(
            self.anchor().context("Chybí kotva.")?,
        )?)?;
        Ok(Ticket(
            self.0,
            Route::Certified(Box::new(Certificate { origin, steps })),
        ))
    }
}
pub fn epoch(code: &str) -> usize {
    parse_ticket(code).map_or(0, |t| t.steps().len())
}
pub(super) fn verify(t: &Ticket) -> Result<()> {
    verify_inner(t, true)
}
fn verify_inner(t: &Ticket, proofs: bool) -> Result<()> {
    let Route::Certified(c) = &t.1 else {
        return Ok(());
    };
    ensure!(c.origin.key()? == t.0 && (1..=MAX_STEPS).contains(&c.steps.len()));
    let mut council: Option<witnesses::Group> = None;
    let mut previous = archive::scope(t);
    let mut old_owner = c.origin.owner;
    let mut old_fp = c.origin.fp;
    let mut guardians = None;
    let mut old_roots: &[Hash] = &[];
    let mut used = BTreeSet::from([c.origin.issuer, c.origin.owner]);
    for (i, s) in c.steps.iter().enumerate() {
        let x = &s.change;
        ensure!(
            x.room == archive::scope(t) && x.epoch == i as u64 + 1 && x.previous == previous,
            "Chybí návaznost správy."
        );
        ensure!(
            matches!(x.roots.len(), 1 | 3)
                && x.roots.is_sorted()
                && x.resolves.len() <= 8
                && (x.resolves.is_empty()
                    || x.resolves.len() >= 2 && x.resolves.windows(2).all(|p| p[0] < p[1]))
        );
        ensure!(
            x.resolves.is_empty() || i > 0 && !x.retain,
            "První certifikát nemůže rozhodovat konflikt."
        );
        let bound = witnesses::Binding::parse(x.checkpoint, &s.evidence)?;
        if let Some(b) = &bound {
            ensure!(
                guardians.is_none() || guardians == b.guardians,
                "Změna ochrany zákazů v obnově není povolena."
            );
            if let Some(keys) = b.guardians {
                ensure!(keys.0.iter().all(|k| !used.contains(k)
                    && !x.roots.contains(k)
                    && *k != x.owner
                    && *k != x.issuer
                    && !b.group.contains(k)));
            }
            ensure!(
                i > 0
                    && x.resolves.is_empty()
                    && !x.retain
                    && x.roots.len() == 3
                    && old_roots.len() == 3,
                "Distribuovaná ochrana vyžaduje trojici obnovovacích klíčů a uzavřený vstup."
            );
            ensure!(
                used.iter()
                    .chain(x.roots.iter())
                    .chain([&x.owner, &x.issuer])
                    .all(|k| !b.group.contains(k))
            );
            if let Some(old) = &council
                && old != &b.group
            {
                ensure!(
                    old.0.iter().all(|p| !b.group.contains(&p.key)),
                    "Novou sadu tvoří čtyři nové uzly."
                );
            }
        } else {
            ensure!(council.is_none(), "Distribuovanou ochranu nelze vypnout.");
            if proofs {
                verify_evidence(t, i, s)?;
            }
        }
        ensure!(!x.retain || x.checkpoint.is_some());
        ensure!(
            x.owner == old_owner || (i > 0 && old_roots.len() == 3 && !x.retain),
            "Změna identity vyžaduje předchozí sadu tří klíčů a uzavřený vstup."
        );
        if x.owner == old_owner {
            ensure!(x.fp == old_fp);
        } else {
            ensure!(used.insert(x.owner));
        }
        ensure!(used.insert(x.issuer));
        for key in &x.roots {
            ensure!(used.insert(*key), "Opakovaný klíč obnovy.");
        }
        let bytes = x.bytes();
        hybrid::verify_binding(
            EndpointId::from_bytes(&x.owner)?,
            &bytes,
            &s.owner_proof,
            x.fp,
        )?;
        check_signature(x.issuer, &bytes, &s.issuer_proof)?;
        if i == 0 {
            check_signature(c.origin.issuer, &bytes, &s.predecessor)?;
        } else if x.owner != old_owner {
            hybrid::verify_binding(
                EndpointId::from_bytes(&old_owner)?,
                &bytes,
                &s.predecessor,
                old_fp,
            )?;
        } else {
            ensure!(s.predecessor.is_empty());
        }
        // All replacement keys are checked before retiring the old set.
        ensure!(
            x.roots.iter().all(|k| s.votes.contains_key(k)),
            "Ověř všechny nové klíče."
        );
        if i > 0 {
            let reconfigure = bound
                .as_ref()
                .is_some_and(|b| Some(&b.group) != council.as_ref() || guardians != b.guardians);
            let needed = if reconfigure || old_owner != x.owner || x.roots.len() < old_roots.len() {
                old_roots.len()
            } else {
                quorum(old_roots)
            };
            ensure!(
                old_roots
                    .iter()
                    .filter(|k| s.votes.contains_key(*k))
                    .count()
                    >= needed,
                "Chybí potvrzení původních klíčů."
            );
        }
        for (&key, sig) in &s.votes {
            ensure!(old_roots.contains(&key) || x.roots.contains(&key));
            check_signature(key, &bytes, sig)?;
        }
        guardians = bound.as_ref().and_then(|b| b.guardians);
        council = bound.map(|b| b.group);
        previous = x.id();
        old_owner = x.owner;
        old_fp = x.fp;
        old_roots = &x.roots;
    }
    ensure!(
        t.code()?.len() <= MAX_CODE - 512,
        "Historie změn je příliš dlouhá."
    );
    Ok(())
}

// Persist the public trust floor independently of an importable archive.
// Advance on verified ancestry only. A resolution names the conflicting
// children of the common parent, including forks with longer descendants.
fn covers(new: &Ticket, old: &Ticket) -> bool {
    if new.0 != old.0 || new.anchor().is_none() || old.anchor().is_none() {
        return false;
    }
    let i = common(new, old);
    i == old.steps().len()
        || i > 0
            && new.steps().get(i).is_some_and(|s| {
                let incoming = &s.change.resolves;
                let prior = &old.steps()[i].change;
                incoming.contains(&prior.id())
                    && prior.resolves.iter().all(|k| incoming.contains(k))
            })
}
fn common(a: &Ticket, b: &Ticket) -> usize {
    a.steps()
        .iter()
        .zip(b.steps())
        .take_while(|(l, r)| l.change.id() == r.change.id())
        .count()
}
fn location(t: &Ticket, ext: &str) -> Result<PathBuf> {
    Ok(root()?
        .join("membership")
        .join(format!("{}.{ext}", B64.encode(archive::scope(t)))))
}
pub(super) fn lock(t: &Ticket) -> Result<Option<fs::File>> {
    if !storage() || t.anchor().is_none() {
        return Ok(None);
    }
    use std::os::windows::fs::OpenOptionsExt;
    let path = location(t, "owner-lock")?;
    fs::create_dir_all(path.parent().unwrap())?;
    Ok(Some(
        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .open(path)
            .context("Místnost je otevřená. Nejprve ji zavři.")?,
    ))
}
fn pins(t: &Ticket) -> Result<Vec<Ticket>> {
    Ok(read_floor(t)?.0)
}
fn read_floor(t: &Ticket) -> Result<(Vec<Ticket>, BTreeSet<Hash>)> {
    if !storage() {
        return Ok(Default::default());
    }
    let p = location(t, "authority")?;
    if !p.try_exists()? {
        return Ok(Default::default());
    }
    ensure!(p.metadata()?.len() < 10 * MAX_CODE as u64);
    let bytes = history::protect(&fs::read(p)?, false)?;
    let (codes, rest) = postcard::take_from_bytes::<Vec<String>>(&bytes)?;
    ensure!((1..=8).contains(&codes.len()));
    let heads = codes
        .iter()
        .map(|s| {
            let a = parse_ticket(s)?;
            ensure!(a.0 == t.0 && a.era().is_some());
            Ok(a)
        })
        .collect::<Result<Vec<_>>>()?;
    let retired: BTreeSet<Hash> = if rest.is_empty() {
        BTreeSet::new()
    } else {
        postcard::from_bytes(rest)?
    };
    ensure!(
        retired.len() <= 8192
            && !retired.contains(&archive::scope(t))
            && heads.iter().all(|head| head
                .steps()
                .iter()
                .all(|s| !retired.contains(&s.change.id())))
    );
    Ok((heads, retired))
}
// Only hashes are persisted with the verified heads. Never take a path from disk.
fn purge(retired: &mut BTreeSet<Hash>) -> Result<()> {
    if retired.is_empty() {
        return Ok(());
    }
    let root = root()?;
    retired.retain(|scope| {
        let name = B64.encode(scope);
        let mut failed = false;
        for (dir, ext) in [
            ("membership", "members"),
            ("membership", "register-pending"),
            ("chat", "custom"),
            ("chat", "moderation"),
        ] {
            if let Err(e) = fs::remove_file(root.join(dir).join(format!("{name}.{ext}"))) {
                failed |= e.kind() != std::io::ErrorKind::NotFound;
            }
        }
        failed
    });
    Ok(())
}
fn retire_ancestors(head: &Ticket) {
    for n in 0..head.steps().len() {
        if let Ok(old) = prefix(head, n) {
            let _ = membership::forget(&old);
        }
    }
}
fn save_pins(t: &Ticket, list: &[&Ticket]) -> Result<()> {
    ensure!(!list.is_empty() && list.len() <= 8, CONFLICT);
    if !storage() {
        return Ok(());
    }
    let (previous, mut retired) = read_floor(t)?;
    if previous
        .iter()
        .chain(list.iter().copied())
        .any(|p| p.witnesses().is_some())
    {
        ensure!(
            list.len() == 1
                && list[0].witnesses().is_some()
                && previous.iter().all(|p| descends(list[0], p)),
            "Konflikt distribuované správy. Ověř aktuální certifikát a kvórum."
        );
        witnesses::confirm(list[0])?;
    }
    purge(&mut retired)?;
    if let [head] = list {
        for branch in previous
            .iter()
            .filter(|b| covers(head, b) && !descends(head, b))
        {
            retired.extend(
                branch.steps()[common(head, branch)..]
                    .iter()
                    .map(|s| s.change.id()),
            );
        }
    }
    ensure!(
        retired.len() <= 8192
            && list.iter().all(|head| head
                .steps()
                .iter()
                .all(|s| !retired.contains(&s.change.id())))
    );
    let codes = list.iter().map(|x| x.code()).collect::<Result<Vec<_>>>()?;
    // The retirement list and the new authority share one commit point.
    durable::atomic(
        &location(t, "authority")?,
        &history::protect(&postcard::to_allocvec(&(codes, &retired))?, true)?,
    )?;
    let _ = purge(&mut retired);
    if let [head] = list {
        retire_ancestors(head);
    }
    Ok(())
}
// Forget the private sidecars for every reachable generation. Retain the
// signed public floor so reopening an older invite cannot resurrect its owner.
pub(super) fn forget(t: &Ticket) -> Result<()> {
    ensure!(
        !location(t, "quorum-pending")?.try_exists()?,
        "Nejdřív dokonči rozpracovanou aktivaci."
    );
    let mut seen = BTreeSet::new();
    let (known, mut retired) = read_floor(t)?;
    purge(&mut retired)?;
    ensure!(
        retired.is_empty(),
        "Nelze smazat soubory starší správy. Zavři je a opakuj odstranění."
    );
    for head in std::iter::once(t).chain(known.iter()) {
        for n in 0..=head.steps().len() {
            let item = prefix(head, n)?;
            if seen.insert(item.control_scope()) {
                custom::forget(&item)?;
                membership::forget(&item)?;
            }
        }
    }
    Ok(())
}
pub(super) fn resume(t: &mut Ticket) -> Result<()> {
    if t.anchor().is_none() {
        return Ok(());
    }
    if storage() {
        ensure!(
            !location(t, "quorum-pending")?.try_exists()?,
            "Nejdřív dokonči aktivaci v nastavení obnovy správy."
        );
    }
    let (mut current, mut retired) = read_floor(t)?;
    purge(&mut retired)?;
    if let [head] = current.as_slice() {
        retire_ancestors(head);
    }
    if current.len() == 1 && covers(&current[0], t) {
        *t = current.remove(0);
    } else if current.iter().all(|p| descends(t, p)) {
        if t.era().is_some() {
            save_pins(t, &[t])?;
        }
    } else {
        let mut branches = current
            .iter()
            .filter(|p| !descends(t, p))
            .collect::<Vec<_>>();
        if !current.iter().any(|p| covers(p, t)) {
            branches.push(t);
            save_pins(t, &branches)?;
        }
        bail!(CONFLICT)
    }
    Ok(())
}
pub(super) fn observe(current: &Ticket, other: &Ticket) -> Result<()> {
    if current.0 != other.0 || other.era().is_none() || covers(current, other) {
        return Ok(());
    }
    if descends(other, current) {
        save_pins(current, &[other])?;
        bail!(
            "Změnila se správa místnosti. Přenosy jsou ukončené. Znovu otevři uloženou místnost."
        );
    }
    save_pins(current, &[current, other])?;
    bail!(CONFLICT)
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    code: String,
    grant: Grant,
    rules: Vec<u8>,
}
impl Snapshot {
    fn local(t: &Ticket) -> Result<Option<Self>> {
        if !membership::location(t)?.try_exists()? {
            return Ok(None);
        }
        let (mut grant, _) = Book::local(t)?;
        grant.key.fill(0);
        let b = custom::offline_board(t)?;
        ensure!(
            !b.journal_failed && b.owner().is_some(),
            "Chybí úplná pravidla. Použij ověřený stav od člena."
        );
        Ok(Some(Self {
            code: t.code()?,
            grant,
            rules: custom::portable(&b)?,
        }))
    }
    fn validate(&self, t: &Ticket) -> Result<custom::Board> {
        ensure!(
            self.code == t.code()? && self.grant.key == [0; 24],
            "Stav patří jiné generaci."
        );
        self.grant.verify_register(t)?;
        let b = custom::validate(t, &self.rules)?;
        ensure!(
            b.owner() == t.ruler().map(|x| x.0),
            "Chybí podepsaná pravidla."
        );
        Ok(b)
    }
    fn id(&self) -> Result<Hash> {
        Ok(digest(&postcard::to_allocvec(self)?))
    }
}
pub fn export_state(code: &str, file: &Path, password: &str) -> Result<()> {
    let mut t = parse_ticket(code)?;
    ensure!(t.anchor().is_some());
    let _guard = lock(&t)?;
    resume(&mut t)?;
    let snapshot = Snapshot::local(&t)?.context("Chybí uložený stav místnosti.")?;
    snapshot.validate(&t)?;
    files::write_state(file, password, &postcard::to_allocvec(&snapshot)?)
}
pub fn read_invite(path: &Path) -> Result<String> {
    let s = String::from_utf8(files::read(path)?)?;
    ensure!(parse_ticket(&s)?.era().is_some(), "Neplatný certifikát.");
    Ok(s)
}
pub fn export_invite(code: &str, path: &Path) -> Result<()> {
    let mut t = parse_ticket(code)?;
    let _guard = lock(&t)?;
    resume(&mut t)?;
    ensure!(t.era().is_some(), "Obnova není zapnutá.");
    files::write(path, t.code()?.as_bytes())
}
pub fn inspect_key(code: &str, path: &Path, pass: &str) -> Result<String> {
    let mut t = parse_ticket(code)?;
    ensure!(t.anchor().is_some(), "Vyber chráněnou místnost.");
    let _guard = lock(&t)?;
    let mut known = pins(&t)?;
    if known.len() == 1 && covers(&known[0], &t) {
        t = known.remove(0);
    } else {
        ensure!(
            known.is_empty() || known.len() == 1 && descends(&t, &known[0]),
            CONFLICT
        );
    }
    let k = SecretKey::from_bytes(&*files::key(path, pass, archive::scope(&t))?);
    ensure!(
        t.roots().contains(k.public().as_bytes()),
        "Tento klíč není součástí aktuální sady."
    );
    Ok(format!(
        "generace {} · {}",
        t.steps().len(),
        identity::fingerprint(k.public().as_bytes())
    ))
}

#[derive(Serialize, Deserialize)]
pub struct Request {
    base: String,
    step: Step,
}
impl Request {
    fn previous(&self) -> Result<Ticket> {
        let t = parse_ticket(&self.base)?;
        let (owner, fp, _) = t.ruler().context("Chybí správa.")?;
        let c = &self.step.change;
        ensure!(
            c.room == archive::scope(&t)
                && c.previous == t.control_scope()
                && c.epoch == t.steps().len() as u64 + 1
        );
        ensure!(matches!(c.roots.len(), 1 | 3) && c.roots.windows(2).all(|p| p[0] < p[1]));
        let bytes = c.bytes();
        hybrid::verify_binding(
            EndpointId::from_bytes(&c.owner)?,
            &bytes,
            &self.step.owner_proof,
            c.fp,
        )?;
        check_signature(c.issuer, &bytes, &self.step.issuer_proof)?;
        for (&key, sig) in &self.step.votes {
            ensure!(t.roots().contains(&key) || c.roots.contains(&key));
            check_signature(key, &bytes, sig)?;
        }
        ensure!(c.roots.iter().all(|k| self.step.votes.contains_key(k)));
        if t.era().is_some() && owner != c.owner && !self.step.predecessor.is_empty() {
            hybrid::verify_binding(
                EndpointId::from_bytes(&owner)?,
                &bytes,
                &self.step.predecessor,
                fp,
            )?;
        }
        Ok(t)
    }
    pub fn read(path: &Path) -> Result<Self> {
        let req: Self = postcard::from_bytes(&files::read(path)?)?;
        let t = req.previous()?;
        let binding = witnesses::Binding::parse(req.step.change.checkpoint, &req.step.evidence)?;
        if binding.is_none() {
            ensure!(t.witnesses().is_none());
            verify_evidence(&t, t.steps().len(), &req.step)?;
        }
        ensure!(t.era().is_some(), "Žádost není pro obnovovací klíče.");
        let proposed = t.next(req.step.clone())?;
        ensure!(
            pins(&t)?
                .iter()
                .all(|p| covers(&t, p) || covers(&proposed, p)),
            "Zastaralá žádost."
        );
        Ok(req)
    }
    pub fn write(&self, file: &Path) -> Result<()> {
        files::write(file, &postcard::to_allocvec(self)?)
    }
    pub fn description(&self) -> String {
        let x = &self.step.change;
        format!(
            "Místnost {}\nGenerace {} · nových klíčů {} · {}\nNový vlastník {}\nKlíč správy {}\nOtisk celé žádosti {}",
            identity::fingerprint(&x.room),
            x.epoch,
            x.roots.len(),
            if x.retain {
                "převzít členy a role"
            } else {
                "znovu ověřit členy a role"
            },
            identity::fingerprint(&x.owner),
            identity::fingerprint(&x.issuer),
            identity::fingerprint(&x.id())
        ) + &if let Ok(Some(b)) = witnesses::Binding::parse(x.checkpoint, &self.step.evidence) {
            format!(
                "\nDistribuovaná ochrana · potvrď všechny čtyři kontakty\n{}\nPůvodní klíče pro rušení zákazů\n{}",
                b.group.description(),
                b.guardians.map(|c| c.description()).unwrap_or_default()
            )
        } else if x.resolves.is_empty() {
            String::new()
        } else {
            format!(
                "\nRozhodnutí konfliktu z generace {}. Nahrazené větve\n{}",
                x.epoch - 1,
                x.resolves
                    .iter()
                    .map(identity::fingerprint)
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        }
    }
    pub fn approve(&mut self, path: &Path, pass: &str) -> Result<()> {
        let t = self.previous()?;
        let seed = files::key(path, pass, archive::scope(&t))?;
        let key = SecretKey::from_bytes(&seed);
        let id = *key.public().as_bytes();
        ensure!(t.roots().contains(&id), "Klíč nepatří původní sadě.");
        ensure!(
            !self.step.votes.contains_key(&id),
            "Tento klíč už hlasoval."
        );
        self.step
            .votes
            .insert(id, key.sign(&self.step.change.bytes()).to_bytes().to_vec());
        Ok(())
    }
    pub fn consent(&mut self) -> Result<()> {
        let t = self.previous()?;
        let s = identity::existing_profile()?;
        ensure!(
            t.era().is_some()
                && t.ruler().unwrap().0 == *s.public().as_bytes()
                && self.step.change.owner != *s.public().as_bytes(),
            "Potřebuješ původní profil vlastníka."
        );
        self.step.predecessor = s.sign(&self.step.change.bytes())?;
        Ok(())
    }
    pub fn merge(&mut self, path: &Path) -> Result<()> {
        let other = Self::read(path)?;
        ensure!(
            self.base == other.base && self.step.change.id() == other.step.change.id(),
            "Jiná žádost."
        );
        self.step.votes.extend(other.step.votes);
        if !other.step.predecessor.is_empty() {
            self.step.predecessor = other.step.predecessor;
        }
        Ok(())
    }
}
pub struct Plan {
    base: Ticket,
    source: Option<Snapshot>,
    local: Hash,
    damaged: bool,
    denied: BTreeSet<Hash>,
    pub transfer: bool,
    pub validators: String,
    pub guardians: String,
    evidence: Vec<Vec<u8>>,
    seed: Zeroizing<Hash>,
    keys: Vec<Zeroizing<Hash>>,
    resolves: Vec<Hash>,
    pub request: Option<Request>,
}
fn prefix(t: &Ticket, n: usize) -> Result<Ticket> {
    // Only called with verified tickets. Do not reverify every prefix.
    let mut copy: Ticket = postcard::from_bytes(&postcard::to_allocvec(t)?)?;
    if let Route::Certified(c) = &mut copy.1 {
        c.steps.truncate(n);
    }
    if n == 0 {
        let a = postcard::from_bytes(&postcard::to_allocvec(copy.anchor().unwrap())?)?;
        return Ok(Ticket(t.0, Route::Members(Box::new(a))));
    }
    Ok(copy)
}
impl Plan {
    pub fn begin(code: &str) -> Result<Self> {
        let mut t = parse_ticket(code)?;
        ensure!(t.anchor().is_some(), "Vyber místnost se schvalováním.");
        let _guard = lock(&t)?;
        let owner = identity::existing_profile()?;
        let mut heads = pins(&t)?;
        if !heads.iter().any(|a| covers(a, &t)) {
            heads.retain(|a| !descends(&t, a));
            if heads.iter().any(|a| covers(&t, a)) {
                bail!("Nejdřív výslovně přijmi rozhodnutí konfliktu jako ověřený certifikát.");
            }
            heads.push(parse_ticket(&t.code()?)?);
            if t.era().is_some() {
                save_pins(&t, &heads.iter().collect::<Vec<_>>())?;
            }
        }
        let mut resolves = BTreeSet::new();
        let mut evidence = BTreeMap::new();
        if heads.len() > 1 {
            let n = heads.iter().map(|x| common(&heads[0], x)).min().unwrap();
            ensure!(
                n > 0,
                "Konflikt zakládajících certifikátů. Bez společné obnovovací sady se správa neodemkne."
            );
            for head in &heads {
                let x = &head.steps().get(n).context(CONFLICT)?.change;
                let mut witness = head.steps()[n].clone();
                for bytes in std::mem::take(&mut witness.evidence) {
                    let prior: Step = postcard::from_bytes(&bytes)?;
                    evidence.insert(prior.change.id(), bytes);
                }
                evidence.insert(x.id(), postcard::to_allocvec(&witness)?);
                resolves.insert(x.id());
                resolves.extend(x.resolves.iter().copied());
            }
            ensure!(resolves.len() <= 8, CONFLICT);
            t = prefix(&heads[0], n)?;
        } else if let Some(head) = heads.pop() {
            t = head;
        }
        if t.era().is_none() {
            let (owner, _, issuer) = t.ruler().unwrap();
            ensure!(
                owner == *identity::existing_profile()?.public().as_bytes(),
                "Nastavení obnovy vyžaduje původního vlastníka."
            );
            let secret = Book::local(&t)?.1.context(
                "Chybí původní klíč správy. Nejprve načti aktuální certifikát místnosti.",
            )?;
            ensure!(*SecretKey::from_bytes(&secret).public().as_bytes() == issuer);
        }
        ensure!(
            t.ruler().unwrap().0 == *owner.public().as_bytes() || t.roots().len() == 3,
            "Nejdřív obnov identitu vlastníka."
        );
        let (local, unreadable) = local_digest(&t)?;
        let mut denied = BTreeSet::new();
        let state = Snapshot::local(&t);
        let custom = custom::location(&t)?;
        let damaged = unreadable
            || state.is_err()
            || matches!(&state, Ok(None))
                && (custom.exists() || custom.with_extension("moderation").exists());
        let source = state.unwrap_or(None);
        if damaged || !resolves.is_empty() {
            collect_denials(&t, &mut denied);
            for h in &heads {
                collect_denials(h, &mut denied);
            }
        }
        Ok(Self {
            validators: t.witnesses().map(|g| g.description()).unwrap_or_default(),
            guardians: String::new(),
            base: t,
            source,
            local,
            damaged,
            denied,
            transfer: false,
            evidence: evidence.into_values().collect(),
            seed: Zeroizing::new(rand::random()),
            keys: vec![],
            resolves: resolves.into_iter().collect(),
            request: None,
        })
    }
    pub fn import_state(&mut self, path: &Path, pass: &str) -> Result<()> {
        ensure!(self.request.is_none());
        let next = files::read_state(path, pass)?;
        let board = next.validate(&self.base)?;
        if let Some(old) = &self.source {
            let prev = old.validate(&self.base)?;
            ensure!(
                board.includes_policy(&prev),
                "Starší nebo nenavazující pravidla rolí."
            );
            let a = &old.grant;
            let b = &next.grant;
            ensure!(
                a.id() == b.id()
                    || b.state.revision > a.state.revision
                        && b.state.generation >= a.state.generation
                        && (a.state.revision + 1 != b.state.revision || b.state.previous == a.id()),
                "Starší či rozporné členství."
            );
            ensure!(
                a.state
                    .entries
                    .iter()
                    .all(|(p, m)| !m.revoked || b.state.revoked(*p)),
                "Snímek ruší známý zákaz."
            );
            ensure!(
                prev.active(archive::now())
                    .all(|o| o.action.once() || board.active(archive::now()).any(|x| x.id == o.id)),
                "Snímek ruší známé omezení."
            );
        }
        self.source = Some(next);
        Ok(())
    }
    pub fn damaged(&self) -> bool {
        self.damaged
    }
    pub fn changing_owner(&self) -> bool {
        identity::existing_profile()
            .is_ok_and(|s| *s.public().as_bytes() != self.base.ruler().unwrap().0)
    }
    pub fn has_state(&self) -> bool {
        self.source.is_some()
    }
    pub fn migrating(&self) -> bool {
        self.base.era().is_none()
    }
    pub fn conflicting(&self) -> bool {
        !self.resolves.is_empty()
    }
    pub fn summary(&self) -> String {
        let (owner, _, _) = self.base.ruler().unwrap();
        format!(
            "Místnost {}\nVlastník {} · generace {} · původních klíčů {}\n{}",
            identity::fingerprint(&archive::scope(&self.base)),
            identity::fingerprint(&owner),
            self.base.steps().len(),
            self.base.roots().len(),
            self.source.as_ref().map_or_else(
                || "Chybí ověřený stav. Vstup bude uzavřený.".into(),
                |s| format!(
                    "Revize {} · profilů {} · odvolaných {}",
                    s.grant.state.revision,
                    s.grant.state.entries.len(),
                    s.grant.state.entries.values().filter(|m| m.revoked).count()
                )
            )
        )
    }
    pub fn members(&self) -> Result<Vec<String>> {
        let Some(s) = &self.source else {
            return Ok(vec![]);
        };
        let board = s.validate(&self.base)?;
        let mut rows: Vec<String> = s
            .grant
            .state
            .entries
            .iter()
            .map(|(id, m)| {
                format!(
                    "{} · {} · {} zařízení\n{}",
                    identity::fingerprint(id),
                    if m.revoked {
                        "odvoláno".to_owned()
                    } else if board.owner() == Some(*id) {
                        "vlastník".to_owned()
                    } else {
                        board
                            .policy()
                            .map(|p| {
                                let index = *p.members.get(id).unwrap_or(&p.default);
                                format!(
                                    "Role {} · {}",
                                    index as usize + 1,
                                    p.roles[index as usize].name
                                )
                            })
                            .unwrap_or_else(|| "člen".into())
                    },
                    m.devices.len(),
                    m.devices
                        .iter()
                        .map(identity::fingerprint)
                        .collect::<Vec<_>>()
                        .join("\n")
                )
            })
            .collect();
        if let Some(policy) = board.policy() {
            for (i, role) in policy.roles.iter().enumerate() {
                use custom::{DESIGN, PACK, SHARE, WELCOME, moderation as md};
                let flags = [
                    (DESIGN, "Vzhled"),
                    (PACK, "Sady"),
                    (SHARE, "Sdílení"),
                    (WELCOME, "Uvítání"),
                    (md::NO_CHAT, "Zákaz chatu"),
                    (md::NO_MIC, "Zákaz mikrofonu"),
                ];
                let labels = flags
                    .iter()
                    .chain(md::FLAGS)
                    .filter_map(|(f, label)| (role.rights & f != 0).then_some(*label))
                    .collect::<Vec<_>>();
                rows.push(format!(
                    "Role {} · {} {}\n{}",
                    i + 1,
                    role.name,
                    if i == policy.default as usize {
                        "(výchozí)"
                    } else {
                        ""
                    },
                    labels.join(", ")
                ));
            }
        }
        Ok(rows)
    }
    #[cfg(test)]
    pub(in crate::net) fn test_issuer(&self) -> SecretKey {
        SecretKey::from_bytes(&self.seed)
    }
    pub fn distributed(&self) -> bool {
        self.base.witnesses().is_some()
    }
    pub fn check_contacts(&self) -> Result<()> {
        witnesses::Group::parse(&self.validators)?;
        if self.needs_guardians() {
            witnesses::approval::Council::parse(&self.guardians, archive::scope(&self.base))?;
        }
        Ok(())
    }
    pub fn needs_guardians(&self) -> bool {
        self.base.guardians().is_none()
    }
    pub fn supports_distributed(&self) -> bool {
        self.base.roots().len() == 3 && !self.conflicting()
    }
    pub fn count(&self) -> usize {
        self.keys.len()
    }
    pub fn add_key(&mut self, file: &Path, pass: &str) -> Result<()> {
        ensure!(self.request.is_none() && self.keys.len() < 3);
        let key = Zeroizing::new(rand::random());
        files::write_key(file, pass, archive::scope(&self.base), &key)?;
        self.keys.push(key);
        Ok(())
    }
    pub fn prepare(&mut self, retain: bool) -> Result<()> {
        ensure!(self.request.is_none() && matches!(self.keys.len(), 1 | 3));
        ensure!(
            !retain || (self.has_state() && !self.conflicting() && !self.damaged),
            "Nejdřív ověř stav členství."
        );
        let owner = identity::existing_profile()?;
        let me = *owner.public().as_bytes();
        ensure!(
            me == self.base.ruler().unwrap().0
                || (self.transfer && self.base.roots().len() == 3 && !retain),
            "Nejdřív obnov identitu vlastníka. Změnu identity lze schválit jen se třemi klíči a uzavřeným vstupem."
        );
        let issuer = SecretKey::from_bytes(&self.seed);
        let mut roots = self
            .keys
            .iter()
            .map(|seed| *SecretKey::from_bytes(seed).public().as_bytes())
            .collect::<Vec<_>>();
        roots.sort();
        let snapshot = self.source.as_ref().map(Snapshot::id).transpose()?;
        let binding = if self.distributed() || !self.validators.trim().is_empty() {
            ensure!(
                self.supports_distributed() && !retain && roots.len() == 3,
                "Použij tři nové klíče a uzavřený vstup."
            );
            let group = witnesses::Group::parse(&self.validators)?;
            if let Some(old) = self.base.witnesses()
                && old != group
            {
                ensure!(
                    old.0.iter().all(|p| !group.contains(&p.key)),
                    "Výměna vyžaduje čtyři nové uzly."
                );
            }
            let guardians = match self.base.guardians() {
                Some(c) => c,
                None => witnesses::approval::Council::parse(
                    &self.guardians,
                    archive::scope(&self.base),
                )?,
            };
            Some(witnesses::Binding {
                group,
                snapshot,
                guardians: Some(guardians),
            })
        } else {
            None
        };
        let change = Change {
            room: archive::scope(&self.base),
            epoch: self.base.steps().len() as u64 + 1,
            previous: self.base.control_scope(),
            owner: me,
            fp: owner.fingerprint(),
            issuer: *issuer.public().as_bytes(),
            roots,
            resolves: self.resolves.clone(),
            checkpoint: binding.as_ref().map(witnesses::Binding::id).or(snapshot),
            retain,
        };
        let bytes = change.bytes();
        let predecessor = if self.migrating() {
            SecretKey::from_bytes(&*Book::local(&self.base)?.1.context("Chybí původní klíč.")?)
                .sign(&bytes)
                .to_bytes()
                .to_vec()
        } else {
            vec![]
        };
        let votes = self
            .keys
            .iter()
            .map(|k| {
                let key = SecretKey::from_bytes(k);
                (
                    *key.public().as_bytes(),
                    key.sign(&bytes).to_bytes().to_vec(),
                )
            })
            .collect();
        let step = Step {
            change,
            owner_proof: owner.sign(&bytes)?,
            issuer_proof: issuer.sign(&bytes).to_bytes().to_vec(),
            predecessor,
            votes,
            evidence: if let Some(b) = binding {
                vec![postcard::to_allocvec(&b)?]
            } else {
                self.evidence.clone()
            },
        };
        self.request = Some(Request {
            base: self.base.code()?,
            step,
        });
        self.keys.clear();
        Ok(())
    }
    pub fn approvals(&self) -> (usize, usize) {
        let Some(r) = &self.request else {
            return (0, 0);
        };
        let prev = self.base.roots();
        (
            prev.iter()
                .filter(|k| r.step.votes.contains_key(*k))
                .count(),
            if witnesses::Binding::parse(r.step.change.checkpoint, &r.step.evidence)
                .ok()
                .flatten()
                .is_some_and(|b| {
                    Some(b.group) != self.base.witnesses() || b.guardians != self.base.guardians()
                })
                || r.step.change.owner != self.base.ruler().unwrap().0
                || r.step.change.roots.len() < prev.len()
            {
                prev.len()
            } else {
                quorum(prev)
            },
        )
    }
    pub fn finish(&self) -> Result<String> {
        let _guard = lock(&self.base)?;
        ensure!(
            !location(&self.base, "quorum-pending")?.try_exists()?,
            "Dokonči rozpracovanou aktivaci v přehledu obnovy."
        );
        let req = self.request.as_ref().context("Nejdřív připrav žádost.")?;
        let next = self.base.next(req.step.clone())?;
        verify(&next)?;
        let heads = pins(&self.base)?;
        ensure!(
            heads.iter().all(|p| covers(&next, p) && !covers(p, &next)),
            "Změnila se generace správy. Otevři obnovu znovu."
        );
        ensure!(
            local_digest(&self.base)?.0 == self.local,
            "Během přípravy se změnil místní stav."
        );
        let s = identity::existing_profile()?;
        #[cfg(not(test))]
        let (_, device, _) = identity::acquire(
            archive::scope(&next),
            None,
            nearby::label(nearby::tag(&next)),
        )?;
        #[cfg(test)]
        let device = SecretKey::from_bytes(&rand::random());
        let old = self
            .source
            .as_ref()
            .map(|s| s.validate(&self.base))
            .transpose()?;
        let checkpoint =
            match witnesses::Binding::parse(req.step.change.checkpoint, &req.step.evidence)? {
                Some(b) => b.snapshot,
                None => req.step.change.checkpoint,
            };
        ensure!(checkpoint == self.source.as_ref().map(Snapshot::id).transpose()?);
        let retain = req.step.change.retain;
        // New sidecars have distinct names. The floor is the commit point.
        // On interruption the previous generation remains usable until then.
        if next.witnesses().is_some() {
            witnesses::client::preflight(&self.base, &next, &SecretKey::from_bytes(&self.seed))?;
        }
        // A sealed quorum will supply the authoritative roster and rules.
        // Do not block recovery on the size of an obsolete local snapshot.
        let sealed_source = self.base.witnesses().is_some();
        let empty = BTreeSet::new();
        let book = Book::stage(
            &next,
            &s,
            self.seed.clone(),
            *device.public().as_bytes(),
            self.source
                .as_ref()
                .filter(|_| !sealed_source)
                .map(|v| &v.grant),
            retain,
            self.base.ruler().unwrap().0,
            if sealed_source { &empty } else { &self.denied },
            None,
        )?;
        custom::stage(
            &next,
            &s,
            &book.signing_device().unwrap(),
            old.as_ref().filter(|_| next.witnesses().is_none()),
            retain,
            &book.current()?.state,
        )?;
        let code = next.code()?;
        if next.witnesses().is_some() {
            let mut bootstrap = None;
            if !sealed_source {
                let mut ledger = witnesses::RestrictionLedger::default();
                let r = &book.current()?.state;
                let empty_board = custom::validate(&self.base, &[])?;
                ledger.collect(
                    &self.base,
                    &next,
                    self.source.as_ref().map(|v| &v.grant.state).unwrap_or(r),
                    old.as_ref().unwrap_or(&empty_board),
                    0,
                )?;
                for (&k, m) in &r.entries {
                    if m.revoked {
                        ledger
                            .revoked
                            .insert(k, (self.base.number(), m.id, m.since));
                    }
                }
                ledger.check(&next)?;
                ledger.validate_register(r, true)?;
                bootstrap = Some(ledger);
            }
            mark_pending(&self.base, &next, false, bootstrap.as_ref())?;
            witnesses::activate(&self.base, &next, false, bootstrap)?;
        }
        save_pins(&next, &[&next])?;
        if next.witnesses().is_some() {
            let _ = fs::remove_file(location(&next, "quorum-pending")?);
        }
        // Never retire the previous signing secret before the commit.
        for old in heads.iter().chain(std::iter::once(&self.base)) {
            let _ = membership::forget(old);
        }
        Ok(code)
    }
}
pub fn accept(code: &str) -> Result<String> {
    let mut t = parse_ticket(code)?;
    ensure!(t.era().is_some());
    let _guard = lock(&t)?;
    let current = pins(&t)?;
    let path = location(&t, "quorum-pending")?;
    if path.try_exists()? {
        let (base, staged, _, _) = read_pending(&t, &path)?;
        // Only a previously pinned quorum can exclude a competing successor.
        // On first enrolment, unrelated witness sets cannot exclude each other.
        ensure!(
            (base.witnesses().is_some() || descends(&t, &staged))
                && t.witnesses().is_some()
                && descends(&t, &base)
                && t.steps().len() > base.steps().len()
                && t.control_scope() != staged.control_scope()
                && current.iter().all(|p| descends(&t, p)),
            "Potřebuješ potvrzený certifikát jiné obnovy stejné distribuované místnosti."
        );
        // save_pins checks the live quorum before committing the new floor.
        // Keep the journal until cleanup also succeeds, so a crash is retryable.
        save_pins(&t, &[&t])?;
        custom::forget(&staged)?;
        membership::forget(&staged)?;
        fs::remove_file(path)?;
        return t.code();
    }
    if current.iter().all(|p| covers(&t, p)) {
        save_pins(&t, &[&t])?;
    } else {
        resume(&mut t)?;
    }
    t.code()
}
#[cfg(test)]
thread_local! {static TEST_ROOT:std::cell::RefCell<Option<PathBuf>>=const{std::cell::RefCell::new(None)};}
pub(super) fn root() -> Result<PathBuf> {
    #[cfg(test)]
    {
        TEST_ROOT
            .with_borrow(Clone::clone)
            .context("Chybí izolované úložiště.")
    }
    #[cfg(not(test))]
    crate::vault::root()
}
pub(super) fn storage() -> bool {
    #[cfg(test)]
    {
        TEST_ROOT.with_borrow(Option::is_some)
    }
    #[cfg(not(test))]
    {
        true
    }
}

fn descends(t: &Ticket, old: &Ticket) -> bool {
    t.0 == old.0 && common(t, old) == old.steps().len()
}
fn local_digest(t: &Ticket) -> Result<(Hash, bool)> {
    let mut unreadable = false;
    let mut list = vec![];
    let heads = pins(t)?;
    for item in std::iter::once(t).chain(heads.iter()) {
        list.push(item.control_scope());
        let custom = custom::location(item)?;
        for p in [
            membership::location(item)?,
            custom.with_extension("moderation"),
            custom,
        ] {
            list.push(match p.try_exists() {
                Ok(false) => [0; 32],
                _ => match files::read(&p) {
                    Ok(bytes) => digest(&bytes),
                    Err(_) => {
                        // Never load unbounded corrupt files or restore rights from them.
                        unreadable = true;
                        let meta = p.metadata().ok();
                        let size = meta.as_ref().map(|m| m.len());
                        let stamp = meta
                            .and_then(|m| m.modified().ok())
                            .and_then(|d| d.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|d| d.as_nanos());
                        digest(&postcard::to_allocvec(&(b"unreadable", size, stamp))?)
                    }
                },
            });
        }
    }
    Ok((digest(&postcard::to_allocvec(&list)?), unreadable))
}
fn collect_denials(t: &Ticket, blocked: &mut BTreeSet<Hash>) {
    if let Ok((g, _)) = Book::local(t) {
        blocked.extend(
            g.state
                .entries
                .iter()
                .filter_map(|(p, m)| m.revoked.then_some(*p)),
        );
    }
    for b in custom::recovery_boards(t) {
        use custom::moderation::BAN;
        blocked.extend(
            b.active(archive::now())
                .filter_map(|o| (o.action.flag() & BAN != 0).then_some(o.target)),
        );
    }
}
pub fn fingerprints(code: &str) -> Result<String> {
    let t = parse_ticket(code)?;
    Ok(format!(
        "Místnost {}\nOtisk správy {}",
        identity::fingerprint(&archive::scope(&t)),
        identity::fingerprint(&t.control_scope())
    ))
}

// A resolution must demonstrate actual signed siblings. Encoded witnesses
// are flat, never recursively deserialized. The common prefix is rechecked
// using the same verification rules as ordinary ownership changes.
fn verify_evidence(t: &Ticket, i: usize, s: &Step) -> Result<()> {
    ensure!(
        s.evidence.len() == s.change.resolves.len() && s.evidence.len() <= 8,
        "Chybí doklad konfliktu."
    );
    if s.evidence.is_empty() {
        return Ok(());
    }
    ensure!(i > 0 && i <= t.steps().len() && s.evidence.len() >= 2);
    let mut parent = t.next(s.clone())?;
    if let Route::Certified(c) = &mut parent.1 {
        c.steps.truncate(i);
    }
    for (data, id) in s.evidence.iter().zip(&s.change.resolves) {
        let proof: Step = postcard::from_bytes(data)?;
        ensure!(proof.evidence.is_empty() && proof.change.id() == *id);
        ensure!(
            proof
                .change
                .resolves
                .iter()
                .all(|h| s.change.resolves.contains(h))
        );
        verify_inner(&parent.next(proof)?, false)?;
    }
    Ok(())
}
#[cfg(test)]
pub(super) fn test_storage(root: Option<PathBuf>) {
    TEST_ROOT.with_borrow_mut(|path| *path = root);
}

#[cfg(test)]
pub(super) fn stage_pending(base: &Ticket, next: &Ticket) -> Result<()> {
    mark_pending(base, next, false, None)
}
pub(super) fn mark_pending(
    base: &Ticket,
    next: &Ticket,
    ready: bool,
    bootstrap: Option<&witnesses::RestrictionLedger>,
) -> Result<()> {
    let data = postcard::to_allocvec(&(base.code()?, next.code()?, ready, bootstrap))?;
    durable::atomic(
        &location(base, "quorum-pending")?,
        &history::protect(&data, true)?,
    )
}
pub fn pending(code: &str) -> bool {
    parse_ticket(code)
        .and_then(|t| location(&t, "quorum-pending"))
        .is_ok_and(|p| p.exists())
}
fn read_pending(
    t: &Ticket,
    path: &Path,
) -> Result<(Ticket, Ticket, bool, Option<witnesses::RestrictionLedger>)> {
    ensure!(path.metadata()?.len() < 3 * MAX_CODE as u64);
    let (a, b, ready, bootstrap): (String, String, bool, Option<witnesses::RestrictionLedger>) =
        postcard::from_bytes(&history::protect(&fs::read(&path)?, false)?)?;
    let base = parse_ticket(&a)?;
    let next = parse_ticket(&b)?;
    ensure!(base.0 == t.0 && next.successor_of(&base) && next.witnesses().is_some());
    Ok((base, next, ready, bootstrap))
}
pub fn complete_pending(code: &str) -> Result<String> {
    let t = parse_ticket(code)?;
    let _guard = lock(&t)?;
    let path = location(&t, "quorum-pending")?;
    let (base, next, ready, bootstrap) = read_pending(&t, &path)?;
    ensure!(pins(&t)?.iter().all(|p| descends(&next, p)));
    let signer = identity::existing_profile()?;
    ensure!(*signer.public().as_bytes() == next.ruler().unwrap().0);
    witnesses::activate(&base, &next, ready, bootstrap)?;
    save_pins(&next, &[&next])?;
    let _ = fs::remove_file(path);
    next.code()
}
