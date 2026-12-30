//! Room-scoped moderation. Immutable orders are separate from replaceable
//! artwork. The owner checkpoints surviving orders when publishing new roles.
use super::*;
use std::collections::BTreeSet;
#[cfg(test)]
mod tests;

pub const WARN: u64 = 1 << 4;
pub const HIDE: u64 = 1 << 5;
pub const CHAT: u64 = 1 << 6;
pub const FILES: u64 = 1 << 7;
pub const REACT: u64 = 1 << 8;
pub const MUTE: u64 = 1 << 9;
pub const DROP_CALL: u64 = 1 << 10;
pub const STOP: u64 = 1 << 11;
pub const BLOCK_SHARE: u64 = 1 << 12;
pub const KICK: u64 = 1 << 13;
pub const BAN: u64 = 1 << 14;
pub const LONG: u64 = 1 << 15;
pub const PERMANENT: u64 = 1 << 16;
pub const LIFT_OWN: u64 = 1 << 17;
pub const LIFT_LOWER: u64 = 1 << 18;
pub const AUDIT: u64 = 1 << 19;
pub const AUTHORITY: u64 = 1 << 20;
pub const NO_CHAT: u64 = 1 << 21;
pub const NO_MIC: u64 = 1 << 22;
pub const LIMITS: u64 = NO_CHAT | NO_MIC;
pub const MODERATOR: u64 = WARN
    | HIDE
    | CHAT
    | FILES
    | REACT
    | MUTE
    | DROP_CALL
    | STOP
    | BLOCK_SHARE
    | KICK
    | BAN
    | LIFT_OWN;
