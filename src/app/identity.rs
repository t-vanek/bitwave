use super::*;
use crate::net::{
    archive::Hash,
    identity::{self, View, fingerprint, short},
};
use std::{os::windows::ffi::OsStringExt, path::PathBuf};
use zeroize::Zeroizing;

unsafe extern "C" {
    fn wr_identity_file(buf: *mut u16, len: u32, save: i32) -> i32;
}
fn choose(save: bool) -> Option<PathBuf> {
    choose_file(save.into())
}
pub(super) fn choose_file(mode: i32) -> Option<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    // SAFETY: the dialog is synchronous and the buffer length is in UTF-16 units.
    if unsafe { wr_identity_file(buffer.as_mut_ptr(), buffer.len() as u32, mode) } == 0 {
        return None;
    }
    let end = buffer.iter().position(|v| *v == 0)?;
    Some(std::ffi::OsString::from_wide(&buffer[..end]).into())
}
enum Change {
    Save(PathBuf, Zeroizing<String>),
    Restore(PathBuf, Zeroizing<String>),
    Remove(Option<Hash>, Hash),
    Revoke(Hash, Hash),
}
impl Change {
    fn label(&self) -> &'static str {
        match self {
            Self::Save(..) => "Uložit zálohu identity",
            Self::Restore(..) => "Obnovit identitu",
            Self::Remove(..) => "Odstranit klíče identity",
            Self::Revoke(..) => "Odvolat zařízení",
        }
    }
    fn apply(self, app: &mut BitWave) {
        let offline = !app.any_session();
        if offline && matches!(self, Self::Restore(..) | Self::Remove(..)) {
            app.close_social();
        }
        let s = &mut app.identity;
        match self {
            Self::Save(path, pass) => s.result(identity::backup(&path, &pass), |s, n| {
                s.reload();
                s.message = format!("Záloha je uložená. Počet místností {n}.");
            }),
            Self::Restore(path, pass) if offline => {
                s.result(identity::recover(&path, &pass), |s, n| {
                    s.reload();
                    s.message = format!("Identita obnovena. Počet přidaných místností {n}.");
                })
            }
            Self::Remove(room, key) if offline => s.result(identity::remove(room, key), |s, _| {
                s.reload();
                s.message = "Odstranění dokončeno.".into();
            }),
            Self::Revoke(room, key) if app.ledger.room == room => {
                if !app
                    .session
                    .as_ref()
                    .is_some_and(|session| session.tx.try_send(Input::Revoke(key)).is_ok())
                {
                    s.error = "Odvolání se nepodařilo odeslat.".into();
                }
            }
            _ => s.error = "Stav místnosti se změnil. Zopakuj akci.".into(),
        }
    }
}
#[derive(Default)]
pub(super) struct Panel {
    change: Option<Change>,
    view: View,
    page: usize,
    erase_profile: bool,
    proof: String,
    verified: Option<[Hash; 2]>,
    message: String,
    error: String,
    password: Zeroizing<String>,
    confirm: Zeroizing<String>,
    remove: Option<Hash>,
    trust: Option<Hash>,
    revoke: Option<Hash>,
}
impl Panel {
    pub(super) fn updating(&self) -> bool {
        self.change.is_some()
    }
    pub fn reload(&mut self) {
        if cfg!(test) {
            return;
        }
        self.error.clear();
        match crate::net::archive::migrate().and_then(|_| identity::view()) {
            Ok(view) => {
                self.view = view;
                self.erase_profile = false;
                self.remove = None;
            }
            Err(e) => self.error = format!("Identity nelze načíst. {e}"),
        }
    }
    fn result<T>(&mut self, result: anyhow::Result<T>, ok: impl FnOnce(&mut Self, T)) {
        self.message.clear();
        self.error.clear();
        match result {
            Ok(value) => ok(self, value),
            Err(e) => self.error = e.to_string(),
        }
    }
    fn identities(&mut self, ui: &mut Ui, connected: bool) {
        settings_ui::heading(ui, "Veřejný klíč");
        ui.label("Ve všech místnostech používáš stejný veřejný klíč. Ostatní tě podle něj poznají i pod jinou přezdívkou a při návštěvě bez ukládání.");
        let Some(key) = self.view.public else {
            ui.colored_label(swatch().accent,"Identita vznikne při prvním připojení. Dřívější identitu můžeš předtím obnovit na kartě Záloha.");
            return;
        };
        ui.add_space(10.);
        ui.horizontal_wrapped(|ui| {
            ui.monospace(fingerprint(&key));
            if ui.button("Kopírovat veřejný klíč").clicked() {
                ui.ctx().copy_text(fingerprint(&key));
                self.message = "Veřejný klíč je ve schránce.".into();
            }
        });
        if let Some(fp) = self.view.hybrid {
            ui.colored_label(
                swatch().accent,
                "Ed25519 + ML-DSA-65 · společný bezpečnostní otisk",
            );
            ui.horizontal_wrapped(|ui| {
                ui.monospace(fingerprint(&fp));
                if ui.button("Kopírovat otisk").clicked() {
                    ui.ctx().copy_text(fingerprint(&fp));
                }
            });
            ui.label("Po aktualizaci vytvoř novou zálohu identity a přenes ji na druhý počítač před jeho prvním připojením.");
        } else {
            ui.label("Při připojení nebo vytvoření zálohy doplním ML-DSA-65. Pokud už jsi přešel na novou verzi jinde, nejprve obnov její zálohu.");
        }
        ui.label("Přezdívku upravíš v nastavení konkrétní místnosti. Zapomenutí místnosti identitu nesmaže.");
        let mut erase = None;
        ui.add_space(10.);
        for item in &self.view.items {
            ui.push_id(item.room, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(swatch().text, &item.title);
                    ui.label(format!("Toto zařízení  ·  {}", short(&item.device)));
                    if let Some(old) = item.legacy {
                        ui.label(format!("Starší podpisy  ·  {}", short(&old)))
                            .on_hover_text(fingerprint(&old));
                        if ui
                            .add_enabled(!connected, Button::new("Odstranit starý klíč"))
                            .clicked()
                        {
                            self.remove = Some(item.room);
                            self.erase_profile = false;
                        }
                    }
                });
                if self.remove == Some(item.room)
                    && let Some(old) = item.legacy
                {
                    ui.colored_label(
                        ROSE,
                        "Ztratíš možnost měnit dřívější zprávy v této místnosti.",
                    );
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Zrušit").clicked() {
                            self.remove = None;
                        }
                        if ui
                            .add_enabled(!connected, Button::new("Potvrdit odstranění"))
                            .clicked()
                        {
                            erase = Some((Some(item.room), old));
                        }
                    });
                }
            });
        }
        ui.separator();
        if ui
            .add_enabled(
                !connected,
                Button::new(RichText::new("Odstranit identitu…").color(ROSE)),
            )
            .on_disabled_hover_text("Nejdřív opusť místnost.")
            .clicked()
        {
            self.erase_profile = true;
            self.remove = None;
        }
        if self.erase_profile {
            ui.colored_label(ROSE,"Odstraníš společný klíč, všechny starší klíče a ověřené kontakty. Bez zálohy změnu nelze vrátit. Nejdřív musíš zapomenout všechny místnosti.");
            ui.horizontal_wrapped(|ui| {
                if ui.button("Zrušit").clicked() {
                    self.erase_profile = false;
                }
                if ui
                    .add_enabled(!connected, Button::new("Trvale odstranit identitu"))
                    .clicked()
                {
                    erase = Some((None, key));
                }
            });
        }
        if let Some((room, key)) = erase {
            self.change = Some(Change::Remove(room, key));
            self.erase_profile = false;
            self.remove = None;
        }
    }
    fn proofs(&mut self, ui: &mut Ui) {
        ui.label("Ověř propojení dvou klíčů pomocí dříve přijatého důkazu.");
        if ui
            .add(
                TextEdit::multiline(&mut self.proof)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .char_limit(500)
                    .hint_text("Vlož důkaz o propojení identit…"),
            )
            .changed()
        {
            self.verified = None;
            self.message.clear();
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Ověřit oba podpisy").clicked() {
                self.verified = None;
                self.result(identity::verify_proof(&self.proof), |s, keys| {
                    s.verified = Some(keys)
                });
            }
            if ui
                .add_enabled(!self.proof.is_empty(), Button::new("Kopírovat důkaz"))
                .clicked()
            {
                ui.ctx().copy_text(self.proof.clone());
            }
            if ui.button("Vyčistit").clicked() {
                self.proof.clear();
                self.verified = None;
                self.message.clear();
                self.error.clear();
            }
        });
        if let Some(keys) = self.verified {
            ui.colored_label(
                swatch().accent,
                "Oba klíče podepsaly stejný důkaz. Porovnej je s klíči kontaktů.",
            );
            for key in keys {
                ui.horizontal_wrapped(|ui| {
                    ui.monospace(fingerprint(&key));
                    if let Some((_, label)) =
                        self.view.contacts.iter().find(|((_, k), _)| k == &key)
                    {
                        ui.label(label);
                    }
                });
            }
        }
    }
    fn backup(&mut self, ui: &mut Ui, connected: bool) {
        ui.label("Šifrovaná záloha obsahuje klíče Ed25519 a ML-DSA-65, starší podpisové klíče a ověřené kontakty. Zprávy, pozvánky ani soukromé klíče zařízení se nezálohují. Heslo si uschovej odděleně.");
        ui.add(
            TextEdit::singleline(&mut *self.password)
                .password(true)
                .hint_text("Heslo · alespoň 12 znaků")
                .desired_width(390.)
                .char_limit(256),
        );
        ui.add(
            TextEdit::singleline(&mut *self.confirm)
                .password(true)
                .hint_text("Zopakuj heslo pro vytvoření zálohy")
                .desired_width(390.)
                .char_limit(256),
        );
        ui.horizontal_wrapped(|ui| {
            let valid = self.password.chars().count() >= 12;
            if ui
                .add_enabled(
                    valid && self.password == self.confirm && self.view.public.is_some(),
                    Button::new("Uložit zálohu…"),
                )
                .clicked()
                && let Some(file) = choose(true)
            {
                self.change = Some(Change::Save(file, std::mem::take(&mut self.password)));
                self.confirm = Default::default();
            }
            if ui
                .add_enabled(valid && !connected, Button::new("Obnovit ze souboru…"))
                .on_disabled_hover_text("Opusť místnost a zadej heslo do prvního pole.")
                .clicked()
                && let Some(file) = choose(false)
            {
                self.change = Some(Change::Restore(file, std::mem::take(&mut self.password)));
                self.confirm = Default::default();
            }
        });
        ui.label("Zálohu obnov před prvním připojením nebo ji sluč se stejnou identitou. Stávající klíče se nepřepíšou. Při ztrátě zálohy i původního počítače nelze vlastnictví obnovit.");
    }
}
impl BitWave {
    pub(super) fn identity_ui(&mut self, ui: &mut Ui) {
        let connected = self.any_session();
        let s = &mut self.identity;
        ui.horizontal_wrapped(|ui| {
            for (i, label) in [
                "Moje identita",
                "Důkazy",
                "Kontakty a zařízení",
                "Historie",
                "Záloha",
            ]
            .iter()
            .enumerate()
            {
                if ui
                    .selectable_label(
                        s.page == i,
                        RichText::new(*label).color(if s.page == i {
                            swatch().accent
                        } else {
                            swatch().text
                        }),
                    )
                    .clicked()
                {
                    s.page = i;
                    s.message.clear();
                    s.error.clear();
                    s.trust = None;
                    s.remove = None;
                    s.erase_profile = false;
                    s.revoke = None;
                    s.password = Default::default();
                    s.confirm = Default::default();
                }
            }
        });
        settings_ui::card(ui, |ui| {
            let l = &self.ledger;
            if s.page == 0 {
                s.identities(ui, connected);
            } else if s.page == 1 {
                s.proofs(ui);
            } else if s.page == 4 {
                s.backup(ui, connected);
            } else if self.me.is_none() || l.own == [0; 32] {
                ui.label("Připoj se k místnosti pro zobrazení jejích údajů.");
            } else if s.page == 3 {
                ui.label(
                    RichText::new("Podepsaná historie místnosti")
                        .color(swatch().text)
                        .size(17.),
                );
                ui.label(format!("Události   {}         Konce větví   {}         Čekající   {}         Konflikty   {}",l.events,l.heads,l.missing,l.conflicts));
                ui.label(format!(
                    "Zprávy s ověřeným záznamem v grafu   {} / {}",
                    l.confirmed, l.records
                ));
                ui.label(format!(
                "Aktivní události   {}         Uzavřené segmenty   {}         V segmentech   {}",
                l.events - l.archived,
                l.archived / crate::net::archive::dag::BLOCK,
                l.archived
            ));
                if l.wait_for_trust {
                    ui.colored_label(ROSE,"Cizí archiv Ed25519 čeká na ověření kontaktu, který ho předává. Porovnejte celý otisk obou klíčů.");
                }
                if l.persistent {
                    ui.label("Automatická kompakce po 4 096 událostech. Podepsané záznamy se ukládají na disk.");
                } else {
                    ui.label("Návštěva bez ukládání. Celá historie zůstává jen v paměti.");
                }
                ui.label(format!(
                    "Ed25519 + ML-DSA-65   {}     Archiv s Ed25519   {}",
                    l.events - l.classical,
                    l.classical
                ));
                ui.label("Otisk konců větví");
                ui.monospace(fingerprint(&l.checkpoint));
                ui.label("Po dokončení synchronizace mají členové se stejným grafem stejný otisk. Starší zprávy z verze 0.25 mají vlastní podpisy a nemusejí být v grafu.");
                if l.edits > 0 {
                    ui.colored_label(ROSE, format!("Souběžné úpravy u {} zpráv. Při shodné revizi rozhodl otisk. Další úprava konflikt uzavře.",l.edits));
                }
                if l.remaining > 0 {
                    ui.colored_label(
                        swatch().accent,
                        format!(
                            "Ověřuji historii. Zbývá přenést přibližně {} událostí.",
                            l.remaining
                        ),
                    );
                }
                if l.older {
                    ui.colored_label(
                    ROSE,
                    "Starší klient má omezenou historii. Pro delší graf potřebuje verzi 0.27.0 nebo novější.",
                );
                }
                if let Some(n) = l.repairing {
                    ui.colored_label(ROSE,format!("Obnovuji poškozený archiv. Zbývá {} záznamů, poté proběhne kontrola podpisů.",n));
                }
                if l.failed {
                    ui.colored_label(ROSE, "Zápis na disk selhal. Podepisování je pozastaveno.");
                }
                if l.conflicts > 0 {
                    ui.colored_label(
                        ROSE,
                        "Rozpor v pořadí podpisů. Dotčené zařízení je pozastavené.",
                    );
                }
            } else {
                ui.label("Porovnej s kontaktem celý společný otisk Ed25519 + ML-DSA-65 přes jiný důvěryhodný kanál. Ověřený kontakt smí předat také starší archiv Ed25519 ostatních autorů. Starší ověření potvrď znovu.");
                let Some(own) = identity::combined(&l.own) else {
                    return;
                };
                ui.horizontal_wrapped(|ui| {
                    ui.monospace(fingerprint(&own));
                    if ui.button("Kopírovat můj otisk").clicked() {
                        ui.ctx().copy_text(fingerprint(&own));
                    }
                });
                for (name, key, device) in &l.members {
                    let Some(fp) = identity::combined(key) else {
                        continue;
                    };
                    let saved = s.view.contacts.get(&(l.room, fp)).cloned();
                    let previous = s.view.contacts.contains_key(&(l.room, *key));
                    let changed = !previous
                        && saved.is_none()
                        && s.view
                            .contacts
                            .iter()
                            .any(|((room, _), n)| room == &l.room && n == name);
                    ui.push_id(device, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(swatch().text, name);
                            ui.colored_label(
                                if changed { ROSE } else { swatch().accent },
                                if changed {
                                    "Klíč se změnil"
                                } else if previous {
                                    "Ověř znovu oba klíče"
                                } else if saved.is_some() {
                                    "Ověřeno"
                                } else {
                                    "Nový klíč"
                                },
                            );
                            if !self.find.ephemeral
                                && ui
                                    .button(if saved.is_some() {
                                        "Zrušit důvěru"
                                    } else {
                                        "Porovnat otisk"
                                    })
                                    .clicked()
                            {
                                s.trust = Some(*key);
                            }
                        });
                        ui.monospace(fingerprint(&fp));
                        if s.trust == Some(*key)
                            && ui
                                .button(if saved.is_some() {
                                    "Potvrdit odebrání"
                                } else {
                                    "Otisky souhlasí · Ověřit"
                                })
                                .clicked()
                        {
                            s.result(
                                identity::trust(
                                    l.room,
                                    *key,
                                    saved.is_none().then(|| name.clone()),
                                ),
                                |s, _| {
                                    s.trust = None;
                                    s.reload();
                                },
                            );
                        }
                    });
                }
                ui.separator();
                ui.colored_label(swatch().text, "Moje zařízení v této místnosti");
                ui.label(format!("Aktuální zařízení   {}", short(&l.device)));
                for (key, revoked) in &l.devices {
                    if *key == l.device {
                        continue;
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace(fingerprint(key));
                        if *revoked {
                            ui.colored_label(ROSE, "Odvoláno");
                        } else if ui.button("Odvolat").clicked() {
                            s.revoke = Some(*key);
                        }
                    });
                    if s.revoke == Some(*key) {
                        ui.label("Zablokuje tento klíč zařízení u klientů, kteří změnu přijali. Držitel zálohy identit může vytvořit nový klíč.");
                        if ui.button("Potvrdit odvolání zařízení").clicked() {
                            s.change = Some(Change::Revoke(l.room, *key));
                            s.revoke = None;
                        }
                    }
                }
            }
        });
        if !s.message.is_empty() {
            ui.colored_label(swatch().accent, &s.message);
        }
        if !s.error.is_empty() {
            ui.colored_label(ROSE, &s.error);
        }
        if let Some(change) = s.change.take() {
            self.authorize(change.label(), move |app| change.apply(app));
        }
    }
}
