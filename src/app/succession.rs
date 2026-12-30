use super::*;
use crate::net::{
    history::History,
    membership,
    succession::{self, Plan, Request},
    witnesses::approval,
};
use anyhow::{Result, ensure};
use std::path::PathBuf;
use zeroize::Zeroizing;

#[derive(Default)]
pub(super) struct Wizard {
    code: String,
    plan: Option<Plan>,
    external: Option<Request>,
    personal: bool,
    retain: bool,
    checked: bool,
    password: Zeroizing<String>,
    repeat: Zeroizing<String>,
    note: String,
    error: String,
    finished: bool,
    distributed: bool,
    protection: Protection,
    activation: Option<std::thread::JoinHandle<(Result<String>, Option<Plan>)>>,
}
fn file(save: bool) -> Option<PathBuf> {
    super::identity::choose_file(if save { 6 } else { 5 })
}
fn password(ui: &mut Ui, pass: &mut String) {
    settings_ui::password(ui, pass, "Heslo souboru", "Nejméně 12 znaků");
}
impl Wizard {
    pub fn show(&mut self, ui: &mut Ui, connected: bool, h: &mut History) {
        settings_ui::heading(ui, "Zabezpečení a obnova správy");
        if self
            .activation
            .as_ref()
            .is_some_and(|job| !job.is_finished())
        {
            ui.spinner();
            ui.strong("Ověřuji distribuovanou správu…");
            ui.label("Po zmrazení následuje prodleva nejméně 18 s. Cílové uzly musí před aktivací potvrdit úplný snímek zákazů. Do potvrzení kvórem se na odvolání původního zařízení nespoléhej.");
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
            return;
        }
        if let Some(job) = self.activation.take() {
            let (result, plan) = job
                .join()
                .unwrap_or_else(|_| (Err(anyhow::anyhow!("Přerušení aktivace.")), None));
            if result.is_err() && !succession::pending(&self.code) {
                self.plan = plan;
            }
            match result {
                Ok(code) => {
                    h.remember(code.clone(), None, None);
                    *self = Self {
                        code,
                        finished: true,
                        ..Default::default()
                    };
                    if let Some(error) = &h.error {
                        self.error = format!("Ulož certifikát. Seznam se neuložil. {error}");
                    }
                }
                Err(e) => {
                    self.error = format!("Aktivace nebyla potvrzena. {e:#}");
                    self.note.clear();
                }
            }
        }
        if connected {
            ui.label("Nejdřív opusť všechny místnosti. Místní kopie ponech uložené.");
            return;
        }
        let result = if let Some(r) = &mut self.external {
            ui.label("Potvrzení na samostatném zařízení");
            let res = review(
                ui,
                r,
                &mut self.password,
                &mut self.checked,
                &mut self.note,
                true,
            );
            if ui.action_button("Zavřít žádost").clicked() {
                *self = Default::default();
            }
            res
        } else if self.plan.is_some() {
            self.steps(ui, h)
        } else {
            self.choose(ui, h)
        };
        if let Err(e) = result {
            self.error = format!("{e:#}");
            self.note.clear();
        }
        if !self.note.is_empty() {
            ui.colored_label(swatch().accent, &self.note);
        }
        if !self.error.is_empty() {
            ui.colored_label(ROSE, &self.error);
            if ui.link("Zavřít upozornění").clicked() {
                self.error.clear();
            }
        }
    }
    fn choose(&mut self, ui: &mut Ui, h: &mut History) -> Result<()> {
        if self.finished {
            ui.colored_label(swatch().accent, "Nová správa je aktivní na tomto zařízení.");
            ui.label("Ulož aktuální veřejný certifikát odděleně od klíčů. Předej ho členům bezpečnou cestou. Původní klienti nezjistí změnu, dokud ji nepřijmou.");
            if ui.action_button("Uložit aktuální certifikát…").clicked()
                && let Some(p) = file(true)
            {
                succession::export_invite(&self.code, &p)?;
                self.note = "Certifikát je uložený. Místnost můžeš znovu otevřít.".into();
                self.finished = false;
            }
            return Ok(());
        }
        ui.label("Před ztrátou počítače nastav obnovu a zálohuj identitu. Pro návrat na novém počítači nejdřív obnov identitu na kartě Záloha.");
        if ui
            .action_button("Otevřít žádost o podpis od vlastníka…")
            .clicked()
            && let Some(p) = file(false)
        {
            self.external = Some(Request::read(&p)?);
            self.checked = false;
            self.note.clear();
            self.error.clear();
            return Ok(());
        }
        ui.separator();
        ui.strong("Vyber uloženou místnost nebo načti aktuální certifikát");
        for s in h.entries.iter().filter(|s| membership::required(&s.code)) {
            if ui
                .selectable_label(
                    s.code == self.code,
                    format!("{} · generace {}", s.title, succession::epoch(&s.code)),
                )
                .clicked()
            {
                self.code = s.code.clone();
                self.note.clear();
                self.error.clear();
            }
        }
        if ui.action_button("Načíst certifikát místnosti…").clicked()
            && let Some(p) = file(false)
        {
            self.code = succession::read_invite(&p)?;
            self.note = "Certifikát načten. Ověř celý otisk místnosti s vlastníkem.".into();
        }
        ui.add(
            TextEdit::singleline(&mut self.code)
                .desired_width(f32::INFINITY)
                .char_limit(succession::MAX_CODE)
                .hint_text("Aktuální pozvánka"),
        );
        if !membership::required(&self.code) {
            return Ok(());
        }
        if self.protection.code != self.code {
            self.protection = Protection {
                code: self.code.clone(),
                ..Default::default()
            };
        }
        if succession::pending(&self.code) {
            ui.colored_label(ROSE,"Nedokončená aktivace. Dokud kvórum nepotvrdí zmrazení, původní vlastník může stále spravovat místnost.");
            if ui.action_button("Pokračovat v aktivaci").clicked() {
                let code = self.code.clone();
                self.activation = Some(std::thread::spawn(move || {
                    (succession::complete_pending(&code), None)
                }));
            }
            if crate::net::witnesses::group(&self.code).is_some() {
                ui.label("Pokud správu mezitím obnovilo jiné zařízení, načti výše jeho certifikát a nezávisle ověř oba otisky. Přijetím zrušíš místní neúspěšný pokus.");
                ui.label(succession::fingerprints(&self.code)?);
                if ui
                    .action_button("Přijmout jinou obnovu potvrzenou kvórem")
                    .clicked()
                {
                    let code = self.code.clone();
                    self.activation = Some(std::thread::spawn(move || {
                        (succession::accept(&code), None)
                    }));
                }
            }
            return Ok(());
        }
        let generation = succession::epoch(&self.code);
        ui.label(format!("Generace v zadané pozvánce {generation}"));
        ui.label(succession::fingerprints(&self.code)?);
        if let Some(nodes) = crate::net::witnesses::group(&self.code) {
            ui.strong("Distribuovaná ochrana · 3 ze 4");
            ui.collapsing("Ověřovatelé v certifikátu", |ui| {
                ui.label(nodes);
            });
        }
        if generation > 0 {
            ui.collapsing(
                "Ochrana převzatých zákazů a schvalovací klíče",
                |ui| self.protection.show(ui, &mut self.note),
            )
            .body_returned
            .transpose()?;
        }
        if generation > 0 {
            ui.label("Před přijetím ověř oba otisky s vlastníkem jinou cestou. Přijetí rozhodnutí konfliktu nahradí předchozí větev.");
        }
        if ui
            .action_button(if generation == 0 {
                "Nastavit obnovu…"
            } else {
                "Obnovit správu nebo vyměnit klíče…"
            })
            .clicked()
        {
            self.plan = Some(Plan::begin(&self.code)?);
            self.distributed = self.plan.as_ref().is_some_and(Plan::distributed);
            self.retain = false;
            self.personal = false;
            self.password = Default::default();
            self.repeat = Default::default();
            self.error.clear();
            self.note.clear();
            self.checked = false;
        }
        if generation > 0 {
            if ui.action_button("Uložit veřejný certifikát…").clicked()
                && let Some(p) = file(true)
            {
                succession::export_invite(&self.code, &p)?;
                self.note = "Certifikát uložen.".into();
            }
            if ui
                .action_button("Přijmout ověřený certifikát jako člen")
                .clicked()
            {
                let updated = succession::accept(&self.code)?;
                h.remember(updated.clone(), None, None);
                self.code = updated;
                if let Some(error) = &h.error {
                    anyhow::bail!("Správa je uložená, zápis seznamu selhal. {error}");
                }
                self.note = "Nová správa uložena. Připoj se přes uloženou místnost.".into();
            }
        }
        ui.separator();
        ui.strong("Kontrola klíčů a předání stavu");
        ui.label("Snímek obsahuje podepsaná pravidla a seznam zařízení. Neobsahuje klíče pro vstup, historii zpráv ani soukromé poznámky. Předávej ho pouze ověřenému vlastníkovi.");
        password(ui, &mut self.password);
        if ui.action_button("Ověřit obnovovací klíč…").clicked()
            && let Some(p) = file(false)
        {
            let fp = succession::inspect_key(&self.code, &p, &std::mem::take(&mut self.password))?;
            self.note = format!("Platný obnovovací klíč · {fp}");
        }
        settings_ui::password(
            ui,
            &mut self.repeat,
            "Potvrzení pro uložení snímku",
            "Zopakuj heslo",
        );
        if ui.action_button("Uložit šifrovaný snímek stavu…").clicked() {
            ensure!(self.repeat == self.password, "Hesla se neshodují.");
            if let Some(p) = file(true) {
                self.repeat = Default::default();
                succession::export_state(&self.code, &p, &std::mem::take(&mut self.password))?;
                self.note = "Snímek uložen.".into();
            }
        }
        Ok(())
    }
    fn steps(&mut self, ui: &mut Ui, h: &mut History) -> Result<()> {
        if ui.action_button("Zrušit přípravu").clicked() {
            *self = Default::default();
            return Ok(());
        }
        let plan = self.plan.as_mut().unwrap();
        ui.label(plan.summary());
        if plan.conflicting() {
            ui.colored_label(ROSE,"Konflikt správy. Rozhodnutí nahradí obě větve. Použij klíče poslední společné generace.");
        }
        if plan.request.is_none() {
            ui.separator();
            ui.strong("1. Ověř členství a pravidla");
            if plan.supports_distributed() && plan.count() == 0 {
                if plan.distributed() {
                    ui.strong("Distribuovaná ochrana je povinná.");
                } else {
                    ui.checkbox(
                        &mut self.distributed,
                        "Zapnout distribuovanou ochranu (3 ze 4)",
                    );
                }
                if self.distributed {
                    self.retain = false;
                    self.personal = false;
                    ui.label("Vlož čtyři řádky z contact.txt, každý z jiného ověřovatele. Všechny klíče a adresy ověř samostatně. Uzly uvidí registr zařízení, role a veřejné příkazy moderace.");
                    ui.add(
                        TextEdit::multiline(&mut plan.validators)
                            .desired_rows(4)
                            .desired_width(f32::INFINITY)
                            .char_limit(1024),
                    );
                    if plan.needs_guardians() {
                        ui.strong("Tři nezávislí schvalovatelé zákazů");
                        ui.label("Každý držitel vytvoří svůj vlastní klíč v přehledu obnovy pod Ochranou převzatých zákazů. Zde vlož jen tři veřejné kontakty. Zkontroluj jejich otisky a oddělenou správu.");
                        ui.add(
                            TextEdit::multiline(&mut plan.guardians)
                                .desired_rows(3)
                                .desired_width(f32::INFINITY)
                                .char_limit(1024),
                        );
                    }
                    ui.colored_label(ROSE,"Aktivace nebo výměna sady vyžaduje všechny tři původní klíče. Bez tří dostupných uzlů nelze správu obnovit ani vypnout ochranu. Ostatní zařízení bude nutné schválit znovu.");
                } else {
                    plan.validators.clear();
                }
            } else if !plan.supports_distributed() {
                ui.label("Pro zapnutí distribuované ochrany nejdřív aktivuj běžnou sadu tří obnovovacích klíčů bez konfliktu.");
            }
            if plan.damaged() || !plan.has_state() || plan.conflicting() {
                ui.colored_label(ROSE,"Chybí úplný důvěryhodný stav. Oprávnění musíš ověřit jednotlivě. Omezení z nedostupných kopií nelze zaručit. Při poškození nebo konfliktu zůstanou převzaté zákazy vstupu v platnosti až do ručního zrušení.");
            }
            if plan.changing_owner() {
                ui.colored_label(ROSE,"Přihlášený profil není původní vlastník. Pro obnovu stejného profilu nejdřív načti jeho zálohu.");
                ui.checkbox(&mut plan.transfer,"Chci předat vlastnictví tomuto profilu. Potřebuji všechny tři klíče a souhlas původního profilu.");
                if !plan.transfer {
                    return Ok(());
                }
            }
            ui.label("Při krádeži nebo nejistotě nech vstup uzavřený. Schválená zařízení a přidělené role bude nutné potvrdit znovu. Přenesou se dostupné ověřené zákazy.");
            if plan.has_state() {
                ui.collapsing("Profily, role a otisky zařízení", |ui| {
                    if let Ok(rows) = plan.members() {
                        for row in rows {
                            ui.label(row);
                            ui.separator();
                        }
                    }
                });
                if !self.distributed
                    && !plan.conflicting()
                    && !plan.changing_owner()
                    && !plan.damaged()
                {
                    ui.checkbox(&mut self.retain,"Ověřil jsem aktuálnost a důvěryhodnost všech zařízení a rolí. Převzít jejich oprávnění.");
                }
            }
            ui.collapsing(
                "Načíst šifrovaný snímek od člena",
                |ui| -> Result<()> {
                    password(ui, &mut self.password);
                    if ui.action_button("Načíst stav…").clicked()
                        && let Some(path) = file(false)
                    {
                        plan.import_state(&path, &std::mem::take(&mut self.password))?;
                        self.retain = false;
                        self.note = "Stav načten. Zkontroluj oprávnění.".into();
                    }
                    Ok(())
                },
            )
            .body_returned
            .transpose()?;
            ui.separator();
            ui.strong("2. Ulož náhradní sadu pro příští obnovu");
            ui.label("Každý klíč ulož do jiného umístění a hesla uschovej zvlášť. Při zrušení přípravy zůstanou vytvořené soubory neaktivní.");
            if plan.count() == 0 && !self.distributed {
                ui.radio_value(
                    &mut self.personal,
                    false,
                    "Dva ze tří klíčů a identita vlastníka",
                );
                ui.radio_value(
                    &mut self.personal,
                    true,
                    "Osobní obnova jedním klíčem a identitou vlastníka",
                );
            }
            let n = if self.personal { 1 } else { 3 };
            if plan.count() < n {
                password(ui, &mut self.password);
                settings_ui::password(ui, &mut self.repeat, "Potvrdit heslo", "Zopakuj heslo");
                if ui
                    .action_button(format!("Uložit a ověřit klíč {} z {n}…", plan.count() + 1))
                    .clicked()
                {
                    ensure!(self.password == self.repeat, "Hesla se neshodují.");
                    if let Some(path) = file(true) {
                        self.repeat = Default::default();
                        if self.distributed {
                            plan.check_contacts()?;
                        }
                        plan.add_key(&path, &std::mem::take(&mut self.password))?;
                        self.note = "Soubor byl uložen a ověřen.".into();
                        self.error.clear();
                    }
                }
            } else if ui.action_button("Připravit rozhodnutí").clicked() {
                ensure!(
                    !self.distributed || !plan.validators.trim().is_empty(),
                    "Nejdřív vlož všechny čtyři kontakty."
                );
                plan.prepare(self.retain)?;
                self.checked = false;
                self.note.clear();
                self.error.clear();
            }
            return Ok(());
        }
        ui.separator();
        ui.strong("3. Potvrď nové zařízení");
        let (have, need) = plan.approvals();
        let migrate = plan.migrating();
        if !migrate {
            ui.label(format!("Potvrzení původních klíčů {have} z {need}"));
        }
        let req = plan.request.as_mut().unwrap();
        if migrate {
            ui.label(req.description());
        } else {
            review(
                ui,
                req,
                &mut self.password,
                &mut self.checked,
                &mut self.note,
                false,
            )?;
            if ui.action_button("Připojit podepsané rozhodnutí…").clicked()
                && let Some(p) = file(false)
            {
                req.merge(&p)?;
                self.note = "Podpisy byly zkontrolovány.".into();
            }
        }
        if self.distributed {
            ui.colored_label(ROSE,"Po zmrazení uchovej toto zařízení i jeho místní data až do dokončení. Jejich ztráta může trvale znemožnit převzetí správy.");
        }
        ui.colored_label(ROSE,"Aktivace vymění klíč místnosti. Staré zařízení a původní sada přestanou platit u členů, kteří přijali změnu.");
        if migrate {
            ui.checkbox(
                &mut self.checked,
                if self.retain {
                    "Mám bezpečně uloženou novou sadu a zálohu identity."
                } else {
                    "Mám novou sadu i zálohu identity. Potvrzuji odebrání přístupů a rolí ostatním členům."
                },
            );
        }
        if ui
            .add_enabled(
                self.checked && (migrate || have >= need),
                settings_ui::primary("Aktivovat novou správu"),
            )
            .clicked()
        {
            if self.distributed {
                let plan = self.plan.take().unwrap();
                self.activation = Some(std::thread::spawn(move || (plan.finish(), Some(plan))));
                return Ok(());
            }
            let code = plan.finish()?;
            h.remember(code.clone(), None, None);
            *self = Self {
                code,
                finished: true,
                ..Default::default()
            };
            if let Some(e) = &h.error {
                self.error = format!(
                    "Správa je aktivní, ale seznam místností se neuložil. Ulož certifikát. {e}"
                );
            }
        }
        Ok(())
    }
}
fn review(
    ui: &mut Ui,
    r: &mut Request,
    pass: &mut Zeroizing<String>,
    checked: &mut bool,
    note: &mut String,
    external: bool,
) -> Result<()> {
    ui.label(r.description());
    ui.checkbox(
        checked,
        "Ověřil jsem všechny otisky nezávislou cestou a nepotvrdil jiné převzetí stejné generace.",
    );
    if *checked {
        password(ui, pass);
        if ui.action_button("Potvrdit původním klíčem…").clicked()
            && let Some(p) = file(false)
        {
            r.approve(&p, &std::mem::take(pass))?;
            *note = "Potvrzení připojeno.".into();
        }
        if external
            && ui
                .action_button("Potvrdit předání z původního profilu")
                .clicked()
        {
            r.consent()?;
            *note = "Původní profil potvrdil předání.".into();
        }
    }
    if ui
        .action_button(if external {
            "Uložit odpověď…"
        } else {
            "Uložit žádost pro dalšího držitele…"
        })
        .clicked()
        && let Some(p) = file(true)
    {
        r.write(&p)?;
        *note = "Žádost s podpisy je uložená.".into();
    }
    Ok(())
}

