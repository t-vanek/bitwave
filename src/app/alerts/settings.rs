use super::*;
use std::path::{Path, PathBuf};

unsafe extern "C" {
    fn wr_startup(action: i32, enabled: *mut i32) -> i32;
    fn wr_prefs(visuals: i32, presence_sound: i32);
}

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(in crate::app) struct Preferences {
    pub messages: crate::net::history::ambience::Messages,
    pub chime: crate::net::history::ambience::Chime,
    pub visuals: bool,
    pub windows_toasts: bool,
    pub taskbar_badge: bool,
    pub tray_badge: bool,
    pub thumbnail_actions: bool,
    pub previews: bool,
    pub presence: bool,
    pub presence_sound: bool,
    pub message_sound: bool,
    pub volume: u8,
    pub actions: sounds::Actions,
    pub drift: bool,
    pub drift_volume: u8,
    pub soundscape: crate::audio::Soundscape,
    pub reduced_motion: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            messages: Default::default(),
            chime: Default::default(),
            visuals: true,
            windows_toasts: true,
            taskbar_badge: true,
            tray_badge: true,
            thumbnail_actions: true,
            previews: false,
            presence: true,
            presence_sound: true,
            message_sound: false,
            volume: 100,
            actions: Default::default(),
            drift: false,
            drift_volume: 28,
            soundscape: Default::default(),
            reduced_motion: false,
        }
    }
}

impl Preferences {
    fn path() -> anyhow::Result<PathBuf> {
        Ok(crate::vault::root()?.join("notifications.json"))
    }
    fn read(path: &Path) -> anyhow::Result<Self> {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let doc: serde_json::Value = serde_json::from_slice(&bytes)?;
        let legacy = doc.get("actions").is_none();
        let mut prefs: Self = serde_json::from_value(doc)?;
        if legacy && !prefs.presence_sound && !prefs.message_sound {
            prefs.actions = sounds::Actions::silent();
        }
        prefs.volume = prefs.volume.min(100);
        prefs.drift_volume = prefs.drift_volume.min(100);
        Ok(prefs)
    }
    fn write(self, path: &Path) -> anyhow::Result<()> {
        crate::vault::save_settings(path, &self)
    }
}

pub(super) fn migrate_startup() {
    if crate::store::EDITION {
        return;
    }
    // Action 3 only updates an existing registration for this installation.
    let mut enabled = 0;
    unsafe {
        wr_startup(3, &mut enabled);
    }
}

pub(super) fn startup(change: Option<bool>) -> Result<bool, String> {
    if crate::store::EDITION {
        return Ok(false);
    }
    let mut enabled = 0;
    let action = match change {
        None => 0,
        Some(true) => 1,
        Some(false) => 2,
    };
    let status = unsafe { wr_startup(action, &mut enabled) };
    if status == 0 {
        Ok(enabled != 0)
    } else {
        Err(format!(
            "Automatické spuštění · {}",
            std::io::Error::from_raw_os_error(status)
        ))
    }
}

impl Alerts {
    pub(super) fn load_prefs(&mut self) {
        self.apply_prefs(Preferences::path().and_then(|path| Preferences::read(&path)));
    }
    fn apply_prefs(&mut self, result: anyhow::Result<Preferences>) {
        self.toast = None;
        match result {
            Ok(prefs) => {
                self.prefs = prefs;
                self.save_error = None;
            }
            Err(e) => {
                self.prefs.previews = false;
                self.save_error =
                    Some(format!("Nastavení nelze načíst. Náhledy jsou vypnuté. {e}"));
            }
        }
        self.mirror();
    }
    pub(super) fn mirror(&self) {
        if self.attached {
            unsafe { wr_prefs(self.prefs.visuals.into(), self.prefs.presence_sound.into()) };
        }
    }
    pub(super) fn save_prefs(&mut self) {
        self.toast = None;
        self.mirror();
        self.save_error = Preferences::path()
            .and_then(|path| self.prefs.write(&path))
            .err()
            .map(|e| format!("Nastavení se nepodařilo uložit. {e}"));
    }
    pub(in crate::app) fn options(&mut self) {
        self.toast = None;
        self.startup_error = None;
        match startup(None) {
            Ok(on) => self.autostart = on,
            Err(e) => self.startup_error = Some(e),
        }
    }
}

