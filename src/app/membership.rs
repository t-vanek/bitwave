use super::*;
use crate::net::{
    custom::moderation::RECOMMEND,
    identity,
    membership::{Action as Change, Command},
};

impl BitWave {
    pub(super) fn membership_options(&mut self, ui: &mut Ui) {
        let Some(view) = self.media.membership.clone() else {
            return;
        };
        let Some(me) = self.my_room_key() else { return };
        let owner = me == view.owner;
        let recommend = self.media.board.privileges(me) & RECOMMEND != 0;
        let mut pick = None;
        settings_ui::heading(ui, "Členství a zařízení");
        let generation = crate::net::succession::epoch(&self.ticket);
        if let Some((online, height, secs)) = view.council {
            ui.strong("Distribuovaná ochrana · 3 ze 4");
            ui.label(format!(
                "Poslední potvrzení · {online}/4 uzlů · rozhodnutí {height} · zbývá {secs} s"
            ));
            ui.collapsing("Poslední rozhodnutí ověřovatelů", |ui| {
                for item in &view.decisions {
                    ui.label(item);
                }
            });
            ui.collapsing("Nezávislí ověřovatelé", |ui| {
                if let Some(nodes) = crate::net::witnesses::group(&self.ticket) {
                    ui.label(nodes);
                }
            });
        }
        if generation > 0 {
            ui.label(format!("Generace správy {generation}"));
            ui.collapsing("Ověření správy", |ui| {
                if let Ok(info) = crate::net::succession::fingerprints(&self.ticket) {
                    ui.label(info);
                }
            });
        }
        if owner {
            ui.label("Pro nastavení obnovovacích klíčů nebo uložení snímku stavu opusť místnosti a otevři Nastavení → Identita → Obnova správy.");
        }
        ui.label(format!(
            "{} · revize {} · generace klíče {}",
            if view.council.is_some() {
                "Kvórum a vlastník online"
            } else if view.maximum {
                "Maximální ochrana"
            } else {
                "Chráněná místnost"
            },
            view.revision,
            view.generation
        ));
        settings_ui::hint(
            ui,
            if view.maximum {
                "Při ztrátě potvrzení vlastníka se přenosy do 15 sekund ukončí."
            } else {
                "Pozvánka slouží k podání žádosti. Pro vstup přes pozvánku musí být vlastník online."
            },
        );
        if owner || recommend {
            ui.separator();
            ui.strong(format!("Žádosti o vstup ({})", view.requests.len()));
            for request in &view.requests {
                ui.push_id(request.id, |ui| {
                    settings_ui::card(ui, |ui| {
                        ui.strong(format!(
                            "{} · {}",
                            request.name,
                            if view.members.contains_key(&request.profile) {
                                "další zařízení"
                            } else {
                                "nová identita"
                            }
                        ));
                        ui.label(format!("Profil · {}", identity::short(&request.profile)))
                            .on_hover_text(identity::fingerprint(&request.profile));
                        ui.label(format!("Zařízení · {}", identity::short(&request.device)))
                            .on_hover_text(identity::fingerprint(&request.device));
                        if let Some(person) = request.recommendation {
                            ui.label(format!("Doporučil profil {}", identity::short(&person)));
                        }
                        ui.horizontal_wrapped(|ui| {
                            if owner {
                                if ui.action_button("Schválit…").clicked() {
                                    pick = Some((
                                        request.profile,
                                        Change::Approve {
                                            request: request.id,
                                            device: request.device,
                                        },
                                    ));
                                }
                                if ui.action_button("Zamítnout").clicked() {
                                    pick = Some((request.profile, Change::Deny(request.id)));
                                }
                            } else if ui.action_button("Doporučit přijetí").clicked() {
                                pick = Some((request.profile, Change::Recommend(request.id)));
                            }
                        });
                    });
                });
            }
        }
        let focus = self.media.member_focus;
        if focus.is_some() && ui.action_button("Zobrazit všechny členy").clicked() {
            self.media.member_focus = None;
        }
        ui.separator();
        ui.strong(if owner {
            "Správa členství"
        } else {
            "Moje zařízení"
        });
        for (&profile, member) in &view.members {
            if (!owner && profile != me) || focus.is_some_and(|p| p != profile) {
                continue;
            }
            let name = self
                .room
                .members
                .values()
                .find(|m| m.profile == Some(profile))
                .map_or("Offline", |m| m.name.as_str());
            ui.push_id(profile, |ui| {
                settings_ui::card(ui, |ui| {
                    ui.strong(format!("{name} · {}", identity::short(&profile)))
                        .on_hover_text(identity::fingerprint(&profile));
                    let (date, time) = bubbles::local_time(member.since);
                    if let Some(date) = date {
                        ui.label(format!(
                            "Členství {} · od {date} {time}",
                            identity::short(&member.id)
                        ));
                    }
                    if self.media.board.blocked(profile, crate::net::custom::moderation::BAN | crate::net::custom::moderation::KICK) && !member.revoked {
                        ui.colored_label(ROSE,"Přístup dočasně pozastaven");
                    }
                    if member.revoked {
                        ui.colored_label(ROSE, "Členství odvoláno");
                        ui.label("Klíč místnosti se změnil. Odpojení členové změnu uvidí až po obnovení spojení.");
                        if let Some(epoch)=self.media.board.revoked_epoch(profile){
                            ui.label(format!("Převzato z generace {epoch} · odemknutí vyžaduje dva schvalovatele v Obnově správy."));
                        } else if owner && ui.action_button("Povolit novou žádost…").clicked() {
                            pick = Some((profile, Change::Reopen));
                        }
                    } else {
                        for &device in &member.devices {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(format!("Zařízení · {}", identity::short(&device)))
                                    .on_hover_text(identity::fingerprint(&device));
                                if owner
                                    && profile != me
                                    && ui.action_button("Odebrat zařízení…").clicked()
                                {
                                    pick = Some((profile, Change::RemoveDevice(device)));
                                }
                            });
                        }
                        if owner
                            && profile != me
                            && ui
                                .action_button(
                                    RichText::new("Odvolat členství a zakázat vstup…").color(ROSE),
                                )
                                .clicked()
                        {
                            pick = Some((profile, Change::Revoke));
                        }
                    }
                });
            });
        }
        if let Some((profile, action)) = pick {
            self.media.member_prompt = Some(Command {
                scope: view.scope,
                base: view.base,
                profile,
                action,
            });
        }
    }
    pub(super) fn membership_confirmation(&mut self, ctx: &Context) {
        let Some(cmd) = self.media.member_prompt.take() else {
            return;
        };
        let Some(view) = &self.media.membership else {
            return;
        };
        if self.media_locked() || view.base != cmd.base || view.scope != cmd.scope {
            return;
        }
        let mut confirm = false;
        let mut cancel = false;
        let modal=Self::dialog("membership-decision").show(ctx,|ui|{
            Self::dialog_style(ui);
            ui.set_width(390.);
            ui.heading(match cmd.action{
                Change::Approve{..}=>"Schválit profil a zařízení",
                Change::RemoveDevice(_)=>"Odebrat zařízení",
                Change::Revoke=>"Odvolat členství",
                Change::Reopen=>"Povolit novou žádost",
                Change::Recommend(_)=>"Doporučit přijetí",
                Change::Deny(_)=>"Zamítnout žádost",
            });
            ui.label("Otisk profilu");
            ui.add(Label::new(identity::fingerprint(&cmd.profile)).wrap());
            if let Change::Approve{device,..}|Change::RemoveDevice(device)=cmd.action{
                ui.label("Otisk zařízení");
                ui.add(Label::new(identity::fingerprint(&device)).wrap());
            }
            ui.label(match cmd.action{
                Change::Approve{..}=>"Ověř oba otisky s člověkem, kterému důvěřuješ. Stejnou přezdívku může použít kdokoli.",
                Change::RemoveDevice(_)=>"Zařízení ztratí přístup a klíč místnosti se změní. Další připojení vyžaduje nové schválení.",
                Change::Revoke=>"Všechna zařízení tohoto profilu ztratí přístup. Klíč se změní a spojení se obnoví. Dříve uložené kopie zůstanou zachované.",
                Change::Reopen=>"Členství ani zařízení se neobnoví automaticky. Dřívější moderátorská omezení zůstávají v platnosti.",
                Change::Recommend(_)=>"Rozhodnutí je na vlastníkovi místnosti.",
                Change::Deny(_)=>"Další žádost tohoto zařízení bude možná po minutě.",
            });
            ui.horizontal(|ui|{
                cancel=ui.action_button("Zrušit").clicked();
                confirm=ui.add(settings_ui::primary("Potvrdit")).clicked();
            });
        });
        if confirm {
            if !self
                .session
                .as_ref()
                .is_some_and(|s| s.tx.try_send(Input::Membership(Box::new(cmd))).is_ok())
            {
                self.error = "Změnu členství se nepodařilo odeslat.".into();
            }
        } else if !cancel && !modal.should_close() {
            self.media.member_prompt = Some(cmd);
        }
    }
}
