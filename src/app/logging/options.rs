use super::*;
use chrono::NaiveDate;
use journal::Policy;
use std::{
    io::{self, Write},
    path::Path,
};

type Days = Vec<(NaiveDate, u64)>;
type Job<T> = mpsc::Receiver<io::Result<T>>;
#[derive(Default)]
pub(super) struct Options {
    policy: Policy,
    pub(super) files: Days,
    loading: Option<Job<((Policy, bool), Days)>>,
    saving: Option<Job<Option<journal::Impact>>>,
    proposal: Option<Policy>,
    impact: Option<journal::Impact>,
    recovered: bool,
    failed: bool,
    export: Option<Job<()>>,
    pub(super) confirm: bool,
    duration: usize,
    message: String,
    selection: Option<[bool; 10]>,
    range: Period,
    error: bool,
    updated: Option<Instant>,
    revision: usize,
}

fn day_title(d: NaiveDate) -> String {
    d.format("%d. %m. %Y").to_string()
}
const FIELD_WIDTH: f32 = 188.;

fn row<R>(ui: &mut Ui, title: &str, value: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.set_min_height(TEXT_BOX_HEIGHT);
        if !title.is_empty() {
            ui.label(RichText::new(title).color(swatch().text));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), value)
            .inner
    })
    .inner
}

