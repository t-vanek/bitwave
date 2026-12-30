//! Offline separation of duties. Guardians never give the owner a signing key.
//! The sole privileged operation here is a vote on one exact current state.
use super::*;
use succession::files;
use transport::{Pool, run};
const SECRET: &[u8] = b"BitWave/restriction-guardian/2\0";
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub(in crate::net) struct Council(pub [Hash; 3]);

fn verify(key: Hash, message: Hash, sig: &[u8]) -> Result<()> {
    EndpointId::from_bytes(&key)?.verify(&message, &Signature::from_bytes(sig.try_into()?))?;
    Ok(())
}
fn sign(k: &SecretKey, m: Hash) -> Vec<u8> {
    k.sign(&m).to_bytes().to_vec()
}
pub(in crate::net) fn contact(k: &SecretKey, room: Hash) -> String {
    let key = *k.public().as_bytes();
    format!(
        "{}.{}",
        B64.encode(key),
        B64.encode(sign(k, hash(&(SECRET, room, key))))
    )
}
pub fn create(code: &str, file: &Path, pass: &str) -> Result<String> {
    ensure!(pass.chars().count() >= 12, "Zadej alespoň 12 znaků.");
    let t = parse_ticket(code)?;
    ensure!(t.era().is_some());
    let room = archive::scope(&t);
    let seed = Zeroizing::new(rand::random::<Hash>());
    let mut plain = Zeroizing::new(room.to_vec());
    plain.extend_from_slice(seed.as_ref());
    files::write(file, &files::encrypt(SECRET, &plain, pass)?)?;
    ensure!(files::decrypt(SECRET, file, pass)?.as_slice() == plain.as_slice());
    Ok(contact(&SecretKey::from_bytes(&seed), room))
}
impl Council {
    pub fn parse(lines: &str, room: Hash) -> Result<Self> {
        let mut keys = vec![];
        for line in lines.lines().map(str::trim).filter(|s| !s.is_empty()) {
            let (pk, s) = line
                .split_once('.')
                .context("Chybný kontakt držitele klíče.")?;
            let k: Hash = B64
                .decode(pk)?
                .try_into()
                .map_err(|_| anyhow::anyhow!("Chybný klíč."))?;
            verify(k, hash(&(SECRET, room, k)), &B64.decode(s)?)?;
            keys.push(k);
        }
        keys.sort();
        let c = Self(
            keys.try_into()
                .map_err(|_| anyhow::anyhow!("Vlož tři veřejné kontakty nezávislých držitelů."))?,
        );
        c.check()?;
        Ok(c)
    }
    pub fn check(&self) -> Result<()> {
        ensure!(
            self.0.windows(2).all(|p| p[0] < p[1]),
            "Klíče musí být různé."
        );
        for k in &self.0 {
            EndpointId::from_bytes(k)?;
        }
        Ok(())
    }
    pub(super) fn verify(&self, t: &Ticket) -> Result<()> {
        self.check()?;
        let (owner, _, issuer) = t.ruler().context("Chybí správce.")?;
        let g = t.witnesses().context("Chybí ověřovatelé.")?;
        ensure!(
            self.0
                .iter()
                .all(|k| *k != owner && *k != issuer && !t.roots().contains(k) && !g.contains(k)),
            "Použij oddělené klíče schvalovatelů."
        );
        Ok(())
    }
    pub fn description(self) -> String {
        self.0
            .iter()
            .map(identity::fingerprint)
            .collect::<Vec<_>>()
            .join("\n")
    }
}
#[derive(Clone, Serialize, Deserialize)]
enum Edit {
    Lift(Hash, u64, custom::moderation::Order),
    Restore(Hash, (u64, Hash, u64)),
    Rotate(String),
}
impl Edit {
    fn description(&self, room: Hash) -> Result<String> {
        Ok(match self {
            Self::Lift(id, epoch, o) => format!(
                "Zrušit omezení „{}“ z generace {}\nProfil {}\nID {}",
                o.action.label(),
                epoch,
                identity::fingerprint(&o.target),
                identity::fingerprint(id)
            ),
            Self::Restore(k, (epoch, id, _)) => format!(
                "Povolit nové schválení profilu {}\nZrušené členství {} z generace {}",
                identity::fingerprint(k),
                identity::fingerprint(id),
                epoch
            ),
            Self::Rotate(s) => format!(
                "Vyměnit všechny schvalovatele za\n{}",
                Council::parse(s, room)?.description()
            ),
        })
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct Proposal {
    head: Head,
    issuer: Hash,
    council: Council,
    edit: Edit,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Decision {
    proposal: Proposal,
    owner: Vec<u8>,
    profile: Vec<u8>,
    approvals: BTreeMap<Hash, Vec<u8>>,
}
impl Decision {
    fn id(&self) -> Hash {
        hash(&(PROTOCOL, b"restricted-change", &self.proposal))
    }
    fn validate(&self, t: &Ticket) -> Result<()> {
        let p = &self.proposal;
        ensure!(p.head.live(t) && t.ruler().is_some_and(|r| r.2 == p.issuer));
        p.council.verify(t)?;
        verify(p.issuer, self.id(), &self.owner)?;
        let (owner, fp, _) = t.ruler().context("Chybí původce žádosti.")?;
        let id = EndpointId::from_bytes(&owner)?;
        hybrid::verify_binding(id, &self.id(), &self.profile, fp)?;
        hybrid::verify(id, &self.id(), &self.profile)?;
        for (&key, sig) in &self.approvals {
            ensure!(p.council.0.contains(&key));
            verify(key, self.id(), sig)?;
        }
        Ok(())
    }
    pub(super) fn apply(&self, t: &Ticket, h: Head, l: &mut RestrictionLedger) -> Result<()> {
        self.validate(t)?;
        ensure!(self.approvals.len() >= 2, "Chybí dva nezávislé souhlasy.");
        ensure!(
            h == self.proposal.head
                && h.ledger == l.id()
                && l.council == Some(self.proposal.council),
            "Stav se změnil. Připrav novou žádost."
        );
        match &self.proposal.edit {
            Edit::Lift(id, epoch, o) => {
                ensure!(l.orders.get(id) == Some(&(*epoch, o.clone())));
                l.orders.remove(id);
            }
            Edit::Restore(k, entry) => {
                ensure!(l.revoked.get(k) == Some(entry));
                l.revoked.remove(k);
            }
            Edit::Rotate(lines) => {
                let next = Council::parse(lines, h.room)?;
                ensure!(
                    next.0.iter().all(|k| !self.proposal.council.0.contains(k)),
                    "Výměna vyžaduje tři nové klíče."
                );
                next.verify(t)?;
                l.council = Some(next);
            }
        }
        Ok(())
    }
    pub fn read(code: &str, path: &Path) -> Result<Self> {
        let d: Self = decode(&files::read(path)?)?;
        d.validate(&parse_ticket(code)?)?;
        Ok(d)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        files::write(path, &bytes(self)?)
    }
    pub fn description(&self) -> Result<String> {
        let p = &self.proposal;
        Ok(format!(
            "{}\nMístnost {}\nOtisk žádosti {}\nSouhlasy {} ze 2",
            p.edit.description(p.head.room)?,
            identity::fingerprint(&p.head.room),
            identity::fingerprint(&self.id()),
            self.approvals.len()
        ))
    }
    pub(super) fn vote(&mut self, key: &SecretKey) -> Result<()> {
        let pk = *key.public().as_bytes();
        ensure!(
            self.proposal.council.0.contains(&pk) && !self.approvals.contains_key(&pk),
            "Neplatný nebo již použitý klíč."
        );
        self.approvals.insert(pk, sign(key, self.id()));
        Ok(())
    }
    pub fn approve(&mut self, path: &Path, pass: &str) -> Result<()> {
        let plain = files::decrypt(SECRET, path, pass)?;
        ensure!(plain.len() == 64 && plain[..32] == self.proposal.head.room);
        self.vote(&SecretKey::from_bytes(plain[32..].try_into()?))
    }
    pub fn merge(&mut self, code: &str, path: &Path) -> Result<()> {
        let other = Self::read(code, path)?;
        ensure!(other.id() == self.id(), "Jiná žádost.");
        self.approvals.extend(other.approvals);
        Ok(())
    }
    pub fn submit(&self, code: &str) -> Result<()> {
        let t = parse_ticket(code)?;
        let (grant, seed) = membership::Book::local(&t)?;
        let key = SecretKey::from_bytes(&*seed.context("Chybí zařízení vlastníka.")?);
        run(async {
            let pool = Pool::new(t.witnesses().context("Chybí ověřovatelé.")?).await?;
            let (h, r, ..) = client::active(&pool, &t, rand::random()).await?;
            let (_, mut ledger) = pool.rules(grant.id(), h).await?;
            self.apply(&t, h, &mut ledger)?;
            pool.propose(h, r, Change::Adjust(self.clone()), &key)
                .await?;
            Ok(())
        })
    }
}
pub struct List {
    head: Head,
    ledger: RestrictionLedger,
}
impl List {
    pub fn load(code: &str) -> Result<Self> {
        let t = parse_ticket(code)?;
        let (grant, seed) = membership::Book::local(&t)?;
        ensure!(seed.is_some(), "Vyžaduje zařízení vlastníka.");
        run(async {
            let pool = Pool::new(t.witnesses().context("Chybí ověřovatelé.")?).await?;
            let (h, ..) = client::active(&pool, &t, rand::random()).await?;
            ensure!(hash(&grant.id()) == h.grant);
            let (_, ledger) = pool.rules(grant.id(), h).await?;
            Ok(Self { head: h, ledger })
        })
    }
    fn edits(&self) -> impl Iterator<Item = Edit> + '_ {
        self.ledger
            .orders
            .iter()
            .map(|(id, (e, o))| Edit::Lift(*id, *e, o.clone()))
            .chain(
                self.ledger
                    .revoked
                    .iter()
                    .map(|(k, r)| Edit::Restore(*k, *r)),
            )
    }
    pub fn rows(&self) -> Vec<String> {
        self.edits()
            .filter_map(|e| e.description(self.head.room).ok())
            .collect()
    }
    pub fn description(&self) -> String {
        format!(
            "Převzatá omezení · {} příkazů a {} zrušených členství\nSchvalovatelé\n{}",
            self.ledger.orders.len(),
            self.ledger.revoked.len(),
            self.ledger.council.unwrap().description()
        )
    }
    pub fn request(&self, code: &str, index: Option<usize>, contacts: &str) -> Result<Decision> {
        let t = parse_ticket(code)?;
        let edit = if let Some(i) = index {
            self.edits().nth(i).context("Neznámé omezení.")?
        } else {
            Council::parse(contacts, self.head.room)?.verify(&t)?;
            Edit::Rotate(contacts.to_string())
        };
        let (_, seed) = membership::Book::local(&t)?;
        let key = SecretKey::from_bytes(&*seed.context("Chybí klíč vlastníka.")?);
        let mut d = Decision {
            proposal: Proposal {
                head: self.head,
                issuer: *key.public().as_bytes(),
                council: self.ledger.council.context("Chybí schvalovatelé.")?,
                edit,
            },
            owner: vec![],
            profile: vec![],
            approvals: BTreeMap::new(),
        };
        d.owner = sign(&key, d.id());
        d.profile = identity::existing_profile()?.sign(&d.id())?;
        d.validate(&t)?;
        Ok(d)
    }
}
