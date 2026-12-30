use super::*;
use crate::net::{self, RoomOptions};
use zeroize::Zeroizing;

#[derive(Default)]
pub(super) struct Access {
    pub enabled: bool,
    pub approvals:bool,
    pub choose_protection:bool,
    pub maximum:bool,
    pub edit: Edit,
    prompt: Option<Prompt>,
}
#[derive(Default)]
struct Prompt {
    password: Zeroizing<String>,
    confirm: Zeroizing<String>,
    focused: bool,
    approved: bool,
}

impl BitWave {
    fn connect_with(&mut self, options: RoomOptions) {
        self.session = Some(Session::configured(
            self.name.trim().to_owned(),
            self.join.then(|| self.invite.trim().to_owned()),
            None,
            self.nodes.fallback(),
            !self.find.ephemeral,
            options,
        ));
    }
    pub(super) fn submit_room(&mut self) {
        if self.join
            && let Some(id) = self.hub.by_code(self.invite.trim())
        {
            self.hub.select(id);
            return;
        }
        if self.join && net::needs_password(&self.invite) {
            if let Some(entry) = net::remembered(&self.invite, &self.find.saved().entries) {
                if let Some(id) = self.hub.by_code(&entry.code) {
                    self.hub.select(id);
                    return;
                }
                let local = entry.code.clone();
                self.connect_with(RoomOptions::Remembered(local));
                return;
            }
        } else if !self.join && self.find.public {
            self.connect_with(RoomOptions::Public {
                title: self.find.title.clone(),
                live_only: self.find.live_only,
                capacity: self.find.home.capacity,
            });
            return;
        } else if !self.join && self.access.approvals && !self.access.enabled {
            self.access.choose_protection=true;
            return;
        } else if self.join || !self.access.enabled {
            self.connect_with(RoomOptions::Private(
                self.find.live_only,
                self.find.home.capacity,
            ));
            return;
        }
        self.access.prompt = Some(Prompt::default());
    }

    pub(super) fn password_dialog(&mut self, ctx: &Context) {
        if self.access.choose_protection {
            let mut create=false;
            let mut cancel=false;
            let modal=Self::dialog("membership-create").show(ctx,|ui|{
                Self::dialog_style(ui);
                ui.set_width(410.);
                ui.heading("Schvalování členství");
                ui.label("Pozvánka umožní požádat o přístup. Každý profil a zařízení musíš schválit. Tuto místnost uložíme na zařízení vlastníka.");
                ui.radio_value(&mut self.access.maximum,false,"Chráněná");
                settings_ui::hint(ui,"Pro vstup přes pozvánku musíš být online. Po tvém odchodu mohou připojení členové pokračovat.");
                ui.radio_value(&mut self.access.maximum,true,"Maximální ochrana");
                settings_ui::hint(ui,"Při ztrátě potvrzení vlastníka se přenosy do 15 sekund ukončí.");
                ui.separator();
                ui.label("Přímé připojení přes UDP. Po vytvoření nastav obnovovací klíče v nastavení identity na kartě Obnova správy.");
                ui.horizontal(|ui|{
                    cancel=ui.action_button("Zrušit").clicked();
                    create=ui.add(settings_ui::primary("Vytvořit místnost")).clicked();
                });
            });
            if create || cancel || modal.should_close(){self.access.choose_protection=false;}
            if create{
                self.find.ephemeral=false;
                self.connect_with(RoomOptions::Members{live:self.find.live_only,maximum:self.access.maximum,capacity:self.find.home.capacity});
            }
            return;
        }
        let Some(prompt) = &mut self.access.prompt else {
            return;
        };
        let creating = !self.join;
        let mut submit = false;
        let mut cancel = false;
        let modal = Self::dialog("private-room-password").show(ctx, |ui| {
            Self::dialog_style(ui);
            ui.set_width(398.);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(24., 28.), Sense::hover());
                icon(ui.painter(), r.center(), Icon::Shield, swatch().accent);
                ui.heading(if creating {
                    "Nastavit heslo"
                } else {
                    "Odemknout místnost"
                });
            });
            ui.label(if creating {
                "Nový člen bude potřebovat pozvánku i heslo. Pošli je každé jinou cestou."
            } else {
                "Zadej heslo k soukromé pozvánce. Ověření proběhne na tomto počítači."
            });
            ui.add_space(4.);
            let mut enter = false;
            settings_ui::card(ui, |ui| {
                let password = settings_ui::password(
                    ui,
                    &mut prompt.password,
                    "Heslo místnosti",
                    "Alespoň 12 znaků",
                );
                if !prompt.focused {
                    password.request_focus();
                    prompt.focused = true;
                }
                let first_enter = password.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if creating {
                    let confirm = settings_ui::password(
                        ui,
                        &mut prompt.confirm,
                        "Potvrzení hesla",
                        "Zopakuj heslo",
                    );
                    if first_enter {
                        confirm.request_focus();
                    }
                    enter = confirm.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if !prompt.confirm.is_empty() && prompt.password != prompt.confirm {
                        ui.colored_label(ROSE, "Hesla se neshodují.");
                    } else {
                        settings_ui::hint(
                            ui,
                            "Použij dlouhou, jedinečnou frázi. Heslo nelze obnovit.",
                        );
                    }
                } else {
                    enter = first_enter;
                }
            });
            settings_ui::hint(
                ui,
                if self.find.ephemeral {
                    "Přístup se po této návštěvě neuloží."
                } else {
                    "BitWave si pod tímto účtem Windows zapamatuje přístup. Heslo neuloží."
                },
            );
            ui.add_space(5.);
            let migrated = if creating {
                None
            } else {
                net::epoch::migration(&self.invite)
            };
            if let Some(fp) = migrated {
                ui.label("Převedená místnost · ověř otisk prvního vlastníka jinou cestou.");
                ui.label(net::identity::fingerprint(&fp));
                ui.checkbox(
                    &mut prompt.approved,
                    "Potvrzuji vlastníka původní místnosti.",
                );
            }
            let valid = (migrated.is_none() || prompt.approved)
                && prompt.password.trim().chars().count() >= 12
                && (!creating || prompt.password == prompt.confirm);
            ui.horizontal(|ui| {
                cancel = ui
                    .add_sized([100., 38.], controls::secondary("Zrušit"))
                    .clicked();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if creating {
                        "Vytvořit s heslem"
                    } else {
                        "Odemknout a připojit"
                    };
                    let ok = ui
                        .add_enabled(valid, settings_ui::primary(label).min_size(vec2(198., 38.)));
                    submit = valid && (ok.clicked() || enter);
                });
            });
        });
        if cancel || modal.should_close() {
            self.access.prompt = None;
        } else if submit {
            let password = self.access.prompt.take().unwrap().password;
            self.connect_with(RoomOptions::Password {
                password,
                live_only: self.find.live_only,
                capacity: self.find.home.capacity,
            });
        }
    }
}