fn section(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    settings_ui::card(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 10.;
        settings_ui::heading(ui, title);
        ui.add_space(2.);
        body(ui);
    });
}
pub(super) fn period_title(period: Period) -> String {
    match period {
        Period::Today => "Dnes".into(),
        Period::Yesterday => "Včera".into(),
        Period::Week => "Posledních 7 dní".into(),
        Period::All => "Celá historie".into(),
        Period::Day(d) => day_title(d),
    }
}
pub(super) fn period_width(ui: &mut Ui, period: &mut Period, files: &Days, width: f32) {
    let title = period_title(*period);
    settings_ui::combo("log-period")
        .width(width)
        .selected_text(title)
        .show_ui(ui, |ui| {
            for (p, name) in [
                (Period::Today, "Dnes"),
                (Period::Yesterday, "Včera"),
                (Period::Week, "Posledních 7 dní"),
                (Period::All, "Celá historie"),
            ] {
                ui.selectable_value(period, p, name);
            }
            if !files.is_empty() {
                ui.separator();
            }
            for &(d, _) in files.iter().rev() {
                ui.selectable_value(period, Period::Day(d), day_title(d));
            }
        })
        .response
        .on_hover_text("Období");
}
pub(super) fn session_title(id: &str) -> String {
    if id == journal::session() {
        return "Toto spuštění".into();
    }
    if let Some((pid, date)) = id.split_once('@')
        && let Ok(d) = chrono::NaiveDateTime::parse_from_str(date, "%y%m%d-%H%M%S")
    {
        return format!(
            "{} · {}",
            d.format("%d.%m. %H:%M"),
            pid.trim_start_matches("pid=")
        );
    }
    id.to_owned()
}
fn any_area(set: &[bool; 10]) -> bool {
    set.iter()
        .enumerate()
        .any(|(i, &on)| on && (!crate::store::EDITION || journal::AREAS[i] != journal::UPDATES))
}
fn areas(ui: &mut Ui, set: &mut [bool; 10]) {
    settings_ui::switch_columns(ui, |cols| {
        for (i, name) in journal::AREAS.iter().enumerate() {
            if crate::store::EDITION && *name == journal::UPDATES {
                continue;
            }
            settings_ui::switch(&mut cols[i % 2], &mut set[i], name);
        }
    });
}
fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    title: &str,
    value: &mut T,
    values: &[T],
    label: impl Fn(T) -> String,
) {
    row(ui, title, |ui| {
        settings_ui::combo(title)
            .width(FIELD_WIDTH)
            .selected_text(label(*value))
            .show_ui(ui, |ui| {
                for &v in values {
                    ui.selectable_value(value, v, label(v));
                }
            });
    });
}
fn result<T>(job: &mut Option<Job<T>>, ui: &Ui) -> Option<io::Result<T>> {
    let r = match job.as_ref()?.try_recv() {
        Ok(r) => r,
        Err(mpsc::TryRecvError::Disconnected) => Err(io::ErrorKind::BrokenPipe.into()),
        Err(mpsc::TryRecvError::Empty) => {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            return None;
        }
    };
    *job = None;
    Some(r)
}
impl Options {
    pub(super) fn reload(&mut self) {
        if !event_log::active() {
            return;
        }
        self.updated = Some(Instant::now());
        self.revision = event_log::revision();
        self.loading = Some(event_log::task(|root| {
            let _g = journal::lock(root)?;
            Ok((
                Policy::recover(root)?,
                journal::list(&journal::folder(root)?)?,
            ))
        }));
    }
    pub(super) fn poll(&mut self, ui: &Ui) -> bool {
        let mut changed = false;
        if self.loading.is_none()
            && self.saving.is_none()
            && self.revision != event_log::revision()
            && self
                .updated
                .is_some_and(|t| t.elapsed() > Duration::from_secs(2))
        {
            self.reload();
        }
        if let Some(r) = result(&mut self.loading, ui) {
            match r {
                Ok(((policy, recovered), files)) => {
                    self.recovered = recovered;
                    if self.saving.is_none() && self.impact.is_none() {
                        self.policy = policy;
                    }
                    self.files = files;
                    self.error = false;
                }
                Err(_) => self.error = true,
            }
        }
        if let Some(r) = result(&mut self.saving, ui) {
            self.failed = r.is_err();
            match r {
                Ok(Some(impact)) => {
                    self.impact = Some(impact);
                    self.message.clear();
                }
                other => {
                    if other.is_ok()
                        && let Some(p) = self.proposal.take()
                    {
                        self.policy = p;
                        if !p.enabled && event_log::remaining().is_some() {
                            event_log::diagnostic(0);
                        }
                    }
                    self.proposal = None;
                    self.message = if self.failed {
                        "Změnu se nepodařilo dokončit. Zkontroluj místo a oprávnění."
                    } else {
                        "Uloženo"
                    }
                    .into();
                    self.reload();
                    changed = true;
                }
            }
        }
        if let Some(r) = result(&mut self.export, ui) {
            self.failed = r.is_err();
            self.message = match r {
                Ok(()) => "Diagnostika byla uložena.",
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    "Pro vybranou oblast a období nejsou žádné záznamy."
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    "Soubor už existuje. Vyber jiný název."
                }
                Err(e) if e.kind() == io::ErrorKind::StorageFull => {
                    "Na cílovém disku není dost místa."
                }
                Err(e) if e.kind() == io::ErrorKind::InvalidInput => "Zvol soubor s příponou .zip.",
                Err(_) => "Export se nezdařil. Zkontroluj umístění a volné místo.",
            }
            .into();
        }
        changed
    }
    fn ready(&mut self, ui: &mut Ui) -> bool {
        if self.error {
            ui.label("Nastavení protokolů nelze načíst.");
            if ui.action_button("Zkusit znovu").clicked() {
                self.reload();
            }
            return false;
        }
        if !self.message.is_empty() {
            if self.failed {
                ui.colored_label(swatch().danger, &self.message);
            } else {
                settings_ui::hint(ui, &self.message);
            }
        }
        if self.recovered {
            ui.colored_label(AMBER,"Nastavení je poškozené. Byly načteny náhradní hodnoty. Automatické mazání je pozastavené.");
            if self.saving.is_none()
                && self.impact.is_none()
                && ui.action_button("Uložit opravené nastavení").clicked()
            {
                self.submit(self.policy, None);
            }
        }
        if self.loading.is_some() && self.saving.is_none() && self.files.is_empty() {
            ui.weak("Načítám protokoly…");
            return false;
        }
        true
    }
    fn submit(&mut self, p: Policy, approval: Option<journal::Impact>) {
        self.proposal = Some(p);
        self.failed = false;
        self.message = "Ukládám…".into();
        self.saving = Some(event_log::task(move |dir| {
            event_log::change(dir, p, approval)
        }));
    }
    pub(super) fn cancel(&mut self) {
        if self.impact.take().is_some() {
            self.proposal = None;
        }
        self.confirm = false;
    }
    pub(super) fn confirmation(&mut self, ctx: &Context) {
        let (Some(impact), Some(p)) = (&self.impact, self.proposal) else {
            return;
        };
        let mut accept = false;
        let mut cancel = false;
        let modal = window_modal(Id::new("log-limits-confirm"), 22).show(ctx, |ui| {
            settings_ui::control_style(ui);
            ui.set_width(450.);
            ui.heading("Změnit pravidla uchování protokolů?");
            ui.label(format!(
                "Počet souborů · {} → {} (limit {})",
                self.files.len(),
                self.files.len().saturating_sub(impact.removed.len()),
                p.files
            ));
            ui.label(format!(
                "Odstranění · {}   Zkrácení · {}   Uvolní se {}",
                impact.removed.len(),
                impact.shortened.len(),
                crate::files::size(impact.bytes)
            ));
            ui.colored_label(ROSE, "Změna trvale odstraní starší záznamy.");
            ui.horizontal(|ui| {
                cancel = ui.action_button("Zrušit").clicked();
                accept = ui
                    .action_button(RichText::new("Potvrdit změnu").color(ROSE))
                    .clicked();
            });
        });
        if accept {
            let impact = self.impact.take();
            self.submit(p, impact);
            ctx.request_repaint();
        } else if cancel || modal.should_close() {
            self.cancel();
        }
    }
    pub(super) fn settings(&mut self, ui: &mut Ui) {
        if !self.ready(ui) {
            return;
        }
        let mut draft = if self.impact.is_some() {
            self.policy
        } else {
            self.proposal.unwrap_or(self.policy)
        };
        let p = &mut draft;
        let old = *p;
        if self.saving.is_some() || self.loading.is_some() {
            ui.disable();
        }
        section(ui, "Zaznamenávání událostí", |ui| {
            settings_ui::switch(ui, &mut p.enabled, "Zapnout logování");
            ui.add_enabled_ui(p.enabled, |ui| {
                choice(ui, "Úroveň logování", &mut p.level, &[0, 1, 2], |v| {
                    ["Základní", "Standardní", "Podrobná"][v as usize].into()
                });
                settings_ui::hint(
                    ui,
                    match p.level {
                        0 => "Pouze varování a chyby.",
                        1 => "Změny stavu, varování a chyby.",
                        _ => "Navíc technické údaje o průběhu přenosu.",
                    },
                );
            });
        });
        section(ui, "Uchovávání protokolů", |ui| {
            row(ui, "Počet uložených souborů", |ui| {
                ui.strong(format!("{} z {}", self.files.len(), p.files));
            });
            choice(
                ui,
                "Maximální počet souborů",
                &mut p.files,
                &(1..=30).collect::<Vec<_>>(),
                |n| n.to_string(),
            );
            settings_ui::switch(ui, &mut p.expire, "Automaticky mazat podle stáří");
            if p.expire {
                choice(
                    ui,
                    "Uchovávat protokoly",
                    &mut p.days,
                    &journal::DAYS,
                    |v| {
                        if v == 1 {
                            "1 den".into()
                        } else if v == 3 {
                            "3 dny".into()
                        } else {
                            format!("{v} dní")
                        }
                    },
                );
            }
            choice(ui, "Denní limit", &mut p.mib, &journal::SIZES, |v| {
                format!("{v} MiB")
            });
            let cap = p.capacity();
            settings_ui::hint(
                ui,
                &format!(
                    "Nejvýše {} MiB · při překročení se mažou nejstarší záznamy.",
                    cap.min(journal::MAX) / journal::MIB
                ),
            );
            if cap > journal::MAX {
                ui.colored_label(AMBER, "Limit 100 MiB může zkrátit dobu uchování.");
            }
            if !p.expire {
                settings_ui::hint(
                    ui,
                    "Rozhoduje počet souborů a jejich velikost bez ohledu na stáří.",
                );
            }
        });
        section(ui, "Zaznamenávané oblasti", |ui| {
            ui.add_enabled_ui(p.enabled, |ui| areas(ui, &mut p.areas));
            if p.enabled && !any_area(&p.areas) {
                ui.colored_label(
                    AMBER,
                    "Není vybrána žádná oblast. Nové události se nezapíšou.",
                );
            }
        });
        if *p != old {
            self.submit(*p, None);
            ui.ctx().request_repaint();
        }
        section(ui, "Dočasná diagnostika", |ui| {
            settings_ui::hint(
                ui,
                "Na vybranou dobu zapne podrobné záznamy v povolených oblastech. Potom se obnoví zvolená úroveň.",
            );
            if let Some(left) = event_log::remaining() {
                ui.ctx().request_repaint_after(Duration::from_secs(1));
                row(
                    ui,
                    &format!(
                        "Zbývá {} min {:02} s",
                        left.as_secs() / 60,
                        left.as_secs() % 60
                    ),
                    |ui| {
                        if ui
                            .add(
                                controls::secondary("Zastavit diagnostiku")
                                    .min_size(vec2(FIELD_WIDTH, TEXT_BOX_HEIGHT)),
                            )
                            .clicked()
                        {
                            event_log::diagnostic(0);
                        }
                    },
                );
            } else {
                choice(ui, "Doba měření", &mut self.duration, &[0, 1, 2], |v| {
                    format!("{} minut", [15, 30, 60][v])
                });
                ui.add_enabled_ui(
                    p.enabled
                        && any_area(&p.areas)
                        && p.level != 2
                        && !matches!(
                            event_log::disk(),
                            journal::Space::Limited | journal::Space::Paused
                        ),
                    |ui| {
                        if row(ui, "", |ui| {
                            ui.add(
                                controls::secondary("Spustit diagnostiku")
                                    .min_size(vec2(FIELD_WIDTH, TEXT_BOX_HEIGHT)),
                            )
                        })
                        .clicked()
                        {
                            event_log::diagnostic([15, 30, 60][self.duration]);
                            ui.ctx().request_repaint();
                        }
                    },
                );
            }
        });
    }
    pub(super) fn storage(&mut self, ui: &mut Ui) -> Option<NaiveDate> {
        if !self.ready(ui) {
            return None;
        }
        let mut selected = None;
        let used: u64 = self.files.iter().map(|(_, n)| *n).sum();
        let max = self.policy.capacity().min(journal::MAX);
        section(ui, "Místní protokoly", |ui| {
            row(ui, "Využité místo", |ui| {
                ui.strong(format!(
                    "{} z {} MiB",
                    crate::files::size(used),
                    max / journal::MIB
                ));
            });
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 7.), Sense::hover());
            ui.painter().rect_filled(bar, 3, swatch().field);
            if used > 0 {
                let w = (bar.width() * used as f32 / max as f32).clamp(2., bar.width());
                ui.painter()
                    .rect_filled(bar.with_max_x(bar.left() + w), 3, swatch().accent);
            }
            row(ui, "Počet souborů", |ui| {
                ui.strong(format!("{} z {}", self.files.len(), self.policy.files));
            });
            if let (Some((first, _)), Some((last, _))) = (self.files.first(), self.files.last()) {
                row(ui, "Období protokolů", |ui| {
                    ui.label(if first == last {
                        day_title(*first)
                    } else {
                        format!("{} – {}", day_title(*first), day_title(*last))
                    });
                });
            }
            if let Some(time) = event_log::last_clean() {
                row(ui, "Poslední kontrola limitů", |ui| {
                    ui.label(time.format("%d. %m. %Y  %H:%M").to_string());
                });
            }
            ui.horizontal(|ui| {
                if ui.action_button("Otevřít složku").clicked() {
                    let launched = crate::vault::root()
                        .ok()
                        .and_then(|root| journal::folder(&root).ok())
                        .and_then(|d| {
                            std::process::Command::new("explorer.exe")
                                .arg(d)
                                .spawn()
                                .ok()
                        });
                    if launched.is_none() {
                        self.message = "Složku se nepodařilo otevřít.".into();
                    }
                }
                if ui.action_button("Obnovit").clicked() {
                    self.reload();
                }
                if ui
                    .with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_enabled(
                            !self.files.is_empty() && self.export.is_none(),
                            controls::secondary("Vymazat protokoly…")
                                .min_size(vec2(FIELD_WIDTH, TEXT_BOX_HEIGHT)),
                        )
                    })
                    .inner
                    .clicked()
                {
                    self.confirm = true;
                }
            });
            if self.confirm {
                ui.colored_label(
                    swatch().danger,
                    "Trvale vymazat všechny denní protokoly? Tuto akci nelze vrátit.",
                );
                ui.horizontal(|ui| {
                    if ui.action_button("Zrušit").clicked() {
                        self.confirm = false;
                    }
                    if ui.action_button("Vymazat vše").clicked() {
                        self.confirm = false;
                        self.message = "Mažu protokoly…".into();
                        self.saving =
                            Some(event_log::task(|root| event_log::clear(root).map(|_| None)));
                        ui.ctx().request_repaint();
                    }
                });
            }
        });
        section(ui, "Export diagnostiky", |ui| {
            row(ui, "Období", |ui| {
                period_width(ui, &mut self.range, &self.files, FIELD_WIDTH)
            });
            let selection = self.selection.get_or_insert([true; 10]);
            ui.collapsing("Oblasti pro export", |ui| areas(ui, selection));
            settings_ui::hint(
                ui,
                "ZIP obsahuje vybrané události, verzi aplikace a údaje o systému.",
            );
            if !any_area(selection) {
                ui.colored_label(AMBER, "Pro export vyber alespoň jednu oblast.");
            }
            let start = row(ui, "", |ui| {
                if self.export.is_some() {
                    ui.weak("Připravuji ZIP…");
                    return false;
                }
                ui.add_enabled(
                    !self.files.is_empty() && any_area(selection) && self.saving.is_none(),
                    controls::secondary("Exportovat diagnostiku…")
                        .min_size(vec2(FIELD_WIDTH, TEXT_BOX_HEIGHT)),
                )
                .clicked()
            });
            if start {
                let name = format!(
                    "BitWave_Diagnostics_{}.zip",
                    chrono::Local::now().format("%Y-%m-%d_%H%M%S")
                );
                if let Some(mut path) = crate::files::choose_save(&name)
                    && let Ok(root) = crate::vault::root()
                {
                    if path.extension().is_none() {
                        path.set_extension("zip");
                    }
                    let range = self.range;
                    let set = *selection;
                    let (tx, rx) = mpsc::channel();
                    self.export = Some(rx);
                    self.message.clear();
                    let _ =
                        std::thread::Builder::new()
                            .name("log-export".into())
                            .spawn(move || {
                                let _ = tx.send(export(&root, &path, range, set));
                            });
                    ui.ctx().request_repaint();
                }
            }
        });
        section(ui, "Denní soubory", |ui| {
            if self.files.is_empty() {
                ui.weak("Zatím žádné protokoly.");
            }
            for &(d, n) in self.files.iter().rev() {
                ui.horizontal(|ui| {
                    ui.set_min_height(TEXT_BOX_HEIGHT);
                    if ui.link(journal::name(d)).clicked() {
                        selected = Some(d);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(crate::files::size(n));
                    });
                });
            }
        });
        selected
    }
}

