//! Czech spelling is a local editor feature. No messages, contact lists or
//! dictionary entries are sent to a service or included in the room protocol.
use super::*;
use lexicon::{Finding, dictionary};
use std::{
    collections::{BTreeSet, HashMap},
    ops::Range,
    sync::{Arc, OnceLock, mpsc},
};
mod book;
mod cache;
#[cfg(test)]
mod checks;
mod czech;
mod editor;
#[cfg(test)]
mod evaluation;
mod guard;
mod lexicon;
mod personal;
mod phrases;
mod repair;
pub(super) use phrases::Activity;
pub(super) mod strip;
mod suggest;
mod usage;
use cache::{Cache, Draft};
use guard::protected;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
fn canonical(s: &str) -> String {
    s.nfc().collect()
}
fn normalized(s: &str) -> String {
    canonical(s).to_lowercase()
}
pub(super) use book::Book;
pub(super) use editor::{Input, keys, process};
#[cfg(test)]
pub(super) use personal::{check_feedback, fixture_writer};

pub(super) fn room_shortcuts(book: &mut Book, ui: &mut Ui, room: [u8; 32]) {
    book.preferences.room_settings(ui, room)
}
pub(super) fn clear_private(ctx: &Context) {
    editor::clear_private(ctx);
    strip::clear_private(ctx);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Options {
    pub enabled: bool,
    pub accents: bool,
    pub typos: bool,
    pub auto_typos: bool,
    pub auto_accents: bool,
    pub skip_code: bool,
    pub skip_links: bool,
    pub skip_names: bool,
    pub suggestions: bool,
    pub words: bool,
    pub sentences: bool,
    pub smart: bool,
    pub context: bool,
    pub grammar: bool,
    pub ghost: bool,
    pub motion: bool,
    pub delay_ms: u16,
    pub limit: u8,
    pub adapt: bool,
    pub separate_rooms: bool,
    pub qwerty: bool,
    pub use_activity: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            enabled: true,
            accents: true,
            typos: true,
            auto_typos: false,
            auto_accents: false,
            skip_code: true,
            skip_links: true,
            skip_names: true,
            suggestions: true,
            words: true,
            sentences: true,
            smart: true,
            context: true,
            grammar: true,
            ghost: true,
            motion: true,
            delay_ms: 120,
            limit: 3,
            adapt: false,
            separate_rooms: true,
            qwerty: false,
            use_activity: false,
        }
    }
}
impl Options {
    pub(super) fn settings(&mut self, ui: &mut Ui, book: &mut Book) {
        use settings_ui::{card, heading, hint, switch};
        card(ui, |ui| {
            switch(ui, &mut self.enabled, "Kontrola pravopisu");
            hint(
                ui,
                "Čeština · offline. Návrhy otevřeš pravým tlačítkem nebo přes Ctrl + mezerník.",
            );
            ui.add_enabled_ui(self.enabled, |ui| {
                switch(ui,&mut self.accents,"Kontrola diakritiky");
                switch(ui,&mut self.typos,"Návrhy oprav překlepů");
                ui.horizontal_wrapped(|ui|{
                    ui.label("Rozložení klávesnice");
                    settings_ui::choose(ui, &mut self.qwerty,false,"QWERTZ");
                    settings_ui::choose(ui, &mut self.qwerty,true,"QWERTY");
                });
                hint(ui,"Modrá vlnovka značí diakritiku, červená neznámé slovo.");
                ui.separator();
                ui.add_enabled_ui(self.typos,|ui|{switch(ui,&mut self.auto_typos,"Automaticky opravovat překlepy");});
                ui.add_enabled_ui(self.accents,|ui|{switch(ui,&mut self.auto_accents,"Automaticky doplňovat diakritiku");});
                hint(ui,
                    "Opravu po mezeře vrátíš přes Ctrl + Z. Vložený text, vzácné náhrady a nejednoznačná slova zůstanou beze změny.",
                );
                ui.separator();
                switch(ui,&mut self.skip_code,"Ignorovat programový kód");
                switch(ui,&mut self.skip_links,"Ignorovat odkazy a e-maily");
                switch(ui,&mut self.skip_names,"Ignorovat přezdívky a zmínky");
            });
        });
        card(ui, |ui| {
            heading(ui, "Našeptávač");
            ui.add_enabled_ui(self.enabled, |ui| {
                switch(ui, &mut self.suggestions, "Lišta návrhů a oprav při psaní");
                ui.add_enabled_ui(self.suggestions, |ui| {
                    ui.horizontal_wrapped(|ui|{
                        settings_ui::choose(ui, &mut self.smart,false,"Základní");
                        settings_ui::choose(ui, &mut self.smart,true,"Chytrý");
                    });
                    hint(ui,"Základní režim nabízí slova a opravy. Chytrý přidává česká pravidla a běžné obraty bez AI.");
                    switch(ui,&mut self.words,"Doplňovat slova");
                    ui.add_enabled_ui(self.smart, |ui| {
                        switch(ui,&mut self.context,"Zohlednit předchozí slova a diakritiku");
                        switch(ui,&mut self.sentences,"Nabízet pokračování vět");
                        ui.add_enabled_ui(self.sentences && self.context,|ui|{
                            switch(ui,&mut self.use_activity,"Návrhy podle dění v místnosti");
                            hint(ui,"Pouze aktuální hovor, mikrofon, sdílení a stahování v otevřené místnosti. Historie chatu se nečte.");
                        });
                        switch(ui,&mut self.grammar,"Navrhovat gramatické opravy");
                    });
                    switch(ui,&mut self.ghost,"Ukázat pokračování za kurzorem");
                    switch(ui,&mut self.motion,"Animovat výběr návrhu");
                    settings_ui::slider_row(ui, "Počet návrhů", Slider::new(&mut self.limit,1..=3));
                    settings_ui::slider_row(ui, "Prodleva", Slider::new(&mut self.delay_ms,0..=400).step_by(10.).suffix(" ms"));
                    hint(ui,"↑ a ↓ vybírají návrh. Alt + 1 až 3 přijme viditelný návrh. Skrytou volbu nejprve zobrazí. Tab doplní vše, Ctrl + → jedno slovo věty. Esc skryje návrh, Ctrl + mezerník jej vyvolá nebo otevře opravy. Ctrl + Z vrátí změnu.");
                });
            });
        });
        card(ui, |ui| {
            heading(ui, "Osobní návrhy");
            ui.add_enabled_ui(self.enabled && self.suggestions && self.smart, |ui| {
                switch(
                    ui,
                    &mut self.adapt,
                    "Pamatovat si volbu návrhů na tomto zařízení",
                );
                ui.add_enabled_ui(self.adapt, |ui| {
                    switch(
                        ui,
                        &mut self.separate_rooms,
                        "Oddělit preference jednotlivých místností",
                    );
                });
            });
            hint(
                ui,
                if self.separate_rooms {
                    "V každé uložené místnosti se řadí návrhy zvlášť. V soukromých zprávách a dočasných místnostech se preference nepoužijí."
                } else {
                    "Volby budou společné pro všechny chaty na tomto zařízení."
                },
            );
            hint(
                ui,
                "Počítají se pouze přijaté a skryté návrhy. Historie zpráv se nečte. Vypnutí zachová předvolby pro příště.",
            );
            book.preferences.settings(ui);
        });
        card(ui, |ui| book.settings(ui));
    }
}

