//! Voluntary ranking data. No message, prefix, contact name or room key
//! enters the counters. Global and per-room shortcuts are explicit opt-ins.
use super::*;
use crate::{net::durable, vault};
use anyhow::{Context as _, Result, ensure};
use std::{collections::BTreeMap, fs, path::Path};
use zeroize::Zeroizing;
const FILE: &str = "compose.dpapi";
const MAGIC: &[u8] = b"BitWave/compose/1\0";
const V2: &[u8] = b"BitWave/compose/2\0";
const MAX: usize = 2048;
const BYTES: usize = 768 * 1024;
type Key = [u8; 16];

#[derive(Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Legacy {
    counts: BTreeMap<Key, i8>,
    shortcuts: BTreeMap<String, String>,
}
type Shortcuts = BTreeMap<String, String>;
const V3: &[u8] = b"BitWave/compose/3\0";
#[derive(serde::Serialize, serde::Deserialize)]
struct OldRooms {
    rooms: BTreeMap<Key, Shortcuts>,
    counts: BTreeMap<Key, i8>,
    shortcuts: Shortcuts,
}
#[derive(Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Stat {
    day: u32,
    chosen: u16,
    skipped: u16,
}
fn day() -> u32 {
    (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86400) as u32
}
impl Data {
    fn clean(&mut self, now: u32) {
        self.stats.retain(|id, v| {
            let keep = now.saturating_sub(v.day) < 90;
            if !keep {
                self.counts.remove(id);
            }
            keep
        });
        for k in self.counts.keys() {
            self.stats.entry(*k).or_insert_with(|| Stat {
                day: now,
                ..Default::default()
            });
        }
    }
}

