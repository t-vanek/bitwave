//! Optional transport hints. The canonical ticket, archive scope, room tag
//! and all saved invitations remain independent of relay churn.
use super::*;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use volunteer::Catalog;

const MARKER: &[u8; 4] = b"BW46";
const VALID: u64 = 7 * 24 * 60 * 60;
const MAX_ROOMS: usize = 64;
static CACHE_LOCK: Mutex<()> = Mutex::new(());
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn fresh(at: u64, time: u64) -> bool {
    at <= time.saturating_add(300) && time.saturating_sub(at) <= VALID
}

#[derive(Clone, Default)]
pub(super) struct Active(Arc<Mutex<Catalog>>);
impl Active {
    pub fn get(&self) -> Catalog {
        *self.0.lock().unwrap()
    }
    pub fn set(&self, group: Catalog) {
        *self.0.lock().unwrap() = group;
    }
}

pub(super) fn extend(ticket: &Ticket, group: Catalog) -> Result<String> {
    ensure!(ticket.direct());
    group.validate()?;
    let mut bytes = ticket.share_bytes()?;
    bytes.extend(MARKER);
    bytes.extend(now().to_be_bytes());
    bytes.extend(postcard::to_allocvec(&group)?);
    let mac = continuity::tag(&ticket.0, &bytes);
    bytes.extend(mac);
    Ok(format!("{}{}", ticket.share_prefix(), B64.encode(bytes)))
}

pub(super) fn decode(bytes: &[u8]) -> Result<(Ticket, Catalog)> {
    let (ticket, extra) = postcard::take_from_bytes::<Ticket>(bytes)?;
    let catalog = hints(&ticket, bytes, extra)?;
    Ok((ticket, catalog))
}
pub(super) fn hints(ticket: &Ticket, bytes: &[u8], extra: &[u8]) -> Result<Catalog> {
    if extra.is_empty() {
        return Ok(Catalog::default());
    }
    ensure!(
        ticket.direct() && extra.starts_with(MARKER) && (45..=256).contains(&extra.len()),
        "Neznámé rozšíření pozvánky."
    );
    // Authenticate hints with the room key. Endpoints remain untrusted.
    let (body, mac) = bytes.split_at(bytes.len() - 32);
    continuity::verify(&ticket.0, body, mac)?;
    let timestamp = u64::from_be_bytes(extra[4..12].try_into()?);
    let (group, rest) = postcard::take_from_bytes::<Catalog>(&extra[12..extra.len() - 32])?;
    ensure!(rest.is_empty());
    group.validate()?;
    Ok(if fresh(timestamp, now()) {
        group
    } else {
        Catalog::default()
    })
}

#[derive(Serialize, Deserialize)]
struct Entry {
    tag: nearby::Tag,
    at: u64,
    group: Catalog,
}

fn path() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("OzvenaP2P")
            .join("tcp-relays.dpapi"),
    )
}
fn read(path: &Path) -> Result<Vec<Entry>> {
    if !path.try_exists()? {
        return Ok(vec![]);
    }
    ensure!(std::fs::metadata(path)?.len() <= 64 * 1024);
    let bytes = history::protect(&std::fs::read(path)?, false)?;
    let mut rows: Vec<Entry> = postcard::from_bytes(&bytes)?;
    ensure!(rows.len() <= MAX_ROOMS);
    let time = now();
    rows.retain(|e| fresh(e.at, time) && e.group.validate().is_ok());
    Ok(rows)
}
fn update(path: &Path, tag: nearby::Tag, group: Option<Catalog>) -> Result<()> {
    let _guard = CACHE_LOCK.lock().unwrap();
    write_cache(path, tag, group)
}
fn write_cache(path: &Path, tag: nearby::Tag, group: Option<Catalog>) -> Result<()> {
    let mut rows = read(path).unwrap_or_default();
    rows.retain(|e| e.tag != tag);
    if let Some(group) = group {
        group.validate()?;
        rows.insert(
            0,
            Entry {
                tag,
                at: now(),
                group,
            },
        );
    }
    rows.truncate(MAX_ROOMS);
    durable::atomic(
        path,
        &history::protect(&postcard::to_allocvec(&rows)?, true)?,
    )
}

pub(super) fn forget(tag: nearby::Tag) -> Result<()> {
    if let Some(path) = path()
        && path.try_exists()?
    {
        update(&path, tag, None)?
    }
    Ok(())
}