pub const RECOMMEND:u64=1<<23;
pub const ADMIN: u64 = MODERATOR | LONG | LIFT_LOWER;
pub const PRIVILEGES: u64 = ADMIN | RECOMMEND | PERMANENT | AUDIT | AUTHORITY;
pub const DAY: u64 = 86_400_000;
pub const FLAGS: &[(u64, &str)] = &[
    (RECOMMEND,"Zobrazovat žádosti a doporučovat přijetí"),
    (WARN, "Udělit varování"),
    (HIDE, "Skrýt zprávu v místnosti"),
    (CHAT, "Omezit chat"),
    (FILES, "Omezit soubory a obrázky"),
    (REACT, "Omezit reakce"),
    (MUTE, "Ztlumit mikrofon v místnosti"),
    (DROP_CALL, "Odpojit z hovoru"),
    (STOP, "Zastavit sdílení"),
    (BLOCK_SHARE, "Zakázat sdílení"),
    (KICK, "Vykázat člena"),
    (BAN, "Dočasně zakázat vstup"),
    (LONG, "Prodloužit časový limit na 30 dní"),
    (PERMANENT, "Trvalý zákaz vstupu"),
    (LIFT_OWN, "Rušit vlastní zásahy"),
    (LIFT_LOWER, "Rušit zásahy nižších rolí"),
    (AUDIT, "Zobrazit úplnou historii zásahů"),
    (AUTHORITY, "Potvrzovat vstup v přísném režimu"),
];
// Keep headroom for independent replicas filling the last slots offline.
// Each signed batch fits 8 records. A complete journal uses at most 32 batches.
const LOCAL_LIMIT: usize = 96;
pub(crate) const MAX: usize = 128;
const DOMAIN: &[u8] = b"BitWave/moderation/1";
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Warn,
    Hide(Hash),
    Chat,
    Files,
    Reactions,
    Silence,
    Mute,
    Disconnect,
    Stop,
    Share,
    Kick,
    Ban,
    Lift(Hash),
}
impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Warn => "Udělit varování",
            Self::Hide(_) => "Skrýt zprávu v místnosti",
            Self::Chat => "Zakázat psaní",
            Self::Files => "Zakázat soubory a obrázky",
            Self::Reactions => "Zakázat reakce",
            Self::Silence => "Omezit veškerou komunikaci",
            Self::Mute => "Ztlumit mikrofon v místnosti",
            Self::Disconnect => "Odpojit z hovoru",
            Self::Stop => "Zastavit sdílení",
            Self::Share => "Zakázat sdílení",
            Self::Kick => "Vykázat z místnosti",
            Self::Ban => "Zakázat vstup",
            Self::Lift(_) => "Zrušit omezení",
        }
    }
    pub fn flag(self) -> u64 {
        match self {
            Self::Warn => WARN,
            Self::Hide(_) => HIDE,
            Self::Chat => CHAT,
            Self::Files => FILES,
            Self::Reactions => REACT,
            Self::Silence => CHAT | FILES | REACT | MUTE | BLOCK_SHARE,
            Self::Mute => MUTE,
            Self::Disconnect => DROP_CALL,
            Self::Stop => STOP,
            Self::Share => BLOCK_SHARE,
            Self::Kick => KICK,
            Self::Ban => BAN,
            Self::Lift(_) => 0,
        }
    }
    pub fn timed(self) -> bool {
        matches!(
            self,
            Self::Chat
                | Self::Files
                | Self::Reactions
                | Self::Silence
                | Self::Mute
                | Self::Share
                | Self::Ban
        )
    }
    pub fn once(self) -> bool {
        matches!(
            self,
            Self::Disconnect | Self::Kick | Self::Stop | Self::Warn
        )
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Options {
    pub strict: bool,
    pub days: u16,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            strict: false,
            days: 30,
        }
    }
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub id: Hash,
    pub actor: Hash,
    pub target: Hash,
    pub action: Action,
    pub at: u64,
    pub until: u64,
    pub(in crate::net) rank: u8,
}
impl Order {
    pub fn live(&self, now: u64) -> bool {
        self.until == 0 || self.until > now
    }
}
#[derive(Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub options: Options,
    pub carry: Vec<Order>,
}
impl Checkpoint {
    pub(super) fn valid(&self) -> bool {
        let mut ids = BTreeSet::new();
        (1..=365).contains(&self.options.days)
            && self.carry.len() <= MAX
            && self.carry.iter().all(|o| {
                !o.action.once()
                    && !matches!(o.action, Action::Lift(_))
                    && ids.insert(o.id)
                    && o.actor != o.target
                    && (o.until == 0 || o.at < o.until)
            })
    }
}
pub struct Command {
    pub scope: Hash,
    pub policy: Hash,
    pub target: Hash,
    pub action: Action,
    pub duration: u64,
    pub reason: String,
    pub note: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Signed {
    scope: Hash,
    policy: Hash,
    fp: Hash,
    nonce: Hash,
    pub order: Order,
    signature: Vec<u8>,
}
pub(crate) fn valid_reason(s: &str) -> bool {
    plain(s, 180)
}
impl Signed {
    pub(crate) fn for_policy(&self, b: &Board) -> bool {
        self.scope == b.scope && self.policy == b.id(Slot::Policy)
    }
    fn identifier(&self) -> Result<Hash> {
        let o = &self.order;
        Ok(digest(&postcard::to_allocvec(&(
            DOMAIN,
            self.scope,
            self.policy,
            self.nonce,
            o.actor,
            o.target,
            o.action,
            o.at,
            o.until,
            o.rank,
        ))?))
    }
    fn bytes(&self) -> Result<Vec<u8>> {
        Ok(postcard::to_allocvec(&(
            DOMAIN,
            self.scope,
            self.policy,
            self.fp,
            &self.order,
        ))?)
    }
}
#[derive(Clone, Default)]
pub(super) struct Ledger {
    pub(super) orders: BTreeMap<Hash, Arc<Signed>>,
    revoked: BTreeSet<Hash>,
}
impl Ledger {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}
impl Board {
    pub fn policy(&self) -> Option<&Policy> {
        match self.get(Slot::Policy) {
            Some(Value::Policy(p)) => Some(p),
            _ => None,
        }
    }
    fn managed(&self) -> Option<&Checkpoint> {
        match &self.rows.get(&Slot::Policy)?.body.value {
            Value::Managed(_, c) => Some(c),
            _ => None,
        }
    }
    pub fn options(&self) -> Options {
        self.managed().map(|m| m.options).unwrap_or_default()
    }
    fn carried(&self) -> &[Order] {
        self.managed().map_or(&[], |c| c.carry.as_slice())
    }
    fn rank(&self, key: Hash) -> u8 {
        if self.owner() == Some(key) {
            return 0;
        }
        self.policy()
            .map_or(u8::MAX, |p| 1 + *p.members.get(&key).unwrap_or(&p.default))
    }
    pub fn privileges(&self, key: Hash) -> u64 {
        if self.owner() == Some(key) {
            return PRIVILEGES;
        }
        self.policy()
            .filter(|p| p.members.contains_key(&key))
            .map_or(0, |p| p.role(&key).map_or(0, |r| r.rights & PRIVILEGES))
    }
    pub fn authority(&self, key: Hash) -> bool {
        self.privileges(key) & AUTHORITY != 0
    }
    fn outranks(&self, actor: Hash, target: Hash) -> bool {
        if actor == target || self.owner() == Some(target) {
            return false;
        }
        if self.owner() == Some(actor) {
            return true;
        }
        let Some(p) = self.policy() else { return false };
        p.members
            .get(&actor)
            .is_some_and(|rank| *rank < *p.members.get(&target).unwrap_or(&p.default))
    }
    pub fn max_duration(&self, actor: Hash) -> u64 {
        if self.owner() == Some(actor) {
            3650 * DAY
        } else if self.privileges(actor) & LONG != 0 {
            30 * DAY
        } else {
            DAY
        }
    }
    pub fn permanent(&self, actor: Hash, action: Action) -> bool {
        if self.guarded && action==Action::Ban {return false;}
        self.owner() == Some(actor)
            || (action == Action::Ban && self.privileges(actor) & PERMANENT != 0)
    }
    pub fn allows_action(&self, actor: Hash, target: Hash, action: Action) -> bool {
        if !self.outranks(actor, target) {
            return false;
        }
        let flags = self.privileges(actor);
        if let Action::Lift(id) = action {
            if self.inherited.orders.contains_key(&id){return false;}
            let Some(original) = self.order(id) else {
                return false;
            };
            return original.target == target
                && !matches!(original.action, Action::Lift(_))
                && !original.action.once()
                && (self.owner() == Some(actor)
                    || (actor == original.actor && flags & LIFT_OWN != 0)
                    || (flags & LIFT_LOWER != 0
                        && self.rank(actor) < original.rank
                        && self.outranks(actor, original.actor)));
        }
        flags & action.flag() == action.flag()
    }
    pub fn order(&self, id: Hash) -> Option<&Order> {
        self.ledger
            .orders
            .get(&id)
            .map(|s| &s.order)
            .or_else(|| self.carried().iter().find(|o| o.id == id))
            .or_else(||self.inherited.orders.get(&id).map(|(_,o)|o))
    }
    pub fn inherited_epoch(&self,id:Hash)->Option<u64>{self.inherited.orders.get(&id).map(|v|v.0)}
    pub fn revoked_epoch(&self,id:Hash)->Option<u64>{self.inherited.revoked.get(&id).map(|v|v.0)}
    pub fn active(&self, now: u64) -> impl Iterator<Item = &Order> {
        self.local_active(now).chain(self.inherited.orders.values().map(|(_,o)|o))
    }
    fn local_active(&self,now:u64)->impl Iterator<Item=&Order>{
        self.carried()
            .iter()
            .chain(self.ledger.orders.values().map(|s| &s.order))
            .filter(move |o| {
                !matches!(o.action, Action::Lift(_))
                    && o.live(now)
                    && !self.ledger.revoked.contains(&o.id)
            })
    }
    pub fn blocked(&self, key: Hash, flags: u64) -> bool {
        if self.inherited.revoked.contains_key(&key)||self.inherited.orders.values().any(|(_,o)|o.target==key&&o.action.flag()&(flags|BAN)!=0){return true;}
        if self.owner() == Some(key) {
            return false;
        }
        let role = self.rights(&key);
        if (flags & CHAT != 0 && role & NO_CHAT != 0) || (flags & MUTE != 0 && role & NO_MIC != 0) {
            return true;
        }
        self.active(archive::now())
            .any(|o| o.target == key && o.action.flag() & (flags | BAN) != 0)
    }
    pub fn hidden(&self, key: Hash, id: Hash) -> bool {
        self.active(archive::now())
            .any(|o| o.target == key && o.action == Action::Hide(id))
    }
    pub fn remaining_orders(&self) -> usize {
        LOCAL_LIMIT.saturating_sub(
            self.ledger
                .orders
                .values()
                .filter(|s| !matches!(s.order.action, Action::Lift(_)))
                .count(),
        )
    }
    pub fn moderation_version(&self) -> Hash {
        let mut bytes = self.id(Slot::Policy).to_vec();
        if !self.inherited.orders.is_empty() || !self.inherited.revoked.is_empty(){ bytes.extend(self.inherited.id()); }
        for id in self.ledger.orders.keys() {
            bytes.extend(id);
        }
        digest(&bytes)
    }
    pub(super) fn checkpoint(&self, policy: Policy, options: Option<Options>) -> Result<Value> {
        let carry: Vec<_> = self
            .local_active(archive::now())
            .filter(|o| !o.action.once())
            .cloned()
            .collect();
        ensure!(
            carry.len() <= MAX,
            "Před zveřejněním zruš přebytečná omezení nad limit 128."
        );
        Ok(Value::Managed(
            policy,
            Checkpoint {
                options: options.unwrap_or_else(|| self.options()),
                carry,
            },
        ))
    }
    pub(crate) fn signed_orders(&self) -> impl Iterator<Item = &Arc<Signed>> {
        let list = self.ledger.orders.values();
        list.clone()
            .filter(|s| !matches!(s.order.action, Action::Lift(_)))
            .chain(list.filter(|s| matches!(s.order.action, Action::Lift(_))))
    }
    pub(super) fn append_orders(&self, bytes: &mut Vec<u8>) -> Result<()> {
        if !self.ledger.orders.is_empty() {
            bytes.extend(postcard::to_allocvec(
                &self.signed_orders().map(Arc::as_ref).collect::<Vec<_>>(),
            )?);
        }
        ensure!(
            bytes.len() < 3 * 1024 * 1024 - 4096,
            "Plný protokol moderování. Zveřejni nový stav rolí."
        );
        Ok(())
    }
    pub(super) fn restore_orders(&mut self, bytes: &[u8]) -> Result<()> {
        let (orders, tail) = postcard::take_from_bytes::<Vec<Signed>>(bytes)?;
        ensure!(tail.is_empty() && !orders.is_empty() && orders.len() <= MAX * 2);
        for order in orders {
            ensure!(self.apply_order(Arc::new(order), false)?);
        }
        Ok(())
    }
    fn apply_order(&mut self, s: Arc<Signed>, online: bool) -> Result<bool> {
        let o = &s.order;
        ensure!(
            s.scope == self.scope && s.policy == self.id(Slot::Policy) && self.owner().is_some(),
            "Pravidla místnosti se změnila."
        );
        ensure!(o.id == s.identifier()? && o.rank == self.rank(o.actor));
        if self.order(o.id).is_some() {
            return Ok(false);
        }
        ensure!(
            self.allows_action(o.actor, o.target, o.action),
            "Chybí oprávnění k zásahu."
        );
        ensure!(
            !online || o.at <= archive::now() + 30_000,
            "Zkontroluj čas v počítači."
        );
        let duration = o.until.checked_sub(o.at);
        if o.action.timed() {
            ensure!(
                (o.until == 0 && self.permanent(o.actor, o.action))
                    || duration.is_some_and(|d| d >= 60_000 && d <= self.max_duration(o.actor)),
                "Nepovolená délka omezení."
            );
        } else if o.action.once() {
            ensure!(duration == Some(10_000));
        } else {
            ensure!(o.until == 0);
        }
        let lift = matches!(o.action, Action::Lift(_));
        ensure!(
            self.ledger
                .orders
                .values()
                .filter(|r| matches!(r.order.action, Action::Lift(_)) == lift)
                .count()
                < MAX,
            "Plný protokol. Vlastník musí znovu zveřejnit pravidla."
        );
        self.verify_control(EndpointId::from_bytes(&o.actor)?, &s.bytes()?,&s.signature,s.fp)?;
        if let Action::Lift(subject) = o.action {
            self.ledger.revoked.insert(subject);
        }
        self.ledger.orders.insert(o.id, s);
        Ok(true)
    }
}
impl Store {
    pub(crate) fn issue_order(&mut self, s: &hybrid::Signer, cmd: &Command) -> Result<Arc<Signed>> {
        self.issue_order_at(s, cmd, archive::now())
    }
    pub(in crate::net) fn issue_order_at(&mut self, s: &hybrid::Signer, cmd: &Command, at: u64) -> Result<Arc<Signed>> {
        ensure!(
            cmd.policy == self.view.id(Slot::Policy) && cmd.scope == self.view.scope,
            "Místnost nebo oprávnění se změnily."
        );
        ensure!(
            plain(&cmd.reason, 180) && plain(&cmd.note, 300),
            "Neplatná poznámka."
        );
        ensure!(
            matches!(cmd.action, Action::Lift(_)) || self.view.remaining_orders() > 0,
            "Vlastník musí znovu zveřejnit pravidla v nastavení moderování."
        );
        let until = if cmd.action.once() {
            at + 10_000
        } else if cmd.duration == 0 {
            0
        } else {
            at.checked_add(cmd.duration).context("Délka omezení")?
        };
        let actor = *s.public().as_bytes();
        if let Action::Lift(id) = cmd.action {
            ensure!(
                self.view.active(at).any(|o| o.id == id),
                "Omezení již není aktivní."
            );
        }
        let order = Order {
            id: ZERO,
            actor,
            target: cmd.target,
            action: cmd.action,
            at,
            until,
            rank: self.view.rank(actor),
        };
        let mut signed = Signed {
            scope: self.view.scope,
            policy: cmd.policy,
            fp: s.fingerprint(),
            nonce: rand::random(),
            order,
            signature: vec![],
        };
        signed.order.id = signed.identifier()?;
        signed.signature = self.view.sign_control(s,&signed.bytes()?,self.issuer.as_ref())?;
        let signed = Arc::new(signed);
        let mut view = self.view.clone();
        ensure!(view.apply_order(signed.clone(), true)?);
        // Only constrain new local actions. A valid replica can deliver a
        // replacement before the lift, or two partitions can fill the last
        // slot concurrently. Remote state stays bounded by the signed log.
        if !cmd.action.once() && !matches!(cmd.action, Action::Lift(_)) {
            ensure!(
                view.local_active(at).filter(|o| !o.action.once()).count() <= LOCAL_LIMIT,
                "Příliš mnoho aktivních omezení."
            );
        }
        view.audit.push(Audit {
            order: signed.order.clone(),
            reason: cmd.reason.clone(),
            note: cmd.note.clone(),
        });
        self.ratify(&view)?;
        self.commit(view)?;
        Ok(signed)
    }
    pub(crate) fn expire_audit(&mut self) {
        let cutoff = archive::now().saturating_sub(self.view.options().days as u64 * DAY);
        if self.view.audit.first().is_some_and(|a| a.order.at < cutoff) {
            self.view.refresh_audit();
            if let Some(path) = &self.file {
                self.view.journal_failed = self.view.save_journal(path).is_err();
            }
            self.dirty = true;
        }
    }
    pub(crate) fn receive_orders(&mut self, orders: Vec<Signed>) -> Result<Vec<Arc<Signed>>> {
        if self.council.is_some(){return Ok(vec![])}
        let mut view = self.view.clone();
        let mut added = vec![];
        for s in orders {
            let s = Arc::new(s);
            if view.apply_order(s.clone(), true)? {
                added.push(s);
            }
        }
        if !added.is_empty() {
            if self.commit(view.clone()).is_err() {
                self.retry.get_or_insert_with(std::time::Instant::now);
                self.view = view;
                self.dirty = true;
            }
        }
        Ok(added)
    }
}

// This file never travels with settings, exports or restore packs. Signed
// public state also lets us reconcile an older restored room on this device.
#[derive(Clone, Serialize, Deserialize)]
pub struct Audit {
    pub order: Order,
    pub reason: String,
    pub note: String,
}
#[derive(Serialize, Deserialize)]
struct Journal {
    scope: Hash,
    public: Vec<u8>,
    local: Option<Hash>,
    audit: Vec<Audit>,
}
impl Board {
    pub(super) fn refresh_audit(&mut self) {
        let Some(me) = self.local_key else { return };
        let flags = self.privileges(me);
        let full = flags & AUDIT != 0;
        let cutoff = archive::now().saturating_sub(self.options().days as u64 * DAY);
        let visible = |o: &Order| o.at >= cutoff && (full || (flags != 0 && o.actor == me));
        self.audit.retain(|a| visible(&a.order));
        let mut seen: BTreeSet<_> = self.audit.iter().map(|a| a.order.id).collect();
        let new = self
            .carried()
            .iter()
            .chain(self.ledger.orders.values().map(|s| &s.order))
            .filter(|o| visible(o) && seen.insert(o.id))
            .cloned()
            .collect::<Vec<_>>();
        self.audit.extend(new.into_iter().map(|order| Audit {
            order,
            reason: String::new(),
            note: String::new(),
        }));
        self.audit.sort_by_key(|a| (a.order.at, a.order.id));
        self.audit.drain(..self.audit.len().saturating_sub(512));
    }
    pub(super) fn save_journal(&self, path: &std::path::Path) -> Result<()> {
        let Some(policy) = self.rows.get(&Slot::Policy) else {
            return Ok(());
        };
        let mut public = postcard::to_allocvec(&vec![policy.as_ref()])?;
        self.append_orders(&mut public)?;
        let journal = Journal {
            scope: self.scope,
            public,
            local: self.local_key,
            audit: self.audit.clone(),
        };
        let bytes = zeroize::Zeroizing::new(postcard::to_allocvec(&journal)?);
        durable::atomic(
            &path.with_extension("moderation"),
            &history::protect(&bytes, true)?,
        )?;
        Ok(())
    }
    pub(super) fn merge_journal(&mut self, t: &Ticket, path: &std::path::Path) -> Result<()> {
        let path = path.with_extension("moderation");
        if !path.try_exists()? {
            return Ok(());
        }
        ensure!(path.metadata()?.len() < 4 * 1024 * 1024);
        let bytes = zeroize::Zeroizing::new(history::protect(&std::fs::read(path)?, false)?);
        let j: Journal = postcard::from_bytes(&bytes)?;
        ensure!(j.scope == self.scope && j.audit.len() <= 512);
        let prev = validate(t, &j.public)?;
        if let Some(policy) = prev.rows.get(&Slot::Policy) {
            self.take(t, policy.clone())?;
            if self.id(Slot::Policy) == prev.id(Slot::Policy) {
                for s in prev.signed_orders() {
                    self.apply_order(s.clone(), false)?;
                }
            }
        }
        if j.local == self.local_key {
            self.audit = j.audit;
        }
        Ok(())
    }
}