#[derive(Default)]
struct Protection {
    code: String,
    contact: String,
    replacements: String,
    password: Zeroizing<String>,
    repeat: Zeroizing<String>,
    list: Option<approval::List>,
    decision: Option<approval::Decision>,
    checked: bool,
    job: Option<std::thread::JoinHandle<Result<Option<approval::List>>>>,
}
impl Protection {
    fn show(&mut self, ui: &mut Ui, note: &mut String) -> Result<()> {
        if self.job.as_ref().is_some_and(|j| !j.is_finished()) {
            ui.spinner();
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
            return Ok(());
        }
        if let Some(job) = self.job.take() {
            self.list = job
                .join()
                .map_err(|_| anyhow::anyhow!("Ověření se přerušilo."))??;
            if self.list.is_none() {
                self.decision = None;
                *note="Kvórum změnu potvrdilo. Před novým přijetím zrušeného člena ještě povol jeho žádost ve správě členství.".into();
            }
        }
        ui.label("O předčasném zrušení převzatých omezení rozhodují dva ze tří držitelů spolu s vlastníkem a kvórem. Každý držitel vytvoří klíč na vlastním zařízení. Soukromý soubor nikomu nepředávej.");
        ui.collapsing(
            "Vytvořit samostatný schvalovací klíč",
            |ui| -> Result<()> {
                password(ui, &mut self.password);
                settings_ui::password(ui, &mut self.repeat, "Potvrdit heslo", "Zopakuj heslo");
                if ui.action_button("Uložit soukromý klíč…").clicked() {
                    ensure!(self.repeat == self.password, "Hesla se neshodují.");
                    if let Some(p) = file(true) {
                        self.repeat = Default::default();
                        self.contact =
                            approval::create(&self.code, &p, &std::mem::take(&mut self.password))?;
                    }
                }
                if !self.contact.is_empty() {
                    ui.label("Vlastníkovi pošli jen tento veřejný kontakt");
                    ui.add(TextEdit::multiline(&mut self.contact.as_str()).desired_rows(3));
                    if ui.action_button("Kopírovat veřejný kontakt").clicked() {
                        ui.ctx().copy_text(self.contact.clone());
                    }
                }
                Ok(())
            },
        )
        .body_returned
        .transpose()?;
        if let Some(d) = &mut self.decision {
            ui.label(d.description()?);
            if ui.action_button("Uložit žádost se souhlasy…").clicked()
                && let Some(p) = file(true)
            {
                d.save(&p)?;
                *note = "Soubor žádosti je uložen. Sdílej ho jen s účastníky schvalování.".into();
            }
            if ui.action_button("Připojit další souhlas…").clicked()
                && let Some(p) = file(false)
            {
                d.merge(&self.code, &p)?;
            }
            ui.checkbox(
                &mut self.checked,
                "Ověřil jsem místnost, účel a otisk této žádosti.",
            );
            if self.checked {
                password(ui, &mut self.password);
                if ui
                    .action_button("Podepsat vlastním schvalovacím klíčem…")
                    .clicked()
                    && let Some(p) = file(false)
                {
                    d.approve(&p, &std::mem::take(&mut self.password))?;
                    *note = "Podepsáno. Ulož žádost se souhlasy a předej ji vlastníkovi.".into();
                }
                if ui.action_button("Jako vlastník předložit kvóru").clicked() {
                    let code = self.code.clone();
                    let d = d.clone();
                    self.job = Some(std::thread::spawn(move || {
                        d.submit(&code)?;
                        Ok(None)
                    }));
                }
            }
            if ui.action_button("Zavřít žádost o změnu ochrany").clicked() {
                self.decision = None;
                self.password = Default::default();
                self.checked = false;
            }
            return Ok(());
        }
        if ui.action_button("Načíst žádost o změnu ochrany…").clicked()
            && let Some(p) = file(false)
        {
            self.decision = Some(approval::Decision::read(&self.code, &p)?);
            self.checked = false;
        }
        if ui
            .action_button("Jako vlastník načíst převzatá omezení")
            .clicked()
        {
            let code = self.code.clone();
            self.job = Some(std::thread::spawn(move || {
                approval::List::load(&code).map(Some)
            }));
        }
        if let Some(list) = &self.list {
            ui.label(list.description());
            for (i, text) in list.rows().iter().enumerate() {
                ui.push_id(i, |ui| -> Result<()> {
                    ui.label(text);
                    if ui.action_button("Připravit žádost o zrušení").clicked() {
                        self.checked = false;
                        self.decision = Some(list.request(&self.code, Some(i), "")?);
                    }
                    Ok(())
                })
                .inner?;
            }
            ui.label("Pro výměnu schvalovatelů vlož tři nové veřejné kontakty. Výměnu schvalují dosavadní držitelé.");
            ui.add(
                TextEdit::multiline(&mut self.replacements)
                    .desired_rows(3)
                    .char_limit(1024),
            );
            if ui.action_button("Připravit výměnu schvalovatelů").clicked() {
                self.checked = false;
                self.decision = Some(list.request(&self.code, None, &self.replacements)?);
            }
        }
        Ok(())
    }
}