// Keep byte offsets for mutation and character offsets for egui's Galley.
#[derive(Clone, Debug)]
struct Mark {
    bytes: Range<usize>,
    chars: Range<usize>,
    accents: Vec<String>,
}
#[derive(Default)]
struct Report {
    tail: Option<usize>,
    marks: Vec<Mark>,
    corrections: Vec<(usize, String)>,
}

fn case_like(raw: &str, mut replacement: String) -> String {
    if raw.chars().all(char::is_uppercase) {
        return replacement.to_uppercase();
    }
    if raw.starts_with(char::is_uppercase)
        && let Some(c) = replacement.chars().next()
    {
        replacement.replace_range(..c.len_utf8(), &c.to_uppercase().to_string());
    }
    replacement
}
fn automatic(word: &str, accents: &[String], opt: Options) -> Option<String> {
    if !word.chars().all(char::is_alphabetic) || word.chars().skip(1).any(char::is_uppercase) {
        return None;
    }
    let lower = word.to_lowercase();
    let result = if accents.is_empty() {
        if !opt.typos || !opt.auto_typos || lower.chars().count() < 4 {
            return None;
        }
        let candidates = dictionary().typos(&lower, true);
        let [one] = candidates.as_slice() else {
            return None;
        };
        one.clone()
    } else {
        let [one] = accents else { return None };
        if !opt.auto_accents
            || !opt.accents
            || lower == one.to_lowercase()
            || lower.chars().count() < 3
            || !lower
                .chars()
                .zip(one.chars())
                .all(|(a, b)| a == b || a.is_ascii())
        {
            return None;
        }
        one.clone()
    };
    // Even unique matches can be obscure inflections or unfamiliar names.
    // Use raw counts in the pinned 50k frequency list only for silent edits.
    // Initial capitals warrant extra caution. Never insert a proper name.
    let min_count = if word.starts_with(char::is_uppercase) {
        10_000
    } else {
        1_000
    };
    let d = dictionary();
    let n = d.frequency(&result);
    (result.starts_with(char::is_lowercase)
        && n >= min_count
        && n >= d.frequency(&lower).saturating_mul(16))
    .then(|| case_like(word, result))
}
#[cfg(test)]
fn analyze(
    text: &str,
    opt: Options,
    personal: &BTreeSet<String>,
    names: &[String],
    after_space: Option<usize>,
    cancel: impl Fn() -> bool,
) -> Report {
    Cache::default().review(
        Draft {
            text,
            options: opt,
            personal,
            names,
            spaces: after_space.as_slice(),
        },
        cancel,
    )
}

