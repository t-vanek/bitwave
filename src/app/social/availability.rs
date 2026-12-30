//! Keep the user's choice in the contact book. Inactivity is local and transient.
use super::*;

const INTERVALS: [u16; 6] = [1, 5, 10, 15, 30, 60];

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(in crate::app) struct AutoAway {
    pub enabled: bool,
    pub minutes: u16,
    pub keep_online: bool,
}

impl Default for AutoAway {
    fn default() -> Self {
        Self {
            enabled: true,
            minutes: 5,
            keep_online: true,
        }
    }
}

impl AutoAway {
    pub(in crate::app) fn normalized(mut self) -> Self {
        if !INTERVALS.contains(&self.minutes) {
            self.minutes = Self::default().minutes;
        }
        self
    }
}

impl Social {
    pub(super) fn effective_status(&self) -> Presence {
        if self.book.status == Presence::Online && self.auto_away {
            Presence::Away
        } else {
            self.book.status
        }
    }
}

impl BitWave {
    pub(super) fn update_auto_away(&mut self, ctx: &Context, idle: Option<u32>) {
        let prefs = self.preferences.auto_away;
        let eligible = prefs.enabled
            && self.social.book.status == Presence::Online
            && !(prefs.keep_online
                && (self.call.is_some()
                    || self.social.audio.is_some()
                    || self.sharing.is_some()
                    || (self.me.is_some() && self.room.sharing == self.me)
                    || self.hub.parked().any(|r| r.calling || r.presenting)));
        let away = if eligible {
            let Some(seconds) = idle else {
                // A failed Windows query is not evidence that the user returned.
                ctx.request_repaint_after(Duration::from_secs(5));
                return;
            };
            let remaining = (u32::from(prefs.minutes) * 60).saturating_sub(seconds);
            // While away, input in a different application can bring us back.
            ctx.request_repaint_after(Duration::from_secs(u64::from(remaining.max(1))));
            remaining == 0
        } else {
            false
        };
        if self.social.auto_away != away {
            self.social.auto_away = away;
            self.presence_changed();
        }
    }

    pub(in crate::app) fn availability_options(&mut self, ui: &mut Ui) {
        let prefs = &mut self.preferences.auto_away;
        settings_ui::card(ui, |ui| {
            settings_ui::heading(ui, "Automatický stav");
            settings_ui::switch(
                ui,
                &mut prefs.enabled,
                "Přepnout na Pryč při nečinnosti ve Windows",
            );
            ui.add_enabled_ui(prefs.enabled, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Doba nečinnosti");
                    settings_ui::combo("away_minutes")
                        .width(110.)
                        .selected_text(format!("{} min", prefs.minutes))
                        .show_ui(ui, |ui| {
                            for minutes in INTERVALS {
                                ui.selectable_value(
                                    &mut prefs.minutes,
                                    minutes,
                                    format!("{minutes} min"),
                                );
                            }
                        });
                });
                settings_ui::switch(
                    ui,
                    &mut prefs.keep_online,
                    "Zůstat online při hovoru nebo sdílení obrazovky",
                );
            });
            settings_ui::hint(
                ui,
                "Po návratu k počítači se obnoví stav Online. Ručně zvolené stavy Pryč, Nerušit a Neviditelný mají přednost.",
            );
        });
    }
}