#[derive(Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Data {
    dictionary: BTreeMap<Key, BTreeSet<String>>,
    favorites: BTreeSet<String>,
    stats: BTreeMap<Key, Stat>,
    rooms: BTreeMap<Key, Shortcuts>,
    counts: BTreeMap<Key, i8>,
    shortcuts: BTreeMap<String, String>,
}
#[derive(Default)]
pub(super) struct Preferences {
    data: Arc<Data>,
    writer: Option<Writer>,
    editing: Option<Key>,
    entry: String,
    lookup: String,
    loaded: bool,
    failed: bool,
    error: Option<&'static str>,
    pub(super) revision: u64,
    short: String,
    full: String,
}
#[derive(Default, Clone)]
pub(super) struct Ranking {
    pub(super) activity: Activity,
    scope: Option<Key>,
    room: Option<Key>,
    data: Arc<Data>,
}
fn key(parts: &[&[u8]]) -> Key {
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    ctx.update(b"BitWave/compose/preference/v1");
    for part in parts {
        ctx.update(part);
    }
    ctx.finish().as_ref()[..16].try_into().unwrap()
}
fn valid(short: &str, full: &str) -> bool {
    (2..=16).contains(&short.chars().count())
        && short.chars().all(char::is_alphabetic)
        && normalized(short) == short
        && full.chars().count() <= 96
        && !full.is_empty()
        && full.trim() == full
        && full
            .chars()
            .all(|c| c.is_alphabetic() || " ,.!?–-".contains(c))
}
fn read(path: &Path) -> Result<Data> {
    if !path.try_exists()? {
        return Ok(Data::default());
    }
    ensure!(path.metadata()?.len() <= BYTES as u64);
    let bytes = Zeroizing::new(vault::protect(&fs::read(path)?, false)?);
    let data: Data = if let Some(v) = bytes.strip_prefix(V3) {
        postcard::from_bytes(v)?
    } else if let Some(v) = bytes.strip_prefix(V2) {
        let old: OldRooms = postcard::from_bytes(v)?;
        Data {
            rooms: old.rooms,
            counts: old.counts,
            shortcuts: old.shortcuts,
            ..Default::default()
        }
    } else {
        let old: Legacy =
            postcard::from_bytes(bytes.strip_prefix(MAGIC).context("Osobní návrhy")?)?;
        Data {
            counts: old.counts,
            shortcuts: old.shortcuts,
            ..Default::default()
        }
    };
    ensure!(
        data.counts.len() <= MAX
            && data.stats.len() <= MAX
            && data.stats.keys().all(|k| data.counts.contains_key(k))
            && data.favorites.len() <= 128
            && data.favorites.iter().all(|s| valid("zz", s))
            && data.dictionary.values().map(BTreeSet::len).sum::<usize>() <= 512
            && data.dictionary.values().all(|ws| !ws.is_empty()
                && ws.iter().all(|w| !w.is_empty()
                    && w.chars().count() <= 64
                    && w.chars().all(char::is_alphabetic)))
            && data.counts.values().all(|v| (-8..=8).contains(v))
            && data.rooms.len() <= 512
            && data.rooms.values().map(BTreeMap::len).sum::<usize>() <= 512
            && data.rooms.values().all(|list| !list.is_empty()
                && list.len() <= 64
                && list.iter().all(|(s, f)| valid(s, f)))
            && data.shortcuts.len() <= 64
            && data.shortcuts.iter().all(|(s, f)| valid(s, f))
    );
    Ok(data)
}
fn save(path: &Path, old: &Data, next: &Data) -> Result<()> {
    ensure!(read(path)? == *old, "Předvolby se změnily.");
    let mut plain = Zeroizing::new(V3.to_vec());
    plain.extend_from_slice(&Zeroizing::new(postcard::to_allocvec(next)?));
    let bytes = vault::protect(&plain, true)?;
    ensure!(bytes.len() <= BYTES);
    durable::atomic(path, &bytes)
}
// A single replaceable snapshot bounds queued memory. A new snapshot can
// arrive while writing. Never hold the slot lock during DPAPI, disk IO or join.
#[derive(Default)]
struct Slot {
    next: Option<Arc<Data>>,
    closing: bool,
    writing: bool,
    failed: bool,
}
struct Writer {
    shared: Arc<(std::sync::Mutex<Slot>, std::sync::Condvar)>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Writer {
    fn start(path: std::path::PathBuf, mut saved: Arc<Data>) -> Result<Self> {
        let shared = Arc::new((
            std::sync::Mutex::new(Slot::default()),
            std::sync::Condvar::new(),
        ));
        let state = shared.clone();
        let worker = std::thread::Builder::new()
            .name("bitwave-compose-write".into())
            .spawn(move || {
                let (mutex, wake) = &*state;
                loop {
                    let next = {
                        let mut slot = mutex.lock().unwrap_or_else(|e| e.into_inner());
                        while slot.next.is_none() && !slot.closing {
                            slot = wake.wait(slot).unwrap_or_else(|e| e.into_inner());
                        }
                        let Some(next) = slot.next.take() else { break };
                        slot.writing = true;
                        next
                    };
                    let result = save(&path, &saved, &next);
                    if result.is_ok() {
                        saved = next
                    }
                    let mut slot = mutex.lock().unwrap_or_else(|e| e.into_inner());
                    slot.failed = result.is_err();
                    slot.writing = false;
                    wake.notify_all();
                }
            })?;
        Ok(Self {
            shared,
            worker: Some(worker),
        })
    }
    fn enqueue(&self, next: Arc<Data>) {
        let (mutex, wake) = &*self.shared;
        let mut slot = mutex.lock().unwrap_or_else(|e| e.into_inner());
        slot.next = Some(next);
        wake.notify_one();
    }
    fn status(&self) -> (bool, bool) {
        let slot = self.shared.0.lock().unwrap_or_else(|e| e.into_inner());
        (
            slot.writing || slot.next.is_some(),
            slot.failed || self.worker.as_ref().is_some_and(|t| t.is_finished()),
        )
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        let (mutex, wake) = &*self.shared;
        mutex.lock().unwrap_or_else(|e| e.into_inner()).closing = true;
        wake.notify_one();
        // Drain the final pending snapshot before the app locks the vault.
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
fn room_scope(id: [u8; 32]) -> Key {
    key(&[b"room", &id])
}
impl Preferences {
    pub(super) fn load(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        if cfg!(test) {
            return;
        }
        match vault::root().and_then(|root| read(&root.join(FILE))) {
            Ok(v) => {
                self.data = Arc::new(v);
                self.failed = false;
                self.error = None;
                let mut current = (*self.data).clone();
                current.clean(day());
                if *self.data != current {
                    self.replace(current);
                }
            }
            Err(_) => {
                self.failed = true;
                self.error = Some("Osobní návrhy nelze načíst. Původní soubor zůstal zachován.");
            }
        }
    }
    fn replace(&mut self, next: Data) -> bool {
        if self.failed {
            return false;
        }
        if !cfg!(test) && self.writer.is_none() {
            match vault::root().and_then(|root| Writer::start(root.join(FILE), self.data.clone())) {
                Ok(w) => self.writer = Some(w),
                Err(_) => {
                    self.error = Some("Ukládání nelze spustit. Zkontroluj přístup k profilu.");
                    return false;
                }
            }
        }
        self.revision = self.revision.wrapping_add(1);
        self.data = Arc::new(next);
        if let Some(writer) = &self.writer {
            writer.enqueue(self.data.clone())
        }
        self.error = None;
        true
    }
    pub(super) fn ranking(&self, opt: Options, room: Option<[u8; 32]>) -> Ranking {
        let scope = if !opt.smart || !opt.adapt || self.failed {
            None
        } else if opt.separate_rooms {
            room.map(room_scope)
        } else {
            Some(key(&[b"device"]))
        };
        Ranking {
            activity: Activity::default(),
            scope,
            room: room.map(room_scope),
            data: self.data.clone(),
        }
    }
    pub(super) fn feedback(&mut self, ranking: &Ranking, choice: &str, accepted: bool) {
        let Some(id) = ranking.id(choice) else { return };
        if !Arc::ptr_eq(&self.data, &ranking.data) {
            return;
        }
        let previous = self.data.counts.get(&id).copied().unwrap_or(0);
        let score = (previous + if accepted { 2 } else { -1 }).clamp(-8, 8);
        let now = day();
        let mut next = (*self.data).clone();
        if !next.counts.contains_key(&id)
            && next.counts.len() >= MAX
            && let Some(&victim) = next
                .counts
                .iter()
                .min_by_key(|(_, s)| s.unsigned_abs())
                .map(|(k, _)| k)
        {
            next.counts.remove(&victim);
            next.stats.remove(&victim);
        }
        {
            next.counts.insert(id, score);
            let stat = next.stats.entry(id).or_default();
            stat.day = now;
            let v = if accepted {
                &mut stat.chosen
            } else {
                &mut stat.skipped
            };
            *v = v.saturating_add(1);
        }
        self.replace(next);
    }
    fn set_shortcut(&mut self, scope: Option<Key>, short: String, text: Option<String>) -> bool {
        let mut next = (*self.data).clone();
        if text.is_some()
            && scope.is_some()
            && next.rooms.values().map(BTreeMap::len).sum::<usize>() >= 512
        {
            self.error = Some("Pro místnosti je už uloženo 512 zkratek.");
            return false;
        }
        let list = match scope {
            Some(id) => next.rooms.entry(id).or_default(),
            None => &mut next.shortcuts,
        };
        if let Some(text) = text {
            if !valid(&short, &text) {
                self.error = Some(
                    "Zkratka má 2 až 16 písmen. Do fráze napiš běžný text bez odkazů a čísel.",
                );
                return false;
            }
            if list.len() >= 64 || list.contains_key(&short) {
                self.error = Some("Zkratka už existuje nebo máš v této skupině 64 zkratek.");
                return false;
            }
            list.insert(short, text);
        } else {
            if list.remove(&short).is_none() {
                return false;
            }
            if list.is_empty()
                && let Some(id) = scope
            {
                next.rooms.remove(&id);
            }
        }
        self.replace(next)
    }
    fn shortcuts(&mut self, ui: &mut Ui, scope: Option<Key>) {
        if self.editing != scope {
            self.short.clear();
            self.full.clear();
            self.editing = scope;
        }
        ui.push_id(("compose-shortcuts", scope), |ui| {
            ui.add(
                TextEdit::singleline(&mut self.short)
                    .char_limit(16)
                    .hint_text("Zkratka, třeba zch"),
            );
            ui.add(
                TextEdit::singleline(&mut self.full)
                    .char_limit(96)
                    .hint_text("Za chvíli jsem zpátky."),
            );
            if ui.button("Přidat zkratku").clicked()
                && self.set_shortcut(
                    scope,
                    normalized(self.short.trim()),
                    Some(canonical(self.full.trim())),
                )
            {
                self.short.clear();
                self.full.clear();
            }
            let mut remove = None;
            let list = match scope {
                Some(id) => self.data.rooms.get(&id),
                None => Some(&self.data.shortcuts),
            };
            if let Some(list) = list {
                for (s, f) in list {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Odebrat").clicked() {
                            remove = Some(s.clone());
                        }
                        ui.label(format!("{s} → {f}"));
                    });
                }
            }
            if let Some(s) = remove {
                self.set_shortcut(scope, s, None);
            }
        });
    }
    fn status(&mut self, ui: &mut Ui) {
        if let Some(writer) = &self.writer {
            let (busy, failed) = writer.status();
            if busy {
                settings_ui::hint(ui, "Ukládám změny…");
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            } else if failed {
                ui.colored_label(
                    ROSE,
                    "Změny jsou zatím pouze v paměti. Původní soubor zůstal zachovaný.",
                );
                if ui.button("Zkusit uložit znovu").clicked() {
                    writer.enqueue(self.data.clone());
                    ui.ctx().request_repaint();
                }
            }
        }
        if let Some(error) = self.error {
            ui.colored_label(ROSE, error);
        }
    }
    pub(super) fn include_words(&self, room: Option<[u8; 32]>, words: &mut Arc<BTreeSet<String>>) {
        if let Some(local) = room.and_then(|id| self.data.dictionary.get(&room_scope(id))) {
            Arc::make_mut(words).extend(local.iter().cloned());
        }
    }
    fn forget(&mut self, scope: Key, s: &str) -> bool {
        let id = key(&[&scope, normalized(s.trim()).as_bytes()]);
        let mut next = (*self.data).clone();
        if next.counts.remove(&id).is_none() {
            return false;
        }
        next.stats.remove(&id);
        self.replace(next)
    }
    fn controls(&mut self, ui: &mut Ui, room: Option<Key>) {
        if self.editing != room {
            self.short.clear();
            self.full.clear();
            self.entry.clear();
            self.lookup.clear();
            self.editing = room;
        }
        let scope = room.unwrap_or_else(|| key(&[b"device"]));
        ui.push_id(("personal-controls",scope),|ui|{
            ui.collapsing(if room.is_some(){"Vlastní slovník této místnosti"}else{"Oblíbené fráze"},|ui|{
                settings_ui::hint(ui,if room.is_some(){"Slovo se zde nebude opravovat. Ostatní ho neuvidí."}else{"Napiš první tři písmena fráze a Tab doplní zbytek. Platí v chytrém režimu pro všechny chaty."});
                ui.add(TextEdit::singleline(&mut self.entry).char_limit(if room.is_some(){64}else{96}).hint_text(if room.is_some(){"Například BitWave"}else{"Třeba Už jsem na cestě."}));
                if ui.button("Přidat").clicked(){
                    let mut data=(*self.data).clone();
                    let ok=if let Some(id)=room{
                        let w=normalized(self.entry.trim());
                        !w.is_empty() && w.chars().count()<=64 && w.chars().all(char::is_alphabetic)
                            && data.dictionary.values().map(BTreeSet::len).sum::<usize>()<512
                            && data.dictionary.entry(id).or_default().insert(w)
                    }else{
                        let w=canonical(self.entry.trim());
                        valid("zz",&w)&&w.chars().count()>=4&&data.favorites.len()<128&&data.favorites.insert(w)
                    };
                    if !ok{self.error=Some("Zkontroluj zápis, duplicitu a limit 512 slov nebo 128 frází.");}
                    else if self.replace(data){self.entry.clear();}
                }
                let mut remove=None;
                let list=match room{Some(id)=>self.data.dictionary.get(&id),None=>Some(&self.data.favorites)};
                for word in list.into_iter().flatten(){
                    ui.horizontal_wrapped(|ui|{
                        if ui.small_button("Odebrat").clicked(){remove=Some(word.clone())}
                        ui.label(word);
                    });
                }
                if let Some(s)=remove{
                    let mut data=(*self.data).clone();
                    if let Some(id)=room{
                        if let Some(set)=data.dictionary.get_mut(&id){set.remove(&s);if set.is_empty(){data.dictionary.remove(&id);}}
                    }else{data.favorites.remove(&s);}
                    self.replace(data);
                }
            });
            ui.collapsing("Zapomenout konkrétní návrh",|ui|{
                settings_ui::hint(ui,if room.is_some(){"Zadej přesné znění návrhu zapamatovaného jen pro tuto místnost."}else{"Zadej přesné znění společného návrhu. Oddělené předvolby najdeš v nastavení místnosti."});
                ui.add(TextEdit::singleline(&mut self.lookup).char_limit(180).hint_text("Znění návrhu"));
                let s=normalized(self.lookup.trim());
                let id=key(&[&scope,s.as_bytes()]);
                if self.data.counts.contains_key(&id){
                    if let Some(stat)=self.data.stats.get(&id){ui.label(format!("Přijato {}× · skryto {}×",stat.chosen,stat.skipped));}
                    if ui.button("Zapomenout volbu").clicked()&&self.forget(scope,&s){self.lookup.clear();}
                }else if !s.is_empty(){settings_ui::hint(ui,"Pro tento návrh zde není uložená volba.");}
            });
        });
    }
    pub(super) fn room_settings(&mut self, ui: &mut Ui, room: [u8; 32]) {
        self.load();
        settings_ui::heading(ui, "Moje zkratky v této místnosti");
        settings_ui::hint(
            ui,
            "Pouze na tomto zařízení. Místní zkratka má přednost před stejnou zkratkou pro všechny chaty. Změny se ukládají hned.",
        );
        ui.add_enabled_ui(!self.failed, |ui| {
            self.controls(ui, Some(room_scope(room)));
            self.shortcuts(ui, Some(room_scope(room)))
        });
        self.status(ui);
    }
    pub(super) fn settings(&mut self, ui: &mut Ui) {
        self.load();
        if self.failed && ui.button("Načíst znovu").clicked() {
            self.loaded = false;
            self.load();
        }
        ui.add_enabled_ui(!self.failed,|ui|{
            self.controls(ui,None);
            settings_ui::hint(ui,"Preference nevyužité 90 dní se při dalším načtení odstraní. Oblíbené fráze, slovník a zkratky zůstanou.");
            if ui.add_enabled(!self.data.counts.is_empty(),Button::new(format!("Smazat preference ze všech chatů ({})",self.data.counts.len()))).clicked(){
                let mut next=(*self.data).clone();
                next.counts.clear();
                next.stats.clear();
                self.replace(next);
            }
            ui.collapsing("Vlastní zkratky pro všechny chaty",|ui|{
                settings_ui::hint(ui,"V chytrém režimu napiš zkratku a potvrď ji klávesou Tab. Zkratky platí i při vypnutém ukládání voleb.");
                self.shortcuts(ui,None);
            });
            settings_ui::hint(ui,"Zkratky jen pro jednu místnost najdeš v jejím nastavení na kartě Můj seznam.");
        });
        self.status(ui);
    }
}
impl Ranking {
    fn id(&self, s: &str) -> Option<Key> {
        Some(key(&[&self.scope?, normalized(s.trim()).as_bytes()]))
    }
    pub(super) fn favorites(&self) -> impl Iterator<Item = &str> {
        self.data.favorites.iter().map(String::as_str)
    }
    pub(super) fn bonus(&self, s: &str) -> i32 {
        self.id(s)
            .and_then(|k| self.data.counts.get(&k))
            .map_or(0, |v| i32::from(*v) * 8)
    }
    #[cfg(test)]
    pub(super) fn sort(&self, choices: &mut [String]) {
        if self.scope.is_some() && !self.data.counts.is_empty() {
            choices.sort_by_cached_key(|s| {
                std::cmp::Reverse(
                    self.id(s)
                        .and_then(|id| self.data.counts.get(&id).copied())
                        .unwrap_or_default(),
                )
            });
        }
    }
    pub(super) fn shortcut(&self, s: &str) -> Option<&String> {
        self.room
            .and_then(|id| self.data.rooms.get(&id)?.get(s))
            .or_else(|| self.data.shortcuts.get(s))
    }
}
#[cfg(test)]
pub(in crate::app) fn fixture_writer(book: &mut Book, dir: &Path) {
    let prefs = &mut book.preferences;
    prefs.loaded = true;
    prefs.writer = Some(Writer::start(dir.join(FILE), prefs.data.clone()).unwrap());
}
#[cfg(test)]
pub(in crate::app) fn check_feedback(dir: &Path, accepted: bool) {
    let stored = read(&dir.join(FILE)).unwrap();
    assert!(
        stored
            .counts
            .values()
            .any(|&v| v == if accepted { 2 } else { -1 })
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn v2_user_choices_expire_and_custom_words_are_scoped() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(FILE);
        let room = [12; 32];
        let scope = room_scope(room);
        let opt = Options {
            adapt: true,
            ..Default::default()
        };
        let mut bytes = V2.to_vec();
        bytes.extend(postcard::to_allocvec(&OldRooms {
            rooms: BTreeMap::new(),
            counts: BTreeMap::from([([8; 16], 4)]),
            shortcuts: BTreeMap::new(),
        })?);
        fs::write(&path, vault::protect(&bytes, true)?)?;
        let old = read(&path)?;
        let mut next = old.clone();
        next.dictionary
            .entry(scope)
            .or_default()
            .insert("testslovo".into());
        next.favorites.insert("Přijdu na návštěvu.".into());
        next.clean(day());
        save(&path, &old, &next)?;
        let mut p = Preferences {
            data: Arc::new(read(&path)?),
            loaded: true,
            ..Default::default()
        };
        assert!(*p.data == next);
        let mut w = Arc::new(BTreeSet::new());
        p.include_words(Some([8; 32]), &mut w);
        assert!(w.is_empty());
        p.include_words(Some(room), &mut w);
        assert!(w.contains("testslovo"));
        p.feedback(&p.ranking(opt, Some(room)), "zvuk", true);
        assert!(!p.forget(room_scope([1; 32]), "zvuk"));
        assert!(p.forget(scope, "zvuk"));
        assert_eq!(p.data.counts.len(), 1);
        let mut check = (*p.data).clone();
        check.clean(day() + 89);
        assert_eq!(check.counts.len(), 1);
        check.clean(day() + 90);
        assert!(check.counts.is_empty() && check.stats.is_empty() && !check.favorites.is_empty());
        assert!(!fs::read(path)?.windows(9).any(|s| s == b"testslovo"));
        Ok(())
    }
    #[test]
    fn legacy_to_scoped_shortcuts_and_async_flush() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(FILE);
        let room = [16; 32];
        let other = [17; 32];
        let old = Legacy {
            shortcuts: BTreeMap::from([("zch".into(), "Za chvíli.".into())]),
            counts: BTreeMap::from([([78; 16], 3)]),
        };
        let mut bytes = MAGIC.to_vec();
        bytes.extend(postcard::to_allocvec(&old)?);
        fs::write(&path, vault::protect(&bytes, true)?)?;
        let data = Arc::new(read(&path)?);
        let mut p = Preferences {
            writer: Some(Writer::start(path.clone(), data.clone())?),
            data,
            loaded: true,
            ..Default::default()
        };
        let opt = Options {
            adapt: true,
            ..Default::default()
        };
        assert!(p.set_shortcut(
            Some(room_scope(room)),
            "zch".into(),
            Some("Jen pro večerní hru.".into())
        ));
        assert!(p.set_shortcut(
            Some(room_scope(room)),
            "pr".into(),
            Some("Připojím se.".into())
        ));
        assert_eq!(
            p.ranking(opt, Some(room)).shortcut("zch").unwrap(),
            "Jen pro večerní hru."
        );
        assert_eq!(
            p.ranking(opt, Some(other)).shortcut("zch").unwrap(),
            "Za chvíli."
        );
        assert!(p.ranking(opt, None).shortcut("pr").is_none());
        let mut times = vec![];
        for i in 0..96 {
            let now = Instant::now();
            let ranking = p.ranking(opt, Some(room));
            p.feedback(&ranking, &format!("candidate-{i}"), i % 2 == 0);
            times.push(now.elapsed());
        }
        let last = p.data.clone();
        let flush = Instant::now();
        drop(p);
        times.sort();
        println!(
            "WRITE890 96 changes p50 {:?}, p95 {:?}, final drain {:?}",
            times[48],
            times[91],
            flush.elapsed()
        );
        let actual = read(&path)?;
        assert!(actual == *last);
        assert_eq!(actual.counts.len(), 97);
        assert_eq!(actual.counts[&[78; 16]], 3);
        assert!(!fs::read(&path)?.windows(7).any(|s| s == b"Jen pro"));
        let mut after = Preferences {
            data: Arc::new(actual),
            loaded: true,
            ..Default::default()
        };
        let common = Options {
            separate_rooms: false,
            ..opt
        };
        assert_eq!(
            after.ranking(common, Some(room)).shortcut("zch").unwrap(),
            "Jen pro večerní hru."
        );
        assert_eq!(
            after.ranking(common, Some(other)).shortcut("zch").unwrap(),
            "Za chvíli."
        );
        assert!(after.set_shortcut(Some(room_scope(room)), "zch".into(), None));
        assert_eq!(
            after.ranking(opt, Some(room)).shortcut("zch").unwrap(),
            "Za chvíli."
        );
        Ok(())
    }
    #[test]
    fn failed_background_save_never_overwrites_a_changed_profile() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join(FILE);
        let writer = Writer::start(path.clone(), Arc::default())?;
        fs::write(&path, b"broken")?;
        writer.enqueue(Arc::new(Data::default()));
        let start = Instant::now();
        while writer.status().0 && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5))
        }
        assert_eq!(writer.status(), (false, true));
        drop(writer);
        assert_eq!(fs::read(path)?, b"broken");
        Ok(())
    }
    #[test]
    fn shortcut_requires_a_matching_safe_token() {
        let mut p = Preferences::default();
        p.replace(Data {
            shortcuts: BTreeMap::from([("zch".into(), "Za chvíli.".into())]),
            ..Default::default()
        });
        let words = BTreeSet::new();
        for (text, smart, allowed) in [
            ("zch", true, true),
            ("zch", false, false),
            ("https://test.cz/zch", true, false),
            ("@zch", true, false),
            ("git add zch", true, false),
            ("text zch", true, true),
        ] {
            let options = Options {
                smart,
                ..Default::default()
            };
            let d = Draft {
                text,
                options,
                personal: &words,
                names: &[],
                spaces: &[],
            };
            let report = analyze(text, options, &words, &[], None, || false);
            let got = report.tail.and_then(|start| {
                suggest::predict_ranked(
                    &d,
                    &report.marks,
                    start,
                    &p.ranking(options, None),
                    &|| false,
                )
            });
            assert_eq!(
                got.is_some_and(
                    |o| o.kind == suggest::Kind::Shortcut && o.choices == ["Za chvíli."]
                ),
                allowed,
                "{text}"
            );
        }
    }
    #[test]
    fn encrypted_rankings_are_opt_in_and_scoped() -> Result<()> {
        let mut p = Preferences::default();
        let mut opt = Options::default();
        let room = Some([41; 32]);
        let word = "pozvánky";
        p.feedback(&p.ranking(opt, room), word, true);
        assert!(p.data.counts.is_empty());
        opt.adapt = true;
        p.feedback(&p.ranking(opt, None), word, true);
        assert!(p.data.counts.is_empty());
        p.feedback(&p.ranking(opt, room), word, true);
        p.feedback(&p.ranking(opt, room), "pozvánku", false);
        let temp = tempfile::tempdir()?;
        let path = temp.path().join(FILE);
        let mut data = (*p.data).clone();
        data.shortcuts.insert("zch".into(), "Za chvíli.".into());
        save(&path, &Data::default(), &data)?;
        assert!(
            !fs::read(&path)?
                .windows(4)
                .any(|s| s == b"pozv" || s == b"Za c")
        );
        let restored = Preferences {
            data: Arc::new(read(&path)?),
            ..Default::default()
        };
        for (r, first) in [
            (room, word),
            (Some([42; 32]), "pozvánku"),
            (None, "pozvánku"),
        ] {
            let mut list = vec!["pozvánku".into(), word.into()];
            restored.ranking(opt, r).sort(&mut list);
            assert_eq!(list[0], first);
        }
        assert!(save(&path, &Data::default(), &Data::default()).is_err());
        save(&path, &data, &Data::default())?;
        assert!(read(&path)?.counts.is_empty());
        fs::write(&path, b"broken")?;
        assert!(save(&path, &Data::default(), &data).is_err());
        Ok(())
    }
}