// One bounded worker shared by the visible editors. Abandoned jobs retain
// neither the editor nor its results and stop at the next word boundary.
type Job = Box<dyn FnOnce() + Send>;
#[cfg(test)]
pub(super) fn defer_next_job(ctx: &Context) {
    ctx.data_mut(|data| data.insert_temp(Id::new("defer-spelling-job"), true));
}
fn submit<T: Send + Sync + 'static>(
    ctx: &Context,
    work: impl FnOnce(&dyn Fn() -> bool) -> T + Send + 'static,
) -> Option<Arc<OnceLock<T>>> {
    #[cfg(test)]
    if ctx.data_mut(|data| data.remove_temp::<bool>(Id::new("defer-spelling-job"))) == Some(true) {
        return None;
    }
    static QUEUE: OnceLock<mpsc::SyncSender<Job>> = OnceLock::new();
    let sender = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<Job>(8);
        let _ = std::thread::Builder::new()
            .name("bitwave-spelling".into())
            .spawn(move || {
                for run in rx {
                    run()
                }
            });
        tx
    });
    let result = Arc::new(OnceLock::new());
    let weak = Arc::downgrade(&result);
    let repaint = ctx.clone();
    match sender.try_send(Box::new(move || {
        let cancelled = || weak.strong_count() == 0;
        if cancelled() {
            return;
        }
        let value = work(&cancelled);
        if let Some(slot) = weak.upgrade() {
            let _ = slot.set(value);
            repaint.request_repaint();
        }
    })) {
        Ok(()) => Some(result),
        Err(mpsc::TrySendError::Full(_)) => {
            ctx.request_repaint_after(Duration::from_millis(32));
            None
        }
        Err(mpsc::TrySendError::Disconnected(_)) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn report(s: &str, options: Options) -> Report {
        analyze(
            s,
            options,
            &BTreeSet::from(["mujvlastniterm".into()]),
            &["Zzuzzz".into()],
            Some(s.chars().count()),
            || false,
        )
    }
    fn auto() -> Options {
        Options {
            auto_accents: true,
            auto_typos: true,
            ..Default::default()
        }
    }
    #[test]
    fn unicode_marks_exclude_code_addresses_contacts_and_allow_list() {
        let s = "🙂 **prijdu** Zzuzzz @ahojj mujvlastniterm\nhttps://ahojj.cz/path a@ahojj.cz www.ahojj.cz\n`ahojj` [ahoj](https://dnesak.cz)\n```rust\nahojj\n```\n\ndnesak";
        let result = report(s, auto());
        let marks = result
            .marks
            .iter()
            .map(|m| {
                let part = s
                    .chars()
                    .skip(m.chars.start)
                    .take(m.chars.len())
                    .collect::<String>();
                assert_eq!(s[m.bytes.clone()], part);
                part
            })
            .collect::<Vec<_>>();
        assert_eq!(marks, ["prijdu", "dnesak"]);
        assert!(result.marks[0].accents.contains(&"přijdu".to_string()));
        assert!(result.marks[1].accents.is_empty());
        assert!(result.corrections.is_empty());
        let all = Options {
            skip_code: false,
            skip_links: false,
            skip_names: false,
            ..auto()
        };
        assert!(report(s, all).marks.len() > 6);
        assert!(report("fn myfunc() { ahojj }", auto()).marks.is_empty());
    }
    #[test]
    fn protected_links_paths_commands_and_labels() {
        for raw in [
            r"chat.example.cz/prijdu ",
            r"moje-foto.cz/prijdu ",
            r"ftp://example.com/prijdu ",
            r"C:\Projekty\prijdu ",
            r"\\server\prijdu ",
            r#""C:\Moje data\folder prijdu "#,
            r"../prijdu ",
            "src/prijdu ",
            "let prijdu ",
            "const prijdu ",
            "git checkout prijdu ",
            "Get-Item prijdu ",
            "localhost:3000/prijdu ",
            "x@server.prijdu ",
            "[web](https://domena.cz/prijdu ",
            "docs.example.cz:8080/prijdu?ahojj ",
            "192.168.10.2/prijdu ",
            "@prijdu ",
            "ahojj@domena.cz ",
        ] {
            let r = report(raw, auto());
            assert!(
                r.marks.is_empty() && r.corrections.is_empty(),
                "{raw} {:?}",
                r.marks
            );
        }
        let s = "[prijdu](https://example.cz/ahojj)";
        let r = report(s, auto());
        assert_eq!(r.marks.len(), 1);
        assert_eq!(&s[r.marks[0].bytes.clone()], "prijdu");
    }
    #[test]
    fn opt_in_only_unique_completed_words() {
        let opts = Options::default();
        for word in ["Dekuji ", "prijdu ", "dnesak ", "ahojj "] {
            assert!(report(word, opts).corrections.is_empty());
        }
        for (s, fixed) in [
            ("Prijdu ", "Přijdu"),
            ("Ahojj ", "Ahoj"),
            ("přijduu ", "přijdu"),
            ("🙂 dnesak ", "dneska"),
            ("prijdu ", "přijdu"),
        ] {
            assert_eq!(
                report(s, auto())
                    .corrections
                    .first()
                    .map(|(_, word)| word.as_str()),
                Some(fixed),
                "{s}"
            );
        }
        for s in [
            "Dekuji ",
            "potrebuji ",
            "praha ",
            "Streda ",
            "Rama ",
            "teoreticko ",
            "Anti ",
            "html ",
            "rada ",
            "Rada ",
            "ráda ",
            "řada ",
            "aHojj ",
            "AHOJJ ",
            "ahojj",
            "@ahojj ",
            "`ahojj` ",
            "něco `ahojj ",
            "příklad ``prijdu ",
            "ahojj.cz ",
            "xxxahojj ",
        ] {
            assert!(report(s, auto()).corrections.is_empty(), "{s}")
        }
        assert_eq!(
            automatic("piju", &["píju".into(), "pijú".into()], auto()),
            None
        );
        assert!(
            report(
                "prijdu ",
                Options {
                    accents: false,
                    ..auto()
                }
            )
            .marks
            .is_empty()
        );
        assert!(
            report(
                "ahojj ",
                Options {
                    typos: false,
                    ..auto()
                }
            )
            .corrections
            .is_empty()
        );
        assert!(
            report(
                "ahojj ",
                Options {
                    enabled: false,
                    ..auto()
                }
            )
            .marks
            .is_empty()
        );
        assert_eq!(case_like("PRIJDU", "přijdu".into()), "PŘIJDU");
    }
    #[test]
    fn nfc_keeps_original_editor_indices_and_never_mutates_protected_literals() {
        let raw = "🙂 pr\u{30c}ijdu pu\u{30a}jdu ahojj";
        let r = report(raw, auto());
        assert_eq!(r.marks.len(), 1);
        assert_eq!(&raw[r.marks[0].bytes.clone()], "ahojj");
        assert_eq!(raw.chars().nth(r.marks[0].chars.start), Some('a'));
        let manual = Options {
            skip_code: false,
            skip_links: false,
            skip_names: false,
            ..auto()
        };
        for s in [
            "chat.example.cz/prijdu ",
            "git checkout prijdu ",
            "@prijdu ",
        ] {
            assert!(report(s, manual).corrections.is_empty());
        }
    }
    #[test]
    fn rep_handles_apostrophe_and_uppercase_ocr() {
        let text = "Pastelka lod' a biUboard a d'ábel a 'hrad'";
        let result = report(text, auto());
        assert!(
            !result
                .marks
                .iter()
                .any(|m| text[m.bytes.clone()].contains("hrad"))
        );
        for (wrong, right) in [
            ("lod'", "loď"),
            ("biUboard", "billboard"),
            ("d'ábel", "ďábel"),
        ] {
            let m = result
                .marks
                .iter()
                .find(|m| &text[m.bytes.clone()] == wrong)
                .unwrap();
            assert!(
                dictionary()
                    .typos(&text[m.bytes.clone()], false)
                    .iter()
                    .any(|w| w == right)
            );
        }
    }
    #[test]
    fn long_drafts_and_cancelled_jobs() {
        let s = "ahojj ".repeat(formatting::DRAFT_MAX / 6);
        assert_eq!(report(&s, Options::default()).marks.len(), s.len() / 6);
        assert!(
            analyze(&s, auto(), &BTreeSet::new(), &[], None, || true)
                .marks
                .is_empty()
        );
    }
}
