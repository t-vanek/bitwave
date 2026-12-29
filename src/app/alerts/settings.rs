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
        let parent = path
            .parent()
            .ok_or_else(|| anyhow::anyhow!("Neplatná cesta nastavení"))?;
        std::fs::create_dir_all(parent)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(temp.as_file_mut(), &self)?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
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
    pub(in crate::app) fn notification_options(&mut self, ui: &mut Ui) {
        let old = self.alerts.prefs;
        let mut dragging = self.ambient_options(ui);
        let a = &mut self.alerts;
        let p = &mut a.prefs;
        let mut retry = false;
        use settings_ui::{card, hint, switch};
        card(ui, |ui| {
            switch(
                ui,
                &mut p.thumbnail_actions,
                "Rychlé akce v náhledu na hlavním panelu",
            );
            hint(
                ui,
                "Najeď na ikonu BitWave na hlavním panelu. Pod náhledem okna můžeš ovládat hovor a sdílení.",
            );
            switch(ui, &mut p.reduced_motion, "Omezit pohyb");
            hint(
                ui,
                "Zastaví vlny a vypne přechody. Mluvčího dál označí barevný kroužek.",
            );
        });
        card(ui, |ui| {
            switch(
                ui,
                &mut p.visuals,
                "Zobrazovat oznámení v aplikaci a ve Windows",
            );
            ui.add_enabled_ui(p.visuals, |ui| {
                switch(ui, &mut p.windows_toasts, "Oznámení Windows na pozadí");
                switch(ui, &mut p.taskbar_badge, "Počet zpráv a hovory na hlavním panelu");
                switch(ui, &mut p.tray_badge, "Zprávy a hovory na ikoně u hodin");
                hint(ui, "Příchozí hovor má přednost. Po vyřízení hovoru se znovu ukáže počet nepřečtených zpráv.");
                switch(ui, &mut p.previews, "Ukázat odesílatele a text zprávy");
                switch(ui, &mut p.presence, "Upozornit na příchody a odchody");
                hint(ui, "Při sdílení celého monitoru BitWave v oznámeních skryje jména, názvy místností i text zpráv.");
            });
        });
        dragging |= a.sounds.options(ui, p);
        card(ui, |ui| {
            settings_ui::heading(ui, "Zprávy v místnostech");
            personal::messages_ui(ui, &mut p.messages);
            personal::chime_ui(ui, &mut p.chime);
        });
        card(ui, |ui| {
            if crate::store::EDITION {
                settings_ui::heading(ui, "Spouštění po přihlášení");
                hint(
                    ui,
                    "Zapni nebo vypni BitWave v části Aplikace po spuštění ve Windows. Aplikace se spustí pod ikonou u hodin.",
                );
                if ui.button("Otevřít nastavení Windows").clicked() {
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
        if let Some(e) = &a.save_error {
            ui.colored_label(ROSE, e);
            retry = ui.button("Zkusit uložit znovu").clicked();
        }
        let hide_previous = (old.previews && !p.previews)
            || (old.windows_toasts && !p.windows_toasts)
            || (old.visuals && !p.visuals);
        a.dirty |= old != *p;
        if hide_previous {
            a.clear_system();
        }
        if retry || (a.dirty && !dragging) {
            a.save_prefs();
            a.dirty = false;
        }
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