use net::{epoch, identity};

#[derive(Default)]
pub(super) struct Edit {
    open: bool,
    transfer: Option<epoch::Owner>,
    agreed: bool,
    pending: bool,
    fields: Prompt,
    error: String,
}

impl Edit {
    pub(super) fn unsaved(&self) -> bool {
        !self.pending
            && self.open
            && (self.agreed
                || self.transfer.is_some()
                || !self.fields.password.is_empty()
                || !self.fields.confirm.is_empty())
    }
    pub(super) fn pending(&self) -> bool {
        self.pending
    }
}
impl BitWave {
    pub(super) fn access_options(&mut self, ui: &mut Ui) {
        let Some(info) = epoch::info(&self.ticket) else {
            return;
        };
        let mine = info
            .owner
            .is_some_and(|o| o.ed == self.ledger.own && identity::combined(&o.ed) == Some(o.fp));
        let mut rotation = None;
        let edit = &mut self.access.edit;
        settings_ui::card(ui, |ui| {
            settings_ui::heading(ui, "Zabezpečení a přístup");
            if let Some(owner) = info.owner {
                let role = if mine { "Vlastník" } else { "Člen" };
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(swatch().accent, format!("Epocha {}", info.log.len()));
                    ui.label(format!(
                        "· {role} · Vlastník {}",
                        identity::short(&owner.fp)
                    ))
                    .on_hover_text(identity::fingerprint(&owner.fp));
                });
                ui.collapsing("Historie změn přístupu", |ui| {
                    for (i, (stamp, to, count, id)) in info.log.iter().enumerate().rev() {
                        let (day, time) = bubbles::local_time(*stamp);
                        let date = day.map_or_else(String::new, |v| v.to_string());
                        let what = if i == 0 {
                            "Zahájení správy"
                        } else if info.log[i - 1].1 != *to {
                            "Převod vlastnictví"
                        } else {
                            "Nový klíč"
                        };
                        ui.label(format!(
                            "{} · {date} {time} · {what} · {count} událostí",
                            i + 1
                        ));
                        settings_ui::hint(
                            ui,
                            &format!(
                                "Vlastník {} · Otisk {}",
                                identity::short(&to.fp),
                                identity::short(id)
                            ),
                        );
                    }
                });
                if !mine {
                    return;
                }
            } else {
                let Some(owner) = self.media.board.owner() else {
                    settings_ui::hint(
                        ui,
                        "Chybí ověřený vlastník. Po synchronizaci můžeš na kartě Správa založit novou místnost s vlastní pozvánkou.",
                    );
                    return;
                };
                ui.label(format!("Vlastník · {}", identity::short(&owner)))
                    .on_hover_text(identity::fingerprint(&owner));
                if owner != self.ledger.own {
                    return;
                }
            }
            if self.find.ephemeral
                || self.find.saved().error.is_some()
                || !self
                    .find
                    .saved()
                    .entries
                    .iter()
                    .any(|e| e.code == self.ticket)
            {
                settings_ui::hint(
                    ui,
                    "Správa vyžaduje uloženou místnost a dostupný místní archiv.",
                );
                return;
            }
            if edit.pending {
                ui.spinner();
                ui.label("Ukládám historii a měním přístup…");
                return;
            }
            if !edit.open {
                if ui
                    .action_button(if mine {
                        "Změnit heslo a zneplatnit přístupy"
                    } else {
                        "Přidat heslo a vyměnit pozvánku"
                    })
                    .clicked()
                {
                    edit.open = true;
                }
                if mine {
                    ui.collapsing("Převést vlastnictví",|ui|{
                        settings_ui::hint(ui,"Vyber připojeného člena a ověř jeho otisk. Převod zahrnuje i nový klíč a pozvánku.");
                        for (name,ed,_) in &self.ledger.members{
                            if *ed==self.ledger.own{continue}
                            if let Some(fp)=identity::combined(ed)
                                && ui.action_button(format!("{name} · {}",identity::short(&fp))).on_hover_text(identity::fingerprint(&fp)).clicked(){
                                edit.transfer=Some(epoch::Owner{ed:*ed,fp});
                                edit.open=true;
                            }
                        }
                    });
                }
                return;
            }
            if let Some(to) = edit.transfer {
                ui.colored_label(ROSE,"Po převodu ztratíš práva vlastníka. Role a vzhled se obnoví na výchozí. Novou pozvánku i heslo předej novému vlastníkovi.");
                ui.label(identity::fingerprint(&to.fp));
            }
            settings_ui::password(
                ui,
                &mut edit.fields.password,
                "Nové heslo",
                "Alespoň 12 znaků",
            );
            settings_ui::password(
                ui,
                &mut edit.fields.confirm,
                "Potvrzení hesla",
                "Zopakuj heslo",
            );
            let mismatch = edit.fields.confirm != edit.fields.password;
            if mismatch && !edit.fields.confirm.is_empty() {
                ui.colored_label(ROSE, "Hesla se neshodují.");
            }
            settings_ui::hint(
                ui,
                "Všichni ostatní budou potřebovat novou pozvánku a heslo. Pro pouhé zneplatnění pozvánek můžeš znovu zadat dosavadní heslo. Staré kopie historie zůstanou čitelné.",
            );
            settings_ui::switch(
                ui,
                &mut edit.agreed,
                if mine {
                    "Potvrzuji odpojení ostatních a změnu přístupu."
                } else {
                    "Potvrzuji nastavení hesla a vydání nové pozvánky."
                },
            );
            let ready = !self.ledger.failed
                && !self.ledger.syncing
                && self.ledger.missing == 0
                && self.ledger.conflicts == 0
                && self.ledger.remaining == 0
                && self.ledger.repairing.is_none();
            if !ready {
                ui.colored_label(ROSE, "Nejdřív dokonči ověření a synchronizaci historie.");
            }
            if !edit.error.is_empty() {
                ui.colored_label(ROSE, &edit.error);
            }
            ui.horizontal_wrapped(|ui| {
                if ui.action_button("Zrušit").clicked() {
                    *edit = Edit::default();
                    return;
                }
                let valid = edit.agreed
                    && ready
                    && !mismatch
                    && edit.fields.password.trim().chars().count() >= 12;
                if ui
                    .add_enabled(valid, settings_ui::primary("Potvrdit změnu přístupu"))
                    .clicked()
                {
                    let request = epoch::Request {
                        password: std::mem::take(&mut edit.fields.password),
                        transfer: edit.transfer,
                        expected: info.expected,
                    };
                    edit.fields = Prompt::default();
                    edit.agreed = false;
                    rotation = Some(request);
                }
            });
        });
        if let Some(request) = rotation {
            let tab = self.tab_id;
            let room = self.ledger.room;
            self.authorize("Změnit přístup do místnosti", move |a| {
                let edit = &mut a.access.edit;
                edit.pending = a.tab_id == tab
                    && a.ledger.room == room
                    && a.session
                        .as_ref()
                        .is_some_and(|s| s.tx.try_send(Input::Rotate(request)).is_ok());
                if !edit.pending {
                    edit.error = "Změnu se nepodařilo odeslat.".into();
                }
            });
        }
    }
}
