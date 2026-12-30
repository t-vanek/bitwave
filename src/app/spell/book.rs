//! Device-local allow list. Only words added explicitly enter this file.
use super::{
    lexicon::{ATTRIBUTION, COUNTS, LICENSE, RULES, WORDS},
    *,
};
use crate::{net::durable, vault};
use anyhow::{Context as _, Result, ensure};
use std::{collections::BTreeSet, fs, io::Write, path::Path, sync::Arc};
use zeroize::Zeroizing;
const FILE: &str = "spelling.dpapi";
const MAGIC: &[u8] = b"BitWave/word-list/1\0";
const MAX: usize = 4096;
const MAX_BYTES: usize = 2 * 1024 * 1024;
type Words = BTreeSet<String>;

#[derive(Default)]
pub(in crate::app) struct Book {
    pub(super) preferences: personal::Preferences,
    loaded: bool,
    failed: bool,
    pub(in crate::app) words: Arc<Words>,
    pub(super) revision: u64,
    new_word: String,
    filter: String,
    pub(super) error: Option<&'static str>,
    export: Option<&'static str>,
}

fn valid(word: &str) -> bool {
    !word.is_empty() && word.chars().count() <= 64 && word.chars().all(char::is_alphabetic)
}
fn read(path: &Path) -> Result<Words> {
    if !path.try_exists()? {
        return Ok(Words::new());
    }
    ensure!(path.metadata()?.len() <= MAX_BYTES as u64);
    let bytes = Zeroizing::new(vault::protect(&fs::read(path)?, false)?);
    let words: Words = serde_json::from_slice(bytes.strip_prefix(MAGIC).context("Slovník")?)?;
    ensure!(words.len() <= MAX && words.iter().all(|w| valid(w) && *w == w.to_lowercase()));
    Ok(words)
}
fn store(path: &Path, old: &Words, words: &Words) -> Result<()> {
    ensure!(read(path)? == *old, "Slovník se mezitím změnil.");
    let mut plain = Zeroizing::new(MAGIC.to_vec());
    serde_json::to_writer(&mut *plain, words)?;
    let blob = vault::protect(&plain, true)?;
    ensure!(blob.len() <= MAX_BYTES);
    durable::atomic(path, &blob)
}
impl Book {
    pub(super) fn load(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        if cfg!(test) {
            return;
        }
        match vault::root().and_then(|root| read(&root.join(FILE))) {
            Ok(words) => self.replace(words),
            Err(_) => {
                self.failed = true;
                self.error = Some("Osobní slovník nelze načíst. Původní data zůstala zachována.");
            }
        }
    }
    fn replace(&mut self, words: Words) {
        self.revision = eframe::egui::util::hash(&words);
        self.words = Arc::new(words);
        self.error = None;
    }
    pub(super) fn change(&mut self, input: &str, add: bool) -> bool {
        self.load();
        if self.failed {
            return false;
        }
        let word = normalized(input.trim());
        if !valid(&word) {
            self.error = Some("Zadej jedno slovo o délce nejvýše 64 písmen.");
            return false;
        }
        let mut next = (*self.words).clone();
        if add {
            if !next.insert(word) {
                self.error = Some("Toto slovo už ve slovníku je.");
                return false;
            }
            if next.len() > MAX {
                self.error = Some("Slovník má 4 096 slov. Nejdřív některé odeber.");
                return false;
            }
        } else {
            next.remove(&word);
        }
        if !cfg!(test)
            && vault::root()
                .and_then(|root| store(&root.join(FILE), &self.words, &next))
                .is_err()
        {
            self.error =
                Some("Změnu se nepodařilo uložit. Zkontroluj přístup k profilu a místo na disku.");
            return false;
        }
        self.replace(next);
        true
    }
    fn filtered(&self) -> Vec<&str> {
        let q = lexicon::fold(&normalized(self.filter.trim()));
        self.words
            .iter()
            .map(String::as_str)
            .filter(|word| q.is_empty() || lexicon::fold(word).contains(&q))
            .collect()
    }
    pub(super) fn settings(&mut self, ui: &mut Ui) {
        self.load();
        settings_ui::heading(ui, "Osobní slovník");
        settings_ui::hint(
            ui,
            "Slova se uloží šifrovaně jen do tohoto profilu. Platí pro všechny chaty bez ohledu na velikost písmen.",
        );
        if self.failed && ui.action_button("Načíst znovu").clicked() {
            self.loaded = false;
            self.failed = false;
            self.load();
        }
        ui.add_enabled_ui(!self.failed, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    TextBox::new(&mut self.new_word, 64)
                        .hint("Nové slovo")
                        .width((ui.available_width() - 90.).max(72.)),
                );
                if ui
                    .add_enabled(
                        !self.new_word.trim().is_empty(),
                        controls::secondary("Přidat"),
                    )
                    .clicked()
                    && self.change(&self.new_word.clone(), true)
                {
                    self.new_word.clear();
                }
            });
            if !self.words.is_empty() {
                ui.push_id("personal-words", |ui| {
                    CollapsingHeader::new(format!("Uložená slova · {}", self.words.len()))
                        .id_salt("words")
                        .show(ui, |ui| {
                            let (area, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), TEXT_BOX_HEIGHT),
                                Sense::hover(),
                            );
                            search_field(
                                ui,
                                area,
                                &mut self.filter,
                                "Hledat i bez diakritiky…",
                                128,
                                None,
                            );
                            let matches = self.filtered();
                            if matches.is_empty() {
                                ui.weak("Žádná odpovídající slova");
                            }
                            let mut remove = None;
                            let width = ui.available_width();
                            ScrollArea::vertical()
                                .id_salt("personal-spelling")
                                .max_height(172.)
                                .show_rows(ui, 30., matches.len(), |ui, range| {
                                    for &word in &matches[range] {
                                        ui.horizontal(|ui| {
                                            ui.add_sized(
                                                vec2((width - 105.).max(60.), 30.),
                                                Label::new(word).truncate(),
                                            );
                                            if ui.action_button("Odebrat").clicked() {
                                                remove = Some(word.to_owned())
                                            }
                                        });
                                    }
                                });
                            if let Some(word) = remove {
                                self.change(&word, false);
                            }
                        });
                });
            }
        });
        if let Some(msg) = self.error {
            ui.colored_label(ROSE, msg);
        }
        ui.collapsing("O českém slovníku a licenci", |ui| {
            settings_ui::hint(
                ui,
                "Hunspell cs_CZ · Petr Kolář, Miroslav Pošta a další přispěvatelé · GNU GPL.",
            );
            settings_ui::hint(ui,"Četnosti · Hermit Dave, FrequencyWords, OpenSubtitles 2018 · CC BY-SA 4.0. UD Czech CAC a GECCC · CC BY-SA 4.0. Tatoeba · CC BY 2.0 FR. Zdroje, autoři a licence jsou v exportu. Osobní slova se neexportují.");
            if ui
                .action_button("Uložit zdrojové soubory slovníku a licenci")
                .clicked()
                && let Some(path) = crate::files::choose_save("cs_CZ.zip")
            {
                self.export = Some(if export(&path).is_ok() {
                    "Slovník byl uložen."
                } else {
                    "Zvol nový soubor ZIP v zapisovatelné složce."
                });
            }
            if let Some(msg) = self.export {
                ui.label(msg);
            }
        });
    }
}
fn export(path: &Path) -> Result<()> {
    ensure!(
        path.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
    );
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context("ZIP")?)?;
    let mut zip = zip::ZipWriter::new(tmp.as_file_mut());
    for (name, data) in [
        ("README_cs.txt", LICENSE),
        ("cs_CZ.aff", RULES),
        ("cs_CZ.dic", WORDS),
        ("cs_50k.txt", COUNTS),
        ("FREQUENCY.md", ATTRIBUTION),
        ("cs_usage.tsv", usage::COUNTS),
        ("USAGE.md", usage::CREDIT),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())?;
        zip.write_all(data.as_bytes())?;
    }
    for (name, data) in [
        ("cs89.idx", usage::IDX),
        ("cs89.ctx", usage::CTX),
        ("cs89.rep", usage::REP.as_bytes()),
        (
            "cs89.authors",
            include_bytes!("../../../vendor/cs_CZ/cs89.authors").as_slice(),
        ),
        (
            "build-compose-089.py",
            include_bytes!("../../../tools/build-compose-089.py").as_slice(),
        ),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())?;
        zip.write_all(data)?;
    }
    zip.finish()?.sync_all()?;
    tmp.persist_noclobber(path)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encrypted_restart_removal_and_no_overwrite_on_corruption() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join(FILE);
        let mut b = Book::default();
        assert!(!b.change("ne dvě", true));
        assert!(b.change("ZlatoDrak", true));
        assert!(!b.change("zlatodrak", true));
        store(&path, &Words::new(), &b.words)?;
        assert!(!fs::read(&path)?.windows(9).any(|s| s == b"zlatodrak"));
        let saved = read(&path)?;
        assert!(saved.contains("zlatodrak"));
        assert!(b.change("zlatodrak", false));
        store(&path, &saved, &b.words)?;
        assert!(read(&path)?.is_empty());
        fs::write(&path, b"broken")?;
        assert!(store(&path, &saved, &b.words).is_err());
        assert_eq!(fs::read(path)?, b"broken");
        Ok(())
    }
    #[test]
    fn search_ignores_accents_and_case() {
        let mut b = Book::default();
        assert!(b.change("Kru\u{30a}žek", true));
        assert!(b.change("Doprava", true));
        b.filter = "RUZ".into();
        assert_eq!(b.filtered(), ["krůžek"]);
        assert!(b.change("krůžek", false));
        assert!(b.filtered().is_empty());
    }
    #[test]
    fn export_contains_only_public_data_and_licenses() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("cs_CZ.zip");
        export(&path)?;
        let mut zip = zip::ZipArchive::new(fs::File::open(&path)?)?;
        assert_eq!(zip.len(), 12);
        assert_eq!(zip.by_name("cs89.idx")?.size(), usage::IDX.len() as u64);
        for (name, text) in [
            ("README_cs.txt", LICENSE),
            ("cs_CZ.aff", RULES),
            ("cs_CZ.dic", WORDS),
            ("cs_50k.txt", COUNTS),
            ("FREQUENCY.md", ATTRIBUTION),
            ("cs_usage.tsv", usage::COUNTS),
            ("USAGE.md", usage::CREDIT),
        ] {
            assert_eq!(std::io::read_to_string(zip.by_name(name)?)?, text);
        }
        assert!(export(&path).is_err());
        Ok(())
    }
}
