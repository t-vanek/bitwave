//! Room menus target a specific tab and/or local copy, never the selected row index.
use super::*;
use crate::net::nearby::Tag;

#[derive(Clone, Copy)]
pub(in crate::app) enum Exit {
    Leave { tab: u64, confirm: bool },
    Forget(Tag, Option<u64>),
}

pub(in crate::app) fn exit_rows(
    ui: &mut Ui,
    live: Option<&tabs::Online<'_>>,
    saved: Option<Tag>,
) -> Option<Exit> {
    ui.separator();
    let action = if let Some(room) = live
        && context_menu::item(ui, Icon::Exit, "Opustit místnost")
    {
        // Once the dialog is visible, ending a call cannot implicitly accept it.
        Exit::Leave {
            tab: room.id,
            confirm: room.calling || room.presenting || room.requesting,
        }
    } else if let Some(tag) = saved
        && live.is_none_or(|room| !room.ephemeral)
        && context_menu::row(ui, Icon::Trash, "Smazat z tohoto zařízení…", true).clicked()
    {
        Exit::Forget(tag, live.map(|r| r.id))
    } else {
        return None;
    };
    ui.close();
    Some(action)
}

impl BitWave {
    pub(super) fn room_exit_dialog(&mut self, ctx: &Context, exit: Exit) {
        let (tab, tag) = match exit {
            Exit::Leave {
                tab,
                confirm: false,
            } => return self.leave_tab(tab),
            Exit::Leave { tab, confirm: true } => (Some(tab), None),
            Exit::Forget(tag, tab) => (tab, Some(tag)),
        };
        let live = tab.and_then(|id| {
            if self.tab_id == id {
                Some(self.current_online())
            } else {
                self.hub.parked().find(|r| r.id == id)
            }
        });
        if tab.is_some() && live.is_none() {
            return;
        }
        let calling = live.as_ref().is_some_and(|r| r.calling);
        let sharing = live.as_ref().is_some_and(|r| r.presenting || r.requesting);
        let saved = tag.and_then(|t| {
            self.find
                .history
                .as_ref()?
                .entries
                .iter()
                .find(|e| e.tag() == Some(t))
        });
        if tag.is_some() && saved.is_none() {
            return;
        }
        let title = saved
            .map(|e| e.title.as_str())
            .or_else(|| live.as_ref().map(|r| r.title))
            .filter(|s| !s.is_empty())
            .unwrap_or("Místnost");
        let modal = Self::dialog("room-exit").show(ctx, |ui| {
            Self::dialog_style(ui);
            ui.set_width(410.);
            ui.heading(if tag.is_some() {
                format!("Smazat „{title}“ z tohoto zařízení?")
            } else {
                format!("Opustit místnost „{title}“?")
            });
            if live.is_some() {
                ui.label(match (calling, sharing) {
                    (true, true) => "Odejdeš z hovoru a ukončíš sdílení obrazovky.",
                    (true, false) => "Odejdeš i z hovoru v této místnosti.",
                    (false, true) => "Ukončíš i sdílení obrazovky v této místnosti.",
                    _ => "Místnost se odpojí.",
                });
            }
            if tag.is_some() {
                ui.label("Smažeš uloženou pozvánku a místní historii včetně obrázků. Tuto akci nelze vrátit.");
                ui.label("Kopie ostatních členů, tvoje identita a samostatné zálohy zůstanou zachované.");
                if saved.is_some_and(|s| crate::net::membership::required(&s.code)) {
                    ui.colored_label(swatch().danger,"Smažeš i místní klíče členství. Jako vlastník budeš k návratu potřebovat předem připravenou obnovovací sadu, certifikát a identitu. Samotná záloha profilu nestačí.");
                } else if live.as_ref().is_none_or(|r| r.owner) {
                    ui.colored_label(swatch().sub, "Pokud jsi vlastník a chceš správu předat někomu jinému, nejdřív převeď vlastnictví.");
                }
            } else if live.as_ref().is_some_and(|r| r.ephemeral) {
                ui.label("Tato návštěva se neuloží.");
            } else {
                ui.label("Uložená pozvánka a místní historie zůstanou zachované.");
            }
            ui.horizontal_wrapped(|ui| {
                if ui.action_button("Zrušit").clicked() {
                    return Some(false);
                }
                let confirm = if tag.is_some() {
                    RichText::new("Smazat místní kopii").color(swatch().danger)
                } else {
                    RichText::new("Opustit místnost")
                };
                ui.action_button(confirm).clicked().then_some(true)
            }).inner
        });
        match modal.inner {
            Some(true) => match exit {
                Exit::Leave { tab, .. } => self.leave_tab(tab),
                Exit::Forget(tag, tab) => self.forget_room(tag, tab),
            },
            None if !modal.should_close() => self.find.rooms.exit = Some(exit),
            _ => {}
        }
    }

    fn forget_room(&mut self, tag: Tag, tab: Option<u64>) {
        let Some(entry) = self
            .find
            .saved()
            .entries
            .iter()
            .find(|e| e.tag() == Some(tag))
        else {
            return;
        };
        let code = entry.code.clone();
        // A reconnect or access change while the dialog was open must not
        // close a different tab or remove files under a running writer.
        let current = self.ticket_tag == Some(tag);
        let open = if current {
            Some(self.tab_id)
        } else {
            self.hub.by_tag(tag)
        };
        if open != tab || self.session.is_some() && self.ticket.is_empty() {
            self.error = "Připojení se změnilo. Otevři nabídku místnosti znovu.".into();
            return;
        }
        if let Some(id) = tab {
            self.leave_tab(id);
        }
        if self.hub.by_code(&code).is_some()
            || self.effects.room_key.is_some()
                && self.effects.room_key == crate::net::identity::room_id(&code)
        {
            self.error = "Nejdřív opusť připojenou místnost.".into();
            return;
        }
        self.find.saved().forget(tag);
        if self
            .find
            .saved()
            .entries
            .iter()
            .all(|e| e.tag() != Some(tag))
        {
            self.clear_room_invite(tag, &code);
            if self.find.browser.is_some() {
                self.find.restart(self.nodes.discover());
            }
        }
        if let Some(error) = self.find.saved().error.clone() {
            self.error = error;
        }
    }
}