impl BitWave {
    fn finish_alert_options(&mut self, old: Preferences, dragging: bool) {
        let a = &mut self.alerts;
        let p = &mut a.prefs;
        let hide_previous = (old.previews && !p.previews)
            || (old.windows_toasts && !p.windows_toasts)
            || (old.visuals && !p.visuals);
        a.dirty |= old != *p;
        if hide_previous {
            a.clear_system();
        }
        if a.dirty && !dragging {
            a.save_prefs();
            if a.save_error.is_none() {
                self.preferences.nav.saved = Some(Instant::now());
            }
            a.dirty = false;
        }
    }
    pub(in crate::app) fn ambient_settings(&mut self, ui: &mut Ui) {
        let old = self.alerts.prefs;
        let dragging = self.ambient_options(ui);
        self.finish_alert_options(old, dragging);
    }
    pub(in crate::app) fn motion_options(&mut self, ui: &mut Ui) {
        let old = self.alerts.prefs;
        let p = &mut self.alerts.prefs;
        use settings_ui::{card, hint, switch};
        card(ui, |ui| {
            switch(ui, &mut p.reduced_motion, "Omezit pohyb");
            hint(
                ui,
                "Zastaví vlny a vypne přechody. Mluvčího dál označí barevný kroužek.",
            );
        });
        self.finish_alert_options(old, false);
    }
    pub(in crate::app) fn notification_options(&mut self, ui: &mut Ui) {
        if self.preferences.tab == Some(Tab::Notifications)
            && self.preferences.nav.notices.is_none()
        {
            // Prefer a live room's actual policy, including sessions that are never saved.
            let active = self
                .in_room()
                .then(|| crate::net::identity::room_id(&self.ticket))
                .flatten();
            let current_title = self.in_room().then(|| self.find.title.clone());
            let current = current_title.as_deref().map(|t| (t, self.local.notices));
            let history = self.find.saved();
            let saved = history.entries.iter().filter_map(|entry| {
                let key = crate::net::identity::room_id(&entry.code)?;
                if Some(key) == active || self.hub.by_code(&entry.code).is_some() {
                    return None;
                }
                Some((
                    entry.title.as_str(),
                    history.ambiences.personal(key).notices,
                ))
            });
            self.preferences.nav.notices = Some(
                current
                    .into_iter()
                    .chain(self.hub.parked().map(|r| (r.title, r.notices)))
                    .chain(saved)
                    .filter(|(_, n)| {
                        n.visuals.is_some()
                            || n.previews.is_some()
                            || n.messages.is_some()
                            || n.muted()
                            || n.presence.is_some()
                    })
                    .map(|(title, n)| (title.to_owned(), n))
                    .collect(),
            );
        }
        let exceptions = self.preferences.nav.notices.as_deref().unwrap_or_default();
        let old = self.alerts.prefs;
        let mut dragging = false;
        let a = &mut self.alerts;
        let p = &mut a.prefs;
        use settings_ui::{card, hint, switch};
        if self.preferences.tab == Some(Tab::General) {
            card(ui, |ui| {
                if crate::store::EDITION {
                    settings_ui::heading(ui, "Spouštění po přihlášení");
                    hint(
                        ui,
                        "Zapni nebo vypni BitWave v části Aplikace po spuštění ve Windows. Aplikace se spustí pod ikonou u hodin.",
                    );
                    if ui.action_button("Otevřít nastavení Windows").clicked() {
                        a.startup_error = (!crate::store::open_settings(true))
                            .then(|| "Nastavení Windows se nepodařilo otevřít.".into());
                    }
                    if let Some(e) = &a.startup_error {
                        ui.colored_label(ROSE, e);
                    }
                    return;
                }
                let mut active = a.autostart;
                if ui
                    .add_enabled_ui(a.attached, |ui| {
                        switch(ui, &mut active, "Spustit BitWave po přihlášení do Windows")
                    })
                    .inner
                    .changed()
                {
                    match startup(Some(active)) {
                        Ok(enabled) => {
                            a.autostart = enabled;
                            a.startup_error = None;
                        }
                        Err(e) => a.startup_error = Some(e),
                    }
                }
                ui.label(
                    RichText::new(if a.attached {
                        "BitWave se spustí pod ikonou u hodin a obnoví připojené místnosti."
                    } else {
                        "Ikona u hodin není dostupná."
                    })
                    .color(swatch().sub),
                );
                if let Some(e) = &a.startup_error {
                    ui.colored_label(ROSE, e);
                }
            });
            card(ui, |ui| {
                let quick_actions = switch(
                    ui,
                    &mut p.thumbnail_actions,
                    "Rychlé akce v náhledu na hlavním panelu",
                );
                settings_ui::control_help(
                    quick_actions,
                    "Najeď na ikonu BitWave na hlavním panelu.",
                );
                hint(ui, "V náhledu okna můžeš ovládat hovor a sdílení.");
            });
        } else if self.preferences.nav.section == 1 {
            card(ui, |ui| {
                settings_ui::heading(ui, "Tón příchozí zprávy");
                personal::chime_ui(ui, &mut p.chime);
            });
            dragging = a.sounds.options(ui, p);
        } else {
            card(ui, |ui| {
                switch(
                    ui,
                    &mut p.visuals,
                    "Zobrazovat oznámení v aplikaci a ve Windows",
                );
                if !exceptions.is_empty() {
                    if ui
                        .link(format!("Místnosti s výjimkami · {}  ↓", exceptions.len()))
                        .clicked()
                    {
                        self.preferences.nav.focus = Some("Výjimky v místnostech");
                    }
                    if !p.previews
                        && exceptions.iter().any(|(_, n)| {
                            n.previews == Some(true) && n.visuals.unwrap_or(p.visuals) && !n.muted()
                        })
                    {
                        ui.colored_label(ROSE, "Některé místnosti stále povolují obsah náhledu.");
                    }
                }
                ui.add_enabled_ui(p.visuals, |ui| {
                    switch(ui, &mut p.windows_toasts, "Oznámení Windows na pozadí");
                    switch(ui, &mut p.taskbar_badge, "Počet zpráv a hovory na hlavním panelu");
                    switch(ui, &mut p.tray_badge, "Zprávy a hovory na ikoně u hodin");
                    if p.visuals && (p.taskbar_badge || p.tray_badge) {
                        hint(ui, "Příchozí hovor dočasně nahradí počet nepřečtených zpráv.");
                    }
                    switch(ui, &mut p.previews, "Ukázat odesílatele a text zprávy");
                    switch(ui, &mut p.presence, "Upozornit na příchody a odchody");
                    hint(ui, "Při sdílení celého monitoru BitWave v oznámeních skryje jména, názvy místností i text zpráv.");
                });
            });
            card(ui, |ui| {
                settings_ui::heading(ui, "Zprávy v místnostech");
                personal::messages_ui(ui, &mut p.messages);
            });

            card(ui, |ui| {
                settings_ui::heading(ui, "Výjimky v místnostech");
                hint(
                    ui,
                    "Místnost může změnit upozornění v BitWave i viditelnost textu. Oznámení Windows a odznaky vyžadují také globální povolení.",
                );
                for (title, n) in exceptions {
                    ui.label(RichText::new(title).strong());
                    personal::notice_summary(ui, *n, *p);
                }
                if exceptions.is_empty() {
                    hint(
                        ui,
                        "Žádné výjimky pro zobrazení zpráv v otevřených ani uložených místnostech.",
                    );
                }
            });
        }
        self.finish_alert_options(old, dragging);
    }
}