fn export(root: &Path, path: &Path, period: Period, set: [bool; 10]) -> io::Result<()> {
    if !any_area(&set)
        || !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    if !parent.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if path.try_exists()? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    // Snapshot only validated rows under the same lock as rotation and clear.
    let mut entries = Vec::new();
    {
        let _g = journal::lock(root)?;
        let dir = journal::folder(root)?;
        let now = journal::today();
        for (d, _) in journal::list(&dir)? {
            if !period.includes(d, now) {
                continue;
            }
            let mut selected = String::new();
            for line in journal::read_day(&dir, d)?.lines() {
                if let Some(area) = line.split('\t').nth(2)
                    && journal::AREAS
                        .iter()
                        .position(|a| *a == area)
                        .is_some_and(|i| set[i])
                {
                    selected.push_str(line);
                    selected.push('\n');
                }
            }
            if !selected.is_empty() {
                entries.push((journal::name(d), selected));
            }
        }
    }
    if entries.is_empty() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let required = entries
        .iter()
        .map(|(_, data)| data.len() as u64)
        .sum::<u64>()
        + journal::MIB;
    if journal::available(parent)? < required {
        return Err(io::ErrorKind::StorageFull.into());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    let mut zip = zip::ZipWriter::new(tmp.as_file_mut());
    let opts = zip::write::SimpleFileOptions::default();
    for (name, data) in &entries {
        zip.start_file(name.as_str(), opts)?;
        zip.write_all(data.as_bytes())?;
    }
    zip.start_file("SystemInfo.json", opts)?;
    serde_json::to_writer_pretty(&mut zip,&serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"architecture":std::env::consts::ARCH,"store":crate::store::EDITION})).map_err(io::Error::other)?;
    zip.finish()?;
    tmp.as_file().sync_all()?;
    {
        use std::io::Read;
        let mut archive = zip::ZipArchive::new(tmp.reopen()?)?;
        if archive.len() != entries.len() + 1 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        for (name, expected) in entries {
            let mut actual = String::new();
            archive.by_name(&name)?.read_to_string(&mut actual)?;
            if actual != expected {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
        let _: serde_json::Value = serde_json::from_reader(archive.by_name("SystemInfo.json")?)
            .map_err(io::Error::other)?;
    }
    // The native save dialog refuses existing files. Also close the race after selection.
    tmp.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(())
}

#[test]
fn logging_zip_limits_days_and_categories() -> io::Result<()> {
    use std::io::Read;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let row = journal::line("Zvuk", "ERROR", "1.0.0", "Chyba zvuku hovoru");
    let now = journal::today();
    journal::append(root, &row, false)?;
    journal::append(
        root,
        &journal::line("Síť", "WARN", "1.0.0", "Chyba místní sítě"),
        false,
    )?;
    journal::append(
        root,
        &row.replacen(&now.to_string(), &now.pred_opt().unwrap().to_string(), 1),
        false,
    )?;
    let mut set = [false; 10];
    set[2] = true;
    let file = root.join("export.zip");
    export(root, &file, Period::Today, set)?;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file)?)?;
    assert_eq!(zip.len(), 2);
    let mut data = String::new();
    zip.by_name(&journal::name(now))?
        .read_to_string(&mut data)?;
    assert_eq!(data, row);
    assert!(zip.by_name("SystemInfo.json").is_ok());
    Ok(())
}