#[derive(Clone, Default)]
pub(super) struct Seeds {
    pub initial: Catalog,
    pub active: Active,
    pub(super) cache: Option<(PathBuf, nearby::Tag)>,
}
impl Seeds {
    pub fn prepare(&mut self, ticket: &Ticket, creating: bool, remember: bool) {
        if !remember {
            return;
        }
        let Some(path) = path() else { return };
        self.prepare_from(path, nearby::tag(ticket), creating);
    }
    fn prepare_from(&mut self, path: PathBuf, tag: nearby::Tag, creating: bool) {
        let rows = read(&path).unwrap_or_default();
        let saved = if creating {
            rows.first()
        } else {
            rows.iter().find(|r| r.tag == tag)
        };
        if let Some(entry) = saved {
            for n in entry.group.0.iter().flatten() {
                if self.initial.0.iter().flatten().any(|e| e.addr == n.addr) {
                    continue;
                }
                if let Some(slot) = self.initial.0.iter_mut().find(|s| s.is_none()) {
                    *slot = Some(*n);
                }
            }
        }
        self.cache = Some((path, tag));
    }
    pub fn remember(&self, group: Catalog) {
        self.active.set(group);
        if let Some((path, tag)) = self.cache.clone()
            && group.validate().is_ok()
        {
            let active = self.active.clone();
            tokio::task::spawn_blocking(move || {
                let _guard = CACHE_LOCK.lock().unwrap();
                if active.get() == group {
                    let _ = write_cache(&path, tag, Some(group));
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Catalog {
        Catalog([
            Some(volunteer::Node {
                addr: "1.2.3.4:42541".parse().unwrap(),
                pin: [9; 32],
            }),
            None,
            None,
        ])
    }
    #[test]
    fn invite_hints_are_optional_and_keep_archive_scope() -> Result<()> {
        for route in [Route::Dht, Route::Live] {
            let ticket = Ticket(rand::random(), route);
            let canonical = ticket.code()?;
            let code = extend(&ticket, sample())?;
            let (decoded, hints) = parse_invite(&code)?;
            ensure!(decoded.code()? == canonical && hints == sample());
            ensure!(archive::scope(&decoded) == archive::scope(&ticket));
            ensure!(nearby::room_tag(&code) == nearby::room_tag(&canonical));
            ensure!(parse_invite(&canonical)?.1 == Catalog::default());
            let mut raw = B64.decode(&code[4..])?;
            raw[0] ^= 1;
            ensure!(decode(&raw).is_err());
            raw[0] ^= 1;
            let position = postcard::to_allocvec(&ticket)?.len() + 4;
            raw[position..position + 8].fill(0);
            let end = raw.len() - 32;
            let mac = continuity::tag(&ticket.0, &raw[..end]);
            raw[end..].copy_from_slice(&mac);
            let (old, empty) = decode(&raw)?;
            ensure!(empty == Catalog::default() && old.code()? == canonical);
        }
        ensure!(extend(&Ticket(rand::random(), Route::Legacy), sample()).is_err());
        Ok(())
    }
    #[test]
    fn cached_contact_is_scoped_and_fresh_invitation_wins() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("relay.dpapi");
        update(&path, [1; 16], Some(sample()))?;
        for (tag, creating, expected) in [
            ([1; 16], false, true),
            ([2; 16], false, false),
            ([2; 16], true, true),
        ] {
            let mut seeds = Seeds::default();
            seeds.prepare_from(path.clone(), tag, creating);
            ensure!(seeds.initial.validate().is_ok() == expected);
        }
        let mut current = sample();
        current.0[0].as_mut().unwrap().pin = [7; 32];
        let mut seeds = Seeds {
            initial: current,
            ..Default::default()
        };
        seeds.prepare_from(path, [1; 16], false);
        ensure!(seeds.initial == current);
        Ok(())
    }
    #[test]
    fn protected_contacts_survive_reopen_and_forget() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("relay.dpapi");
        update(&path, [1; 16], Some(sample()))?;
        update(&path, [2; 16], Some(sample()))?;
        let rows = read(&path)?;
        ensure!(rows.len() == 2 && rows[0].group == sample());
        ensure!(!std::fs::read(&path)?.windows(32).any(|s| s == [9; 32]));
        update(&path, [1; 16], None)?;
        ensure!(read(&path)?.len() == 1);
        ensure!(fresh(30, VALID + 30) && !fresh(29, VALID + 30));
        Ok(())
    }
}