#[test]
fn settings_call_hint_requires_an_active_badge() {
    let ctx = Context::default();
    let mut app = BitWave::default();
    app.preferences.tab = Some(Tab::Notifications);
    for (enabled, taskbar, tray, expected) in [
        (false, true, true, false),
        (true, false, false, false),
        (true, true, false, true),
        (true, false, true, true),
        (true, true, true, true),
    ] {
        app.alerts.prefs.visuals = enabled;
        app.alerts.prefs.taskbar_badge = taskbar;
        app.alerts.prefs.tray_badge = tray;
        let out = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| app.notification_options(ui));
        });
        let has_hint = |start: &str| {
            out.shapes.iter().any(|entry| {
                matches!(&entry.shape, Shape::Text(t) if t.galley.text().starts_with(start))
            })
        };
        assert_eq!(has_hint("Příchozí hovor dočasně"), expected);
        assert!(has_hint("Při sdílení celého monitoru"));
    }
}

#[test]
fn settings_survive_replacement_and_partial_config() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("settings/notifications.json");
    let mut prefs = Preferences::read(&path)?;
    assert_eq!(prefs, Preferences::default());
    prefs.write(&path)?;
    prefs.previews = false;
    prefs.actions = sounds::Actions::silent();
    prefs.volume = 27;
    prefs.drift = true;
    prefs.soundscape = crate::audio::Soundscape::Brook;
    prefs.drift_volume = 43;
    prefs.reduced_motion = true;
    prefs.presence_sound = false;
    prefs.message_sound = true;
    prefs.visuals = false;
    prefs.windows_toasts = false;
    prefs.taskbar_badge = false;
    prefs.tray_badge = false;
    prefs.thumbnail_actions = false;
    prefs.write(&path)?;
    assert_eq!(Preferences::read(&path)?, prefs);
    assert!(!prefs.enabled(Cue::Join));
    assert!(prefs.enabled(Cue::Message));
    prefs.volume = 0;
    assert!(!prefs.enabled(Cue::Message));
    std::fs::write(&path, br#"{"volume":255,"previews":false}"#)?;
    let loaded = Preferences::read(&path)?;
    assert_eq!(loaded.volume, 100);
    assert!(!loaded.drift && !loaded.reduced_motion);
    assert_eq!(loaded.drift_volume, 28);
    assert_eq!(loaded.soundscape, crate::audio::Soundscape::Drift);
    assert!(loaded.visuals && !loaded.previews);
    assert!(
        loaded.windows_toasts
            && loaded.taskbar_badge
            && loaded.tray_badge
            && loaded.thumbnail_actions
    );
    std::fs::write(&path, br#"{"drift_volume":205,"volume":25}"#)?;
    let loaded = Preferences::read(&path)?;
    assert_eq!((loaded.drift_volume, loaded.volume), (100, 25));
    std::fs::write(
        &path,
        br#"{"presence_sound":false,"message_sound":false,"volume":80}"#,
    )?;
    let legacy = Preferences::read(&path)?;
    assert_eq!(legacy.actions, sounds::Actions::silent());
    std::fs::write(
        &path,
        br#"{"presence_sound":true,"actions":{"tone":"Sonar","microphone":false}}"#,
    )?;
    let custom = Preferences::read(&path)?;
    assert!(custom.enabled(Cue::Share) && !custom.enabled(Cue::MicOff));
    custom.write(&path)?;
    assert_eq!(Preferences::read(&path)?, custom);
    std::fs::write(&path, b"{oops")?;
    assert!(Preferences::read(&path).is_err());
    Ok(())
}

#[test]
fn preview_requires_explicit_choice_and_read_error_hides_first_message() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("notifications.json");
    let mut alerts = Alerts {
        focused: true,
        context: Some("Klub".into()),
        ..Default::default()
    };
    assert!(!Preferences::read(&path)?.previews);
    std::fs::write(&path, br#"{"volume":65}"#)?;
    assert!(!Preferences::read(&path)?.previews);
    std::fs::write(&path, br#"{"previews":true}"#)?;
    alerts.apply_prefs(Preferences::read(&path));
    assert!(alerts.prefs.previews);
    alerts.notify(Kind::Message, "Jan", "Předchozí");
    std::fs::write(&path, b"{oops")?;
    alerts.apply_prefs(Preferences::read(&path));
    assert!(alerts.save_error.is_some() && alerts.toast.is_none());
    alerts.notify(Kind::Message, "Jan", "Ukázka");
    let toast = alerts.toast.unwrap();
    assert_eq!(toast.title, "Nová zpráva");
    assert_eq!(toast.text, "Otevři společný chat pro přečtení zprávy.");
    assert_eq!(alerts.unread, 2);
    Ok(())
}