#[test]
fn logging_zip_rejects_empty_unsafe_and_existing_destinations() -> io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let row = journal::line("Zvuk", "ERROR", "1.2.3", "Chyba zvuku hovoru");
    let file = journal::folder(root)?.join(journal::name(journal::today()));
    let mut payload = row.replace("Chyba zvuku hovoru", "token=private");
    payload.push_str(&row);
    std::fs::write(file, payload)?;
    let zip = root.join("result.zip");
    assert!(export(root, &zip, Period::Today, [false; 10]).is_err());
    assert!(export(root, &zip, Period::Yesterday, [true; 10]).is_err());
    assert!(export(root, &root.join("result.txt"), Period::Today, [true; 10]).is_err());
    assert!(
        export(
            root,
            &root.join("missing/result.zip"),
            Period::Today,
            [true; 10]
        )
        .is_err()
    );
    assert!(!zip.exists());
    export(root, &zip, Period::Today, [true; 10])?;
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&zip)?)?;
    let mut data = String::new();
    std::io::Read::read_to_string(&mut archive.by_index(0)?, &mut data)?;
    assert_eq!(data, row);
    drop(archive);
    std::fs::write(&zip, "keep")?;
    assert!(export(root, &zip, Period::Today, [true; 10]).is_err());
    assert_eq!(std::fs::read_to_string(&zip)?, "keep");
    assert_eq!(root.read_dir()?.count(), 3);
    Ok(())
}
#[test]
fn logging_snapshot_export_during_changes() -> io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let row = journal::line("Síť", "WARN", "1.2.3", "Chyba místní sítě");
    journal::append(root, &row, false)?;
    std::thread::scope(|scope| -> io::Result<()> {
        let writer = scope.spawn(|| -> io::Result<()> {
            for _ in 0..30 {
                journal::append(root, &row, false)?;
            }
            Ok(())
        });
        let clean = scope.spawn(|| -> io::Result<()> {
            for _ in 0..5 {
                let _g = journal::lock(root)?;
                journal::clean(&journal::folder(root)?, Policy::default(), journal::today())?;
            }
            Ok(())
        });
        for i in 0..3 {
            let data = event_log::read(root, Period::All, false)?;
            assert_eq!(data, row.repeat(data.lines().count()));
            export(
                root,
                &root.join(format!("snapshot{i}.zip")),
                Period::All,
                [true; 10],
            )?;
        }
        writer.join().unwrap()?;
        clean.join().unwrap()?;
        Ok(())
    })?;
    assert_eq!(event_log::read(root, Period::All, false)?, row.repeat(31));
    Ok(())
}

#[cfg(test)]
impl Options {
    pub(super) fn mock_confirmation(&mut self) {
        let d = journal::today();
        self.files = vec![(d.pred_opt().unwrap(), 4096), (d, 2048)];
        self.proposal = Some(Policy {
            files: 1,
            ..self.policy
        });
        self.impact = Some(journal::Impact {
            removed: vec![d.pred_opt().unwrap()],
            shortened: Vec::new(),
            bytes: 4096,
        });
    }
    pub(super) fn pending(&self) -> bool {
        self.impact.is_some() || self.proposal.is_some()
    }
}
