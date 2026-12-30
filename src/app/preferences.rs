use super::*;
use crate::net::archive::storage::{self, Policy};
use crate::{
    audio::{Routing, Settings},
    video::Quality,
};
use std::{
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum Tab {
    Voice,
    General,
    Sharing,
    Notifications,
    Chat,
    Shortcuts,
    Network,
    // Separate modal sharing the desktop focus and dismissal state.
    Room,
    Updates,
    Identity,
    Storage,
    Security,
    Look,
    Performance,
    Logging,
}

#[derive(Default)]
pub(super) struct Panel {
    pub tab: Option<Tab>,
    last_app_tab: Option<Tab>,
    pub nav: settings_nav::Navigation,
    pub(super) logs: logging::Viewer,
    pub(super) access_jump: bool,
    pub editor: personal::Editor,
    pub look: personal::Look,
    pub(super) appearance: Appearance,
    pub(super) people_messages: Option<bool>,
    pub(super) chat: composer::Options,
    pub(super) look_page: appearance::Section,
    pub(super) transition: appearance::Transition,
    pub queue: crate::metrics::QueueMode,
    pub profile: crate::metrics::Profile,
    pub priority: crate::metrics::Priority,
    pub presets: VideoPresets,
    pub conserve_vram: bool,
    pub auto_pip: bool,
    pub auto_listen: bool,
    pub auto_away: social::AutoAway,
    pub(super) protection: endpoint_settings::Draft,
    disk: Option<std::sync::mpsc::Receiver<anyhow::Result<storage::Footprint>>>,
    measured: Option<storage::Footprint>,
    measure_failed: bool,
    optimize_failed: bool,
    gif_notice: Option<&'static str>,
    storage: Policy,
    disable_seeding: bool,
    path: Option<PathBuf>,
    pub(super) error: Option<String>,
    pub(super) dirty: bool,
    pub detector: display_survey::Detector,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct VideoPresets([Option<(Quality, crate::metrics::Priority)>; 5]);

#[test]
fn quality_is_restored_independently_for_each_profile() {
    use crate::metrics::{Priority, Profile::*};
    let mut presets = VideoPresets::default();
    let mut q = Quality::default();
    let mut p = Priority::Fixed;
    presets.switch(Auto, Desktop, &mut q, &mut p);
    assert_eq!(q.fps, 30);
    q.kbps = 4200;
    presets.switch(Desktop, Gaming, &mut q, &mut p);
    assert_eq!((q.fps, p), (60, Priority::Smooth));
    q.kbps = 32000;
    presets.switch(Gaming, Cinema, &mut q, &mut p);
    let mut restored: VideoPresets =
        serde_json::from_slice(&serde_json::to_vec(&presets).unwrap()).unwrap();
    restored.switch(Cinema, Desktop, &mut q, &mut p);
    assert_eq!((q.kbps, q.fps, p), (4200, 30, Priority::Resolution));
    restored.switch(Desktop, Gaming, &mut q, &mut p);
    assert_eq!((q.kbps, q.fps, p), (32000, 60, Priority::Smooth));
}

impl VideoPresets {
    pub fn switch(
        &mut self,
        from: crate::metrics::Profile,
        to: crate::metrics::Profile,
        quality: &mut Quality,
        priority: &mut crate::metrics::Priority,
    ) {
        use crate::metrics::{Priority, Profile};
        if from == to {
            return;
        }
        self.0[from as usize] = Some((*quality, *priority));
        if let Some((q, p)) = self.0[to as usize].filter(|(q, _)| q.validate().is_ok()) {
            (*quality, *priority) = (q, p);
            return;
        }
        // Keep the user's bitrate ceiling, resolution and colour on first use.
        *priority = match to {
            Profile::Desktop | Profile::Economy => {
                quality.fps = quality.fps.min(30);
                Priority::Resolution
            }
            Profile::Cinema => Priority::Resolution,
            Profile::Gaming => {
                quality.fps = 60;
                Priority::Smooth
            }
            Profile::Auto => Priority::Fixed,
        };
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Media {
    volunteer_fallback: bool,
    tcp_relay: String,
    network: crate::net::autonet::Options,
    storage: Policy,
    disable_seeding: bool,
    shortcuts: shortcuts::Config,
    ports: Routing,
    microphone: u8,
    volume: u8,
    filters: Settings,
    mix: crate::audio::MixSettings,
    look: personal::Look,
    appearance: Appearance,
    chat: composer::Options,
    auto_pip: bool,
    auto_listen: bool,
    auto_away: social::AutoAway,
    rooms_collapsed: bool,
    people_messages: Option<bool>,
    #[serde(deserialize_with = "read_app_tab")]
    last_app_tab: Option<Tab>,
    members_hidden: bool,
    members_shown: bool,
    queue: crate::metrics::QueueMode,
    profile: crate::metrics::Profile,
    priority: crate::metrics::Priority,
    presets: VideoPresets,
    conserve_vram: bool,
    quality: Quality,
}
// A newer or invalid tab must not make unrelated audio/video settings unreadable.
fn read_app_tab<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<Tab>, D::Error> {
    let value = <serde_json::Value as serde::Deserialize>::deserialize(input)?;
    Ok(serde_json::from_value(value)
        .ok()
        .filter(|tab| *tab != Tab::Room))
}

impl Default for Media {
    fn default() -> Self {
        Self {
            volunteer_fallback: false,
            tcp_relay: String::new(),
            network: Default::default(),
            storage: Policy::default(),
            disable_seeding: false,
            shortcuts: Default::default(),
            ports: Default::default(),
            microphone: 100,
            volume: 100,
            filters: Default::default(),
            mix: Default::default(),
            look: Default::default(),
            appearance: Appearance::default(),
            chat: Default::default(),
            auto_pip: false,
            auto_listen: false,
            auto_away: Default::default(),
            rooms_collapsed: false,
            people_messages: None,
            last_app_tab: None,
            members_hidden: false,
            members_shown: false,
            queue: Default::default(),
            profile: Default::default(),
            priority: Default::default(),
            presets: Default::default(),
            conserve_vram: false,
            quality: Default::default(),
        }
    }
}
impl Media {
    fn snapshot(app: &BitWave) -> Self {
        Self {
            volunteer_fallback: app.nodes.enabled,
            tcp_relay: app.nodes.tcp.clone(),
            network: app.nodes.options.clone(),
            storage: app.preferences.storage,
            disable_seeding: app.preferences.disable_seeding,
            shortcuts: app.keys.config,
            ports: app.ports.clone(),
            microphone: app.voice_settings.microphone.load(Ordering::Relaxed),
            volume: app.voice_settings.volume.load(Ordering::Relaxed),
            filters: app.voice_settings.get(),
            mix: app.voice_settings.mix.lock().unwrap().clone(),
            look: app.preferences.look,
            appearance: app.preferences.appearance,
            chat: app.preferences.chat,
            auto_pip: app.preferences.auto_pip,
            auto_listen: app.preferences.auto_listen,
            auto_away: app.preferences.auto_away,
            rooms_collapsed: app.hub.sidebar.collapsed,
            people_messages: app.preferences.people_messages,
            last_app_tab: app.preferences.last_app_tab,
            members_hidden: app.hub.members_hidden,
            members_shown: app.hub.members_shown,
            queue: app.preferences.queue,
            profile: app.preferences.profile,
            priority: app.preferences.priority,
            presets: app.preferences.presets.clone(),
            conserve_vram: app.preferences.conserve_vram,
            quality: app.quality,
        }
    }
    fn restore(self, app: &mut BitWave) {
        app.nodes.enabled = self.volunteer_fallback;
        app.nodes.tcp = self.tcp_relay;
        app.nodes.options = self.network;
        crate::net::autonet::configure(&app.nodes.options);
        app.preferences.storage = self.storage.valid();
        app.preferences.disable_seeding = self.disable_seeding;
        crate::files::set_sharing(!self.disable_seeding);
        storage::configure(app.preferences.storage);
        app.keys.config = self.shortcuts.sanitized();
        app.ports = self.ports;
        app.voice_settings
            .microphone
            .store(self.microphone.min(200), Ordering::Relaxed);
        app.voice_settings
            .volume
            .store(self.volume.min(100), Ordering::Relaxed);
        app.voice_settings.set(self.filters);
        let mut mix = self.mix;
        mix.normalize();
        *app.voice_settings.mix.lock().unwrap() = mix;
        app.preferences.look = self.look.resolve(Default::default());
        app.preferences.appearance = self.appearance.normalized();
        app.preferences.people_messages = self.people_messages;
        app.preferences.last_app_tab = self.last_app_tab;
        app.preferences.chat = self.chat.normalized();
        app.preferences.queue = self.queue;
        self.queue.configure();
        app.preferences.profile = self.profile;
        app.preferences.priority = self.priority;
        app.preferences.presets = self.presets;
        app.preferences.conserve_vram = self.conserve_vram;
        crate::metrics::PREPARE_ENCODER.store(!self.conserve_vram, Ordering::Relaxed);
        self.profile.configure(self.priority);
        app.preferences.auto_pip = self.auto_pip;
        app.preferences.auto_listen = self.auto_listen;
        app.preferences.auto_away = self.auto_away.normalized();
        app.hub.sidebar.collapsed = self.rooms_collapsed;
        app.hub.members_hidden = self.members_hidden;
        app.hub.members_shown = self.members_shown && !self.members_hidden;
        app.quality = if self.quality.validate().is_ok() {
            self.quality
        } else {
            Quality::default()
        };
    }
    fn write(&self, path: &Path) -> anyhow::Result<()> {
        crate::vault::save_settings(path, self)
    }
}

impl BitWave {
    pub(super) fn load_media_preferences(&mut self) {
        if let Ok(dir) = crate::vault::root() {
            self.read_media(dir.join("media.json"));
        } else {
            self.preferences.error =
                Some("Chybí složka LOCALAPPDATA. Změny vydrží jen do ukončení.".into());
        }
    }
    pub(super) fn read_media(&mut self, path: PathBuf) {
        let data = std::fs::read(&path);
        self.preferences.path = Some(path);
        match data {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => self.preferences.error = Some(format!("Nastavení nelze načíst. {e}")),
            Ok(bytes) => match serde_json::from_slice::<Media>(&bytes) {
                Ok(media) => media.restore(self),
                Err(_) => {
                    self.preferences.error =
                        Some("Poškozené nastavení zvuku a videa. Používám výchozí hodnoty.".into())
                }
            },
        }
    }
    pub(super) fn save_panel_layout(&mut self) {
        // A sidebar click should never replace a file we could not read.
        if self.preferences.error.is_none() {
            self.write_media();
        }
    }

    pub(super) fn flush_media(&mut self) {
        if !self.preferences.dirty {
            return;
        }
        self.preferences.dirty = false;
        self.preferences.nav.saved = None;
        storage::configure(self.preferences.storage);
        crate::files::set_sharing(!self.preferences.disable_seeding);
        crate::net::autonet::configure(&self.nodes.options);
        self.write_media();
        if self.preferences.path.is_some() && self.preferences.error.is_none() {
            self.preferences.nav.saved = Some(Instant::now());
        }
    }

    fn write_media(&mut self) {
        if let Some(path) = &self.preferences.path {
            self.preferences.error = Media::snapshot(self)
                .write(path)
                .err()
                .map(|e| {
                    Category::Storage.error("Uložení nastavení selhalo");
                    format!("Uložení selhalo. {e}")
                });
        }
    }
    pub(super) fn close_tabs(&mut self) {
        self.dismiss_settings(true);
    }

    fn dismiss_settings(&mut self, remember: bool) {
        if let Some(tab) = self.preferences.tab.take() {
            if tab == Tab::Logging {
                self.preferences.logs.release();
            }
            let changed =
                remember && tab != Tab::Room && self.preferences.last_app_tab != Some(tab);
            if changed {
                self.preferences.last_app_tab = Some(tab);
            }
            self.preferences.nav = Default::default();
            self.performance.benchmark.cancel();
            self.preferences.editor = Default::default();
            self.nodes.monitor = None;
            self.identity = Default::default();
            self.access.edit = Default::default();
            self.cancel_record();
            self.voice = Default::default();
            self.effects.preview = false;
            self.effects.global = false;
            if let Some(h) = &mut self.find.history {
                h.ambiences.flush();
            }
            self.alerts.stop_preview();
            self.alerts.flush_alerts();
            if changed && !self.preferences.dirty {
                self.save_panel_layout();
            } else {
                self.flush_media();
            }
        }
    }
    pub(super) fn open_app_settings(&mut self) {
        if self.preferences.tab.is_none() {
            self.open_tab(self.preferences.last_app_tab.unwrap_or(Tab::General));
        }
    }
    pub(super) fn open_tab(&mut self, tab: Tab) {
        if self.preferences.tab == Some(tab) {
            return;
        }
        // Switching pages within the same dialog should not write the file on every click.
        self.dismiss_settings(tab == Tab::Room);
        self.preferences.tab = Some(tab);
        self.preferences.access_jump = false;
        match tab {
            Tab::Identity => self.identity.reload(),
            Tab::Security => {
                self.preferences.protection = endpoint_settings::Draft::new(self.endpoint.policy())
            }
            Tab::Voice => self.scan_audio(),
            Tab::Sharing => {
                self.draft_quality = self.quality;
            }
            Tab::General => self.alerts.options(),
            Tab::Notifications => (),
            Tab::Chat | Tab::Shortcuts | Tab::Network | Tab::Look | Tab::Performance => (),
            Tab::Storage => {
                self.preferences.measured = None;
                self.preferences.disk = None;
                self.preferences.measure_failed = false;
                self.preferences.optimize_failed = false;
            }
            Tab::Room => {
                self.prepare_room();
            }
            Tab::Updates => self.refresh_updates(),
            Tab::Logging => self.preferences.logs.open(),
        }
    }
    pub(super) fn video_profile(
        &mut self,
        ctx: &Context,
        quality: Quality,
    ) -> display_survey::Profile {
        let (target, native) = if let Some(share) = &self.sharing {
            (self.source.target, *share.video.native.lock().unwrap())
        } else if let Some(g) = &self.gallery {
            let Some(source) = g.selected() else {
                return display_survey::Profile::default();
            };
            (source.target, g.native())
        } else {
            (screen::Target::Unavailable, None)
        };
        self.preferences
            .detector
            .inspect(ctx, target, native, quality)
    }

    fn recording_options(&self, ui: &mut Ui) {
        settings_ui::card(ui, |ui| {
            settings_ui::heading(ui, "Místní nahrávání");
            settings_ui::hint(
                ui,
                "Ukládá sdílený obraz a případný zvuk aplikace do složky Videa/BitWave. Mikrofon a hovor se neukládají. VP8 se vždy uloží do MKV.",
            );
            if self.room.sharing.is_some() {
                ui.label(format!("Místnost · {}", self.find.title));
            }
            if let Some(rec) = self.recording() {
                let (pending, message) = rec.status();
                if rec.requesting() || rec.active() {
                    let label = if rec.requesting() { "Zrušit žádost o nahrávání" } else { "Zastavit nahrávání" };
                    if ui.action_button(label).clicked() {
                        rec.stop();
                    }
                } else if pending {
                    ui.label("Dokončuji soubor…");
                } else if !rec.occupied() {
                    ui.horizontal_wrapped(|ui| {
                        for (mp4, label) in [(false, "Nahrávat MKV"), (true, "Nahrávat MP4")] {
                            if ui.action_button(label).clicked() {
                                self.start_recording(rec, mp4, &self.find.title);
                            }
                        }
                    });
                }
                if !message.is_empty() {
                    ui.label(message);
                }
            } else if self.room.sharing.is_some() && self.room.sharing != self.me {
                settings_ui::hint(ui, "Sdílející nepovolil nahrávání tohoto přenosu.");
            } else {
                settings_ui::hint(ui, "Před spuštěním sdílení zapni „Povolit nahrávání všem“. Záznam pak spustíš ručně na liště nebo tady.");
            }
        });
    }

    fn share_options(&mut self, ui: &mut Ui) -> bool {
        let live = self.sharing.is_some();
        let pending = self.draft_quality != self.quality;
        self.preferences.nav.confirm_quality =
            live || (pending && self.preferences.nav.confirm_quality);
        let explicit = self.preferences.nav.confirm_quality;
        if explicit && self.preferences.nav.section == 1 {
            self.preferences.nav.quality_valid = !live
                || self
                    .video_profile(ui.ctx(), self.draft_quality)
                    .output(self.draft_quality)
                    .is_ok();
        }
        if self.preferences.nav.section == 1 {
            settings_ui::card(ui, |ui| {
                if performance::profiles(
                    ui,
                    &mut self.preferences,
                    &mut self.quality,
                    explicit
                        || self.hub.video_stats().is_some_and(|(_, mine, _)| mine)
                        || self.performance.benchmark.running(),
                ) {
                    self.draft_quality = self.quality;
                }
            });
            return explicit;
        }
        let advanced = self.preferences.nav.section == 2;
        if !advanced && !explicit {
            settings_ui::card(ui, |ui| {
                settings_ui::heading(ui, "Profil videa");
                let panel = &mut self.preferences;
                let before = panel.profile;
                let busy = self.performance.benchmark.running()
                    || self.hub.video_stats().is_some_and(|(_, mine, _)| mine);
                ui.add_enabled_ui(!busy, |ui| {
                    performance::profile_buttons(ui, &mut panel.profile);
                });
                if before != panel.profile {
                    panel.presets.switch(before, panel.profile, &mut self.quality, &mut panel.priority);
                    panel.profile.configure(panel.priority);
                    self.draft_quality = self.quality;
                }
                settings_ui::hint(ui, performance::profile_hint(panel.profile));
            });
        }
        let profile = self.video_profile(ui.ctx(), self.draft_quality);
        let q = self.local.quality(self.quality);
        ui.horizontal_wrapped(|ui| {
            let room = if self.in_room() {
                self.find.title.as_str()
            } else {
                "Výchozí kvalita"
            };
            ui.colored_label(
                swatch().accent,
                format!("{room}  ·  {}  ·  {}", q.label(), q.color.label()),
            );
            if !live
                && !explicit
                && self.in_room()
                && !self.social.open
                && self.role_allows_share()
                && !self.dm_calling()
                && self.gallery.is_none()
                && self.room.sharing.is_none()
                && !self.requesting
                && !self.hub.controlling_other()
                && ui.action_button("Vybrat zdroj…").clicked()
            {
                self.guard_settings(settings_nav::Destination::Source);
            }
        });
        let native = profile.native;
        if self.local.quality(self.quality) != self.quality {
            settings_ui::hint(
                ui,
                "Některé volby přebírá video z nastavení místnosti. Tady měníš základ pro všechny místnosti.",
            );
        }
        let valid = settings_ui::card(ui, |ui| {
            if live {
                settings_ui::heading(ui, "Probíhající sdílení");
            }
            if advanced {
                return Self::quality_ui(ui, &mut self.draft_quality, &profile);
            }
            Self::picture_size(ui, &mut self.draft_quality, &profile);
            settings_ui::hint(ui, "Pro běžnou práci stačí 30 FPS. Pro rychlý pohyb zvol 60 FPS.");
            match profile.output(self.draft_quality) {
                Err(reason) if live => {
                    ui.colored_label(AMBER, reason);
                    false
                }
                _ => true,
            }
        });
        if let Some((_, h)) = native
            && h < self.draft_quality.height
            && h >= crate::video::MIN_HEIGHT
        {
            ui.label(
                RichText::new(format!(
                    "Zvoleno {}p. Tento zdroj umožňuje nejvýše {}p.",
                    self.draft_quality.height,
                    h & !1
                ))
                .color(swatch().sub),
            );
        } else if !live && self.gallery.is_none() && native.is_some() {
            ui.label(RichText::new("Rozsah určuje nejvyšší připojený monitor. Menší okno omezí jen výsledný obraz.").color(swatch().sub));
        }
        self.preferences.nav.quality_valid = valid || !live;
        if explicit && !live {
            ui.label("Přenos skončil. Návrh můžeš použít pro příští sdílení nebo zahodit.");
        }
        if advanced {
            if !explicit {
                self.quality = self.draft_quality;
            }
            return explicit;
        }
        settings_ui::card(ui, |ui| {
            use crate::video::PictureEffect::*;
            settings_ui::heading(ui, "Obraz a zvuk aplikace");
            let effects = &mut self.draft_quality.effects;
            ui.horizontal_wrapped(|ui| {
                for (value, label) in [
                    (Original, "Bez filtru"),
                    (Gray, "Černobílý"),
                    (Vivid, "Živé barvy"),
                    (Warm, "Teplé barvy"),
                ] {
                    ui.selectable_value(&mut effects.picture, value, label);
                }
            });
            ui.add(
                eframe::egui::Slider::new(&mut effects.volume, 0..=200)
                    .suffix(" %")
                    .text("Hlasitost aplikace"),
            );
            settings_ui::switch(ui, &mut effects.mono, "Sloučit kanály do mono");
            settings_ui::hint(
                ui,
                "Zvuk se přenáší jen při sdílení okna se zapnutým zvukem. Nad 100 % může dojít ke zkreslení.",
            );
        });
        if !explicit {
            self.quality = self.draft_quality;
        }
        settings_ui::card(ui, |ui| {
            settings_ui::switch(
                ui,
                &mut self.preferences.auto_pip,
                "Obraz v obraze při minimalizaci",
            );
            settings_ui::hint(
                ui,
                "Otevře právě sledovaný přenos nad ostatními okny. Při skrytí do oznamovací oblasti se zavře.",
            );
        });
        explicit
    }

    fn confirm_storage(&mut self, ctx: &Context) {
        let mut enable = false;
        let mut cancel = false;
        let mut backup = None;
        let m=window_modal(Id::new("confirm-compact"),22).show(ctx,|ui|{
            settings_ui::control_style(ui);
            ui.set_width(465.);
            ui.heading("Trvale komprimovat podpisy?");
            let history=self.find.saved();
            ui.label(format!("Uložené místnosti · {}. Volba platí i pro další uložené místnosti.",history.entries.len()));
            ui.colored_label(ROSE,"Po zavření místnosti budou původní podpisy v úplných skupinách nahrazeny důkazy. Vypnutí je neobnoví.");
            if self.session.is_some(){ui.label("Pro zálohu nejdřív opusť místnost. V seznamu vyber Další možnosti → Zálohovat místnost.");}
            else if !history.entries.is_empty() {
                ui.collapsing("Nejdřív zálohovat místnost",|ui|{
                    ScrollArea::vertical().max_height(136.).show(ui,|ui|{
                        for e in &history.entries{
                            if ui.add_enabled(self.hub.by_code(&e.code).is_none(),controls::secondary(&e.title)).on_disabled_hover_text("Nejdřív opusť tuto místnost.").clicked(){backup=Some(e.clone());}
                        }
                    });
                });
            }
            ui.horizontal(|ui|{
                cancel=ui.action_button("Zrušit").clicked();
                enable=ui.action_button(RichText::new("Zapnout pro všechny místnosti").color(ROSE)).clicked();
            });
        });
        if enable {
            self.preferences.storage.permanent_groups = true;
            self.preferences.dirty = true;
            self.flush_media();
        }
        if enable || cancel || m.should_close() || backup.is_some() {
            self.preferences.nav.confirm_storage = false;
        }
        if let Some(entry) = backup {
            self.backup_from_settings(entry);
        }
    }

    fn storage_options(&mut self, ui: &mut Ui) {
        fn size(bytes: u64) -> String {
            if bytes < 1024 {
                format!("{bytes} B")
            } else if bytes >= storage::GIB {
                format!("{:.2} GiB", bytes as f64 / storage::GIB as f64)
            } else if bytes >= 1 << 20 {
                format!("{:.1} MiB", bytes as f64 / 1048576.)
            } else {
                format!("{:.1} KiB", bytes as f64 / 1024.)
            }
        }
        let prefs = &mut self.preferences;
        let policy = &mut prefs.storage;
        use settings_ui::{card, heading, hint, switch};
        card(ui, |ui| {
            if self.session.is_some() {
                ui.collapsing("Statistiky přenosu historie",|ui|{
            let t = self.ledger.storage.traffic;
            if t.batches > 0 {
                ui.label(format!(
                    "{} záznamů ve {} dávkách   ·   Ověřená data {}   ·   Průměr {:.1} ms na dávku",
                    t.objects,
                    t.batches,
                    size(t.bytes),
                    t.elapsed.as_secs_f64() * 1000. / t.batches as f64
                ));
                ui.label(RichText::new(format!("Úspora na podpisech odesílatele historie  {}",size(t.avoided))).color(swatch().sub)).on_hover_text("Porovnání s jedním podpisem a veřejným klíčem na každý záznam. Nezahrnuje režii přenosu. Čas zahrnuje stažení a ověření.");
            } else {
                ui.label("Zatím nebyla přijata žádná dávka historie.");
            }
            });
            }
            if self.session.is_none() || !self.ledger.persistent {
                ui.label("Přehled využití se zobrazí po otevření uložené místnosti.");
                return;
            }
            if let Some(rx) = &prefs.disk {
                match rx.try_recv() {
                    Ok(Ok(measured)) => {
                        Category::Storage.record("Změřeno využití úložiště místnosti");
                        prefs.measured = Some(measured);
                        prefs.disk = None;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => ui
                        .ctx()
                        .request_repaint_after(std::time::Duration::from_millis(100)),
                    _ => {
                        prefs.measure_failed = true;
                        Category::Storage.error("Měření využití úložiště selhalo");
                        prefs.disk = None;
                    }
                }
            }
            let u = &self.ledger.storage;
            ui.label(
                RichText::new("Aktuální místnost")
                    .size(17.)
                    .color(swatch().text),
            );
            ui.label(format!(
                "Přijaté přílohy  {}   ·   Vlastní  {}   ·   K opětovnému stažení  {}",
                size(u.received),
                size(u.owned),
                u.missing
            ));
            ui.horizontal_wrapped(|ui| {
            if let Some(d) = &prefs.measured {
                ui.label(format!(
                    "Soubory celkem {}   ·   Zprávy {}   ·   Segmenty {}   ·   Obnova {}   ·   Kontrolní body {}",
                    size(d.posts + d.dag + d.checkpoints),
                    size(d.posts),
                    size(d.dag-d.recovery),size(d.recovery),
                    size(d.checkpoints)
                ));
            } else if prefs.measure_failed {
                ui.label("Velikost souborů nelze načíst.");
            } else {
                ui.label("Počítám velikost souborů…");
            }
            if prefs.disk.is_none()
                && ((!prefs.measure_failed && prefs.measured.is_none())
                    || ui.action_button("Přeměřit").clicked())
            {
                let room = self.ticket.clone();
                let (tx, rx) = std::sync::mpsc::channel();
                prefs.disk = Some(rx);
                prefs.measure_failed = false;
                std::thread::spawn(move || {
                    let _ = tx.send(storage::Footprint::measure(&room));
                });
                ui.ctx().request_repaint();
            }
        });
            if let Some((free, estimate)) = prefs.measured.as_ref().and_then(|d| d.disk) {
                ui.label(format!(
                    "Volné místo   {}   ·   odhad pro trvalou kompakci   {}",
                    size(free),
                    size(estimate)
                ));
                if policy.permanent_groups && free < estimate {
                    ui.colored_label(ROSE, "Kompakce se odloží. Uvolni místo a zvol Přeměřit.");
                }
            }
            if prefs.measured.as_ref().is_some_and(|s| s.postponed) {
                ui.colored_label(ROSE,"Poslední trvalá kompakce se nedokončila. Zkontroluj místo na disku a přístup k souborům místnosti.");
            }
            if let Some((before, after)) = prefs.measured.as_ref().and_then(|d| d.last_compaction) {
                ui.label(format!("Poslední trvalá kompakce   {} → {}   ·   uvolněno {}",size(before),size(after),size(before.saturating_sub(after))))
                .on_hover_text("Velikost souborů archivu před a po dokončení kompakce, včetně obnovovacích kopií. Nezahrnuje zálohy místností.");
            }
            ui.collapsing("Podrobnosti o podpisech a Merkle DAG",|ui|{
        ui.label(format!("Podpisy v DAG  {}   ·   ML-DSA-65  {}   ·   Ed25519  {}",size(u.ml_bytes+u.ed_bytes),size(u.ml_bytes),size(u.ed_bytes)))
            .on_hover_text("Každou událost počítáme jednou. Veřejné klíče, kopie a podpisy kontrolních bodů jsou mimo tento údaj.");
        ui.label(format!(
            "Merkle skupiny po 32 událostech   {} ověřeno   ·   {} čeká na podpis",
            u.groups, u.waiting
        ));
        ui.label(format!("Trvale seskupeno   {}   ·   ML-DSA-65 po seskupení   {}   ·   úspora podpisů   {}",u.permanent,size(u.active_ml),size(u.ml_bytes-u.active_ml)))
            .on_hover_text("Rozdíl vůči individuálním podpisům ML-DSA-65 bez započtení metadat a obnovovacích kopií. Skutečnou velikost souborů zobrazí Přeměřit.");
        ui.label(format!("Záznamy reakcí s podpisem uzlu DAG  {}",u.vote_proofs))
            .on_hover_text("Počet nejnovějších podepsaných sad reakcí v uložených zprávách. Zahrnuje i odebrání poslední reakce.");
        });
            let fraction = u.received as f32 / (policy.gib as u64 * storage::GIB) as f32;
            ui.add(
                eframe::egui::ProgressBar::new(fraction.min(1.))
                    .fill(swatch().accent)
                    .desired_height(6.),
            );
            ui.label(
                RichText::new(format!(
                    "Zprávy včetně příloh před kompakcí  {}   ·   Události v DAG  {}",
                    size(u.bodies),
                    self.ledger.events
                ))
                .color(swatch().sub),
            );
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !u.cleaning && !self.ledger.failed && self.ledger.repairing.is_none(),
                        controls::secondary(if prefs.optimize_failed {
                            "Zopakovat úklid"
                        } else {
                            "Optimalizovat podle limitů"
                        }),
                    )
                    .clicked()
                {
                    storage::configure(*policy);
                    prefs.optimize_failed = self
                        .session
                        .as_ref()
                        .is_none_or(|s| s.tx.try_send(Input::Optimize).is_err());
                }
                if prefs.optimize_failed {
                    ui.colored_label(ROSE, "Úklid se nepodařilo spustit.");
                } else if u.cleaning {
                    ui.label("Probíhá úklid…");
                } else if u.runs > 0 {
                    ui.label(format!(
                        "Uvolněné přílohy při poslední kontrole  {}",
                        size(u.released)
                    ));
                }
            });
        });
        card(ui, |ui| {
            heading(ui, "Přenos souborů");
            let mut enabled = !prefs.disable_seeding;
            switch(ui, &mut enabled, "Sdílet stažené bloky s ostatními členy");
            prefs.disable_seeding = !enabled;
            hint(
                ui,
                "Ve stejné místnosti se sdílenou historií mohou ostatní stahovat ověřené části souboru z tohoto počítače už během stahování. Sdílení využívá tvůj upload a zastaví se při zamčení nebo odpojení.",
            );
            hint(
                ui,
                "Vypnutím zastavíš další poskytování přijatých souborů ve všech místnostech. Tvoje vlastní nabídky zůstanou dostupné.",
            );
        });
        card(ui, |ui| {
            heading(ui, "GIFy z GIPHY");
            hint(
                ui,
                "Šifrovaná mezipaměť na zařízení uchová až 16 GIFů. GIFy starší 7 dnů se při dalším použití smažou. Historie zpráv zůstane beze změny.",
            );
            if ui.action_button("Vymazat mezipaměť GIFů").clicked() {
                prefs.gif_notice = Some(if media::clear_gif_cache().is_ok() {
                    "Mezipaměť GIFů byla vymazána."
                } else {
                    "Mezipaměť se nepodařilo úplně vymazat."
                });
            }
            if let Some(note) = prefs.gif_notice {
                hint(ui, note);
            }
        });
        card(ui, |ui| {
            heading(ui, "Přijaté přílohy");
            switch(ui, &mut policy.automatic, "Automaticky uvolňovat místo");
            settings_ui::slider_row(
                ui,
                "Doba uchování",
                Slider::new(&mut policy.days, 1..=3650)
                    .logarithmic(true)
                    .suffix(" dní"),
            );
            settings_ui::slider_row(
                ui,
                "Limit na místnost",
                Slider::new(&mut policy.gib, 1..=1000)
                    .logarithmic(true)
                    .suffix(" GiB"),
            );
            hint(
                ui,
                "Úklid odstraní staré přijaté přílohy. Při překročení limitu začne od nejstarších. Tvoje přílohy, zprávy a podpisy zůstanou uložené.",
            );
            ui.colored_label(
                IRIS,
                "Pro opětovné stažení musí být online někdo s kopií přílohy.",
            );
        });
        card(ui, |ui| {
            ui.horizontal(|ui| {
                heading(ui, "Autorské podpisy");
                ui.colored_label(ROSE, "Experimentální");
            });
            hint(
                ui,
                "Při zavření místnosti nahradí BitWave každých 32 podpisů ML-DSA-65 podepsaným kořenem a důkazy. Funkce nemá nezávislý audit.",
            );
            ui.colored_label(
                ROSE,
                "Odstranění originálů je nevratné. Nejdřív si ulož zálohu místnosti.",
            );
            if policy.permanent_groups {
                if ui.action_button("Zastavit další kompresi").clicked() {
                    policy.permanent_groups = false;
                }
            } else if ui.action_button("Nastavit trvalou kompresi…").clicked() {
                prefs.nav.confirm_storage = true;
            }
        });
    }
    pub(super) fn settings_window(&mut self, ctx: &Context) {
        use settings_nav::Destination::{Close, Page};
        self.continue_after_auth();
        let Some(mut tab) = self.preferences.tab else {
            return;
        };
        let room = tab == Tab::Room;
        if room
            && self.preferences.editor.detached.is_none()
            && !self
                .me
                .is_some_and(|id| self.room.members.contains_key(&id))
        {
            self.close_tabs();
            return;
        }
        let before = (!room).then(|| Media::snapshot(self));
        let id = if room {
            Id::new((
                "room-settings",
                self.tab_id,
                self.preferences
                    .editor
                    .detached
                    .as_ref()
                    .map(|(key, _)| *key),
            ))
        } else {
            Id::new("settings")
        };
        let mut close = false;
        let mut jump = None;
        let mut apply = false;
        let offset = caption::reserved(ctx) * 0.5;
        let mut media_changed = false;
        let modal = window_modal(id, 0)
            .area(Modal::default_area(id).anchor(Align2::CENTER_CENTER, vec2(0., offset)))
            .show(ctx, |ui| {
                // Single-line inputs surrender focus on Enter while being drawn.
                let submit_search = settings_nav::submit_search(ui);
                let (mut body, footer, dismissed) = if room {
                    let editor = &self.preferences.editor;
                    let title = editor
                        .detached
                        .as_ref()
                        .map_or(self.find.title.as_str(), |(_, name)| name);
                    settings_ui::room_shell(ui, title, &mut self.preferences.nav.query)
                } else {
                    settings_ui::app_shell(ui, &mut tab, &mut self.preferences.nav.query)
                };
                close = dismissed;
                if self.preferences.tab != Some(tab) {
                    self.guard_settings(Page(tab, 0, ""));
                    tab = self.preferences.tab.unwrap_or(tab);
                }
                let searching = !self.preferences.nav.query.trim().is_empty();
                if room {
                    self.room_navigation(ui, &mut body, submit_search);
                }
                if searching {
                    self.effects.preview = false;
                    if !room {
                        let mut results = ui
                            .new_child(UiBuilder::new().max_rect(body).id_salt("setting-results"));
                        ScrollArea::vertical().show(&mut results, |ui| {
                            ui.set_width(body.width() - 12.);
                            jump = settings_nav::search(
                                ui,
                                &self.preferences.nav.query,
                                submit_search,
                            );
                        });
                    }
                    let mut bar = ui.new_child(
                        UiBuilder::new()
                            .max_rect(footer)
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    if bar.action_button("Zpět do nastavení").clicked() {
                        self.preferences.nav.query.clear();
                    }
                    settings_ui::hint(&mut bar, "Enter otevře první výsledek · Esc zruší hledání");
                    return;
                }
                let sections = settings_nav::sections(tab);
                if !sections.is_empty() {
                    let mut tabs =
                        ui.new_child(UiBuilder::new().max_rect(body.with_max_y(body.top() + 34.)));
                    tabs.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.;
                        for (i, &(name, glyph)) in sections.iter().enumerate() {
                            let w = ((body.width() - 15.) / sections.len() as f32).min(168.);
                            if icon_tab_button(
                                ui,
                                w,
                                name,
                                glyph,
                                self.preferences.nav.section == i,
                            )
                            .clicked()
                            {
                                self.preferences.nav.section = i;
                                self.effects.preview = false;
                                if tab == Tab::Voice {
                                    self.voice = Default::default();
                                    self.scan_audio();
                                }
                            }
                        }
                    });
                    body.min.y += 42.;
                }
                let section = self.preferences.nav.section;
                if tab == Tab::Look {
                    let mut tabs =
                        ui.new_child(UiBuilder::new().max_rect(body.with_max_y(body.top() + 34.)));
                    self.preferences.look_page.tabs(&mut tabs);
                    body.min.y += 42.;
                }
                let mut page = ui.new_child(UiBuilder::new().max_rect(body).id_salt((
                    "settings",
                    tab as u8,
                    section,
                    if tab == Tab::Look {
                        self.preferences.look_page as u8
                    } else {
                        self.preferences.editor.section as u8
                    },
                )));
                if self.alerts.prefs.reduced_motion {
                    page.style_mut().animation_time = 0.;
                }
                // Read the mode before with_owner returns to the selected chat.
                let mut live_share = false;
                let focus = self.preferences.nav.focus.take();
                if let Some(target) = focus {
                    ctx.data_mut(|d| d.insert_temp(Id::new("setting-anchor"), target));
                }
                let mut scroll = ScrollArea::vertical()
                    .id_salt("content")
                    .max_height(body.height())
                    .auto_shrink([false, false])
                    .show(&mut page, |ui| {
                        // Events own their scrollbar inside the table.
                        ui.set_width(if tab == Tab::Logging && section == 0 {
                            body.width()
                        } else {
                            body.width() - 10.
                        });
                        if focus == Some("") {
                            ui.scroll_to_cursor(Some(Align::Min));
                        }
                        match tab {
                            Tab::Identity => self.identity_ui(ui),
                            Tab::Security => self.endpoint_options(ui),
                            Tab::Storage => self.storage_options(ui),
                            Tab::Voice if section == 1 => self.ambient_settings(ui),
                            Tab::Voice => self.with_owner(|a| a.voice_options(ui)),
                            Tab::Sharing => {
                                // Recording follows the selected room, even with a parked call.
                                let recording_first = section == 0 && self.room.sharing.is_some();
                                if recording_first {
                                    self.recording_options(ui);
                                }
                                self.with_owner(|a| live_share = a.share_options(ui));
                                if section == 0 && !recording_first {
                                    self.recording_options(ui);
                                }
                            }
                            Tab::General => {
                                self.notification_options(ui);
                                self.availability_options(ui);
                            }
                            Tab::Notifications => self.notification_options(ui),
                            Tab::Chat => {
                                if section == 4 {
                                    settings_ui::card(ui, chat_render::diagnostics);
                                } else {
                                    self.preferences.chat.settings(
                                        ui,
                                        &mut self.spellbook,
                                        section,
                                    );
                                }
                            }
                            Tab::Shortcuts => self.with_owner(|a| a.shortcuts_ui(ui)),
                            Tab::Network => self.node_options(ui),
                            Tab::Room => self.personal_options(ui),
                            Tab::Look => self.appearance_options(ui),
                            Tab::Updates => self.updates_ui(ui),
                            Tab::Performance => self.performance_ui(ui),
                            Tab::Logging => {
                                self.preferences.logs.show(ui, body.height(), section);
                                if std::mem::take(&mut self.preferences.logs.go_events) {
                                    self.preferences.nav.section = 0;
                                    ctx.request_repaint();
                                }
                            }
                        }
                    });
                if focus.is_some() {
                    ctx.data_mut(|d| d.remove::<&'static str>(Id::new("setting-anchor")));
                }
                media_changed = before.as_ref().is_some_and(|b| *b != Media::snapshot(self));
                let mut footer_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(footer)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                footer_ui.scope(|ui| {
                    if room {
                        self.room_footer(ui);
                        return;
                    }
                    if tab == Tab::Security {
                        close |= self.endpoint_actions(ui);
                        return;
                    }
                    if let Some(error) = self.alerts.save_error.as_deref() {
                        settings_ui::save_error(
                            ui,
                            [footer.width() - 310., 32.],
                            "Uložení oznámení selhalo",
                            error,
                        );
                        if ui.action_button("Uložit znovu").clicked() {
                            self.alerts.retry_save();
                        }
                    } else if let Some(e) = &self.preferences.error {
                        settings_ui::save_error(ui, [footer.width() - 275., 32.], e, e);
                        if self.preferences.path.is_some()
                            && ui.action_button("Uložit znovu").clicked()
                        {
                            self.preferences.dirty = true;
                        }
                    } else {
                        if live_share && self.draft_quality != self.quality {
                            if ui
                                .add_enabled(
                                    self.preferences.nav.quality_valid,
                                    controls::secondary("Použít změny"),
                                )
                                .clicked()
                            {
                                apply = true;
                            }
                            if ui.action_button("Zahodit").clicked() {
                                self.draft_quality = self.quality;
                            }
                        }
                        let hint = match tab {
                            Tab::Identity => "Soukromé klíče chrání Windows.",
                            Tab::Sharing if live_share && self.draft_quality != self.quality => {
                                "Čeká na potvrzení"
                            }
                            _ if self.preferences.dirty || self.alerts.dirty || media_changed => {
                                "Ukládám…"
                            }
                            _ if self
                                .preferences
                                .nav
                                .saved
                                .is_some_and(|t| t.elapsed() < Duration::from_secs(3)) =>
                            {
                                "Uloženo"
                            }
                            Tab::Performance if self.performance.benchmark.running() => {
                                "Probíhá měření · před odchodem potvrď zastavení"
                            }
                            Tab::Network => "Síťové volby se ukládají automaticky.",
                            Tab::Logging => {
                                self.preferences.logs.footer(ui, section);
                                ""
                            }
                            Tab::Updates => "",
                            Tab::Sharing if live_share => "Změny kvality vyžadují potvrzení.",
                            Tab::Sharing => "Změny se ukládají ihned pro příští sdílení.",
                            _ => "Změny se ukládají automaticky.",
                        };
                        if hint == "Ukládám…" {
                            ctx.request_repaint();
                        }
                        if !hint.is_empty() {
                            settings_ui::hint(ui, hint);
                        }
                        let max_y = scroll.content_size.y - scroll.inner_rect.height();
                        if tab == Tab::Look && max_y > 2. {
                            let more = scroll.state.offset.y + 2. < max_y;
                            let label = if more
                                && self.preferences.look_page == appearance::Section::Style
                            {
                                "Ukázka písma ↓"
                            } else if more {
                                "Další volby ↓"
                            } else {
                                "Nahoru ↑"
                            };
                            if ui
                                .link(RichText::new(label).color(swatch().accent))
                                .clicked()
                            {
                                scroll.state.offset.y = if more { max_y } else { 0. };
                                scroll.state.store(ctx, scroll.id);
                                ctx.request_repaint();
                            }
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close |= ui
                            .add_sized(
                                [144., TEXT_BOX_HEIGHT],
                                settings_ui::primary(if self.confirm {
                                    "Zpět k výběru"
                                } else {
                                    "Hotovo"
                                }),
                            )
                            .clicked();
                    });
                });
            });
        if apply {
            self.apply_quality_draft();
        }
        if before.is_some() {
            self.preferences.dirty |= media_changed;
            if !ctx.input(|i| i.pointer.primary_down()) {
                self.flush_media();
            }
        }
        if room && self.preferences.editor.studio.migrate && self.in_room() {
            let live_only = self.find.live_only || crate::net::live_only(&self.ticket);
            let title = self.find.title.clone();
            self.close_tabs();
            self.add_room();
            self.new_managed_room(title, live_only);
        } else if room && self.preferences.editor.confirm.is_some() {
            self.confirm_room_action(ctx);
        } else if self.preferences.nav.confirm_storage {
            self.confirm_storage(ctx);
        } else if self.preferences.nav.pending.is_some() {
            self.confirm_navigation(ctx);
        } else if let Some(to) = jump {
            self.guard_settings(to);
        } else if close || modal.should_close() {
            if !self.preferences.nav.query.is_empty() && !close {
                self.preferences.nav.query.clear();
            } else if room {
                self.request_room_action(room_settings::Action::Close);
            } else {
                self.guard_settings(Close);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{audio::Noise, video::Color};

    #[test]
    fn app_settings_remember_global_page_but_never_room_or_unknown_pages() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("media.json");
        let mut app = BitWave::default();
        app.read_media(path.clone());
        app.open_app_settings();
        assert_eq!(app.preferences.tab, Some(Tab::General));
        app.open_tab(Tab::Chat);
        app.close_tabs();
        app.find.history = Some(Default::default());
        app.open_tab(Tab::Room);
        app.open_app_settings();
        assert_eq!(app.preferences.tab, Some(Tab::Room));
        app.close_tabs();
        let mut restored = BitWave::default();
        restored.read_media(path);
        restored.open_app_settings();
        assert_eq!(restored.preferences.tab, Some(Tab::Chat));
        for value in ["Room", "FuturePage"] {
            let media: Media = serde_json::from_value(serde_json::json!({
                "last_app_tab": value, "volume": 42
            }))?;
            assert_eq!(media.last_app_tab, None);
            assert_eq!(media.volume, 42);
        }
        Ok(())
    }

    #[test]
    fn settings_search_enter_and_escape_keep_room_drafts_and_hide_empty_groups() {
        use crate::net::custom::Slot;
        use eframe::egui::Event as E;
        use personal::Section;
        use room_settings::Action::Page;
        let ctx = Context::default();
        let frame = |app: &mut BitWave, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 860., 620.)),
                    events,
                    ..Default::default()
                },
                |ctx| app.settings_window(ctx),
            )
        };
        let key = |key| E::Key {
            key,
            modifiers: if key == Key::F {
                Modifiers::CTRL | Modifiers::COMMAND
            } else {
                Modifiers::NONE
            },
            physical_key: None,
            pressed: true,
            repeat: false,
        };
        let search = |app: &mut BitWave, query: &str| {
            frame(app, vec![key(Key::F)]);
            frame(app, vec![E::Text(query.into())]);
            assert_eq!(app.preferences.nav.query, query);
            frame(app, vec![])
        };
        let has = |out: &FullOutput, label: &str| {
            out.shapes
                .iter()
                .any(|e| matches!(&e.shape, Shape::Text(t) if t.galley.text() == label))
        };
        let mut app = interaction::studio_fixture(Slot::Style);
        app.request_room_action(Page(Section::Video));
        app.preferences.editor.draft.fps = Some(24);
        for _ in 0..4 {
            frame(&mut app, vec![]);
        }
        let out = search(&mut app, "zvuk");
        let result_y = |name: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == name => Some(t.pos.y),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Chybí výsledek: {name}"))
        };
        assert!(result_y("Zvukové pozadí") < result_y("Emoji a zvuky"));
        assert!(result_y("Emoji a zvuky") < result_y("Hovor"));
        assert!(result_y("Hovor") < result_y("Oznámení"));
        frame(&mut app, vec![key(Key::Enter)]);
        assert_eq!(app.preferences.editor.section, Section::Ambient);
        assert_eq!(app.preferences.editor.draft.fps, Some(24));

        let out = search(&mut app, "Mikrofon sum");
        assert!(has(&out, "Jen pro mě") && has(&out, "Hovor"));
        assert!(!has(&out, "Pro členy místnosti") && !has(&out, "Video"));
        frame(&mut app, vec![key(Key::Enter)]);
        assert_eq!(app.preferences.editor.section, Section::Audio);
        assert!(app.preferences.nav.query.is_empty());
        assert_eq!(app.preferences.editor.draft.fps, Some(24));

        let out = search(&mut app, "xyzxyz");
        assert!(!has(&out, "Jen pro mě") && !has(&out, "Pro členy místnosti"));
        frame(&mut app, vec![key(Key::Enter)]);
        assert_eq!(app.preferences.nav.query, "xyzxyz");
        frame(&mut app, vec![key(Key::Escape)]);
        assert!(app.preferences.nav.query.is_empty());
        assert!(app.preferences.editor.confirm.is_none());
        assert_eq!(app.preferences.tab, Some(Tab::Room));

        let out = search(&mut app, "heslo");
        assert!(!has(&out, "Jen pro mě") && has(&out, "Pro členy místnosti"));
        frame(&mut app, vec![key(Key::Enter)]);
        assert!(app.preferences.editor.confirm == Some(Page(Section::Access)));
        assert_eq!(app.preferences.editor.section, Section::Audio);
        assert_eq!(app.preferences.editor.draft.fps, Some(24));

        let mut global = BitWave::default();
        global.open_tab(Tab::Look);
        for _ in 0..4 {
            frame(&mut global, vec![]);
        }
        search(&mut global, "diakritika");
        frame(&mut global, vec![key(Key::Escape)]);
        assert!(global.preferences.nav.query.is_empty());
        assert_eq!(global.preferences.tab, Some(Tab::Look));
        search(&mut global, "diakritika");
        frame(&mut global, vec![key(Key::Enter)]);
        assert_eq!(global.preferences.tab, Some(Tab::Chat));
        assert_eq!(global.preferences.nav.section, 2);
        search(&mut global, "logovani");
        frame(&mut global, vec![key(Key::Enter)]);
        assert_eq!(global.preferences.tab, Some(Tab::Logging));
    }

    #[test]
    fn old_bit_rates_and_room_modes_survive_migration() {
        use crate::{metrics::RateMode, net::history::ambience::Personal};
        let mut q: Quality = serde_json::from_str(r#"{"adaptive":false,"kbps":17100}"#).unwrap();
        assert_eq!(q.mode(), RateMode::Manual);
        let mut p: Personal = serde_json::from_str(r#"{"adaptive":true}"#).unwrap();
        assert_eq!(p.quality(q).mode(), RateMode::Quality);
        assert_eq!(p.quality(q).kbps, 17100);
        for mode in RateMode::ALL {
            p.set_mode_override(Some(mode));
            let restored: Personal =
                serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
            assert_eq!(restored.quality(q).mode(), mode);
            q.set_mode(mode);
            let restored: Quality =
                serde_json::from_slice(&serde_json::to_vec(&q).unwrap()).unwrap();
            assert_eq!(restored.mode(), mode);
            p.set_mode_override(None);
            assert_eq!(p.quality(q), q);
            assert_eq!(q.kbps, 17100);
        }
    }

    #[test]
    fn chat_options_migrate_and_persist_without_draft_contents() {
        let old: Media = serde_json::from_str("{}").unwrap();
        assert_eq!(old.chat, composer::Options::default());
        assert!(old.chat.enter_sends && old.chat.grow && old.chat.keep_drafts && old.chat.hint);
        assert_eq!(old.chat.rows, 8);
        assert!(old.chat.spell.suggestions && old.chat.spell.words && old.chat.spell.sentences);
        let mut app = BitWave {
            draft: "secret draft".into(),
            ..Default::default()
        };
        let options = composer::Options {
            receipts: delivery::Privacy {
                read: true,
                time: true,
                ..Default::default()
            },
            enter_sends: true,
            grow: false,
            hint: false,
            keep_drafts: false,
            rows: 5,
            spell: spell::Options {
                auto_accents: true,
                suggestions: false,
                words: false,
                sentences: false,
                delay_ms: 340,
                limit: 1,
                separate_rooms: false,
                adapt: true,
                ghost: false,
                motion: false,
                context: false,
                grammar: false,
                smart: false,
                ..Default::default()
            },
            format: rich::Options {
                tables: false,
                syntax: false,
                preview: false,
                ..Default::default()
            },
        };
        app.preferences.chat = options;
        let json = serde_json::to_string(&Media::snapshot(&app)).unwrap();
        assert!(!json.contains("secret draft"));
        let saved: Media = serde_json::from_str(&json).unwrap();
        assert_eq!(saved.chat, options);
        assert_eq!(
            composer::Options {
                rows: 255,
                ..options
            }
            .normalized()
            .rows,
            12
        );
    }

    #[test]
    fn skipped_settings_generations_are_backed_up_before_the_first_save() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("media.json");
        let backup = dir.path().join("media.before-migration.json");
        let legacy = br#"{"volume":42,"quality":{"adaptive":false,"kbps":17100}}"#;
        std::fs::write(&path, legacy)?;
        let mut app = BitWave::default();
        app.read_media(path.clone());
        assert_eq!(app.quality.mode(), crate::metrics::RateMode::Manual);
        assert_eq!(app.quality.kbps, 17100);
        assert_eq!(app.preferences.chat, composer::Options::default());
        assert!(!app.preferences.disable_seeding);
        assert_eq!(std::fs::read(&path)?, legacy);
        assert!(!backup.exists());
        std::fs::create_dir(&backup)?;
        assert!(Media::snapshot(&app).write(&path).is_err());
        assert_eq!(std::fs::read(&path)?, legacy);
        std::fs::remove_dir(&backup)?;
        Media::snapshot(&app).write(&path)?;
        let mut migrated: Media = serde_json::from_slice(&std::fs::read(&path)?)?;
        assert_eq!(migrated.volume, 42);
        assert_eq!(migrated.quality.mode(), crate::metrics::RateMode::Manual);
        migrated.volume = 61;
        migrated.write(&path)?;
        assert_eq!(std::fs::read(backup)?, legacy);
        Ok(())
    }

    #[test]
    fn seeding_preference_migrates_and_roundtrips() {
        let mut settings: Media = serde_json::from_str("{}").unwrap();
        assert!(!settings.disable_seeding);
        settings.disable_seeding = true;
        let bytes = serde_json::to_vec(&settings).unwrap();
        assert!(
            serde_json::from_slice::<Media>(&bytes)
                .unwrap()
                .disable_seeding
        );
    }
    #[test]
    fn panel_layout_survives_restart_without_saving_the_drawer() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("media.json");
        std::fs::write(&path, br#"{"volume":42}"#)?;
        let mut first = BitWave::default();
        first.read_media(path.clone());
        assert!(!first.hub.sidebar.collapsed && !first.hub.members_hidden);
        assert!(!first.preferences.appearance.always_on_top);
        assert!(!first.preferences.appearance.presenter_stats);
        first.preferences.appearance.presenter_stats = true;
        first.toggle_pin();
        first.hub.sidebar.collapsed = true;
        first.hub.sidebar.drawer = true;
        first.hub.members_hidden = true;
        first.save_panel_layout();
        let mut second = BitWave::default();
        second.read_media(path.clone());
        assert!(second.hub.sidebar.collapsed && second.hub.members_hidden);
        assert!(second.preferences.appearance.always_on_top);
        assert!(second.preferences.appearance.presenter_stats);
        assert!(!second.hub.sidebar.drawer);
        assert_eq!(second.voice_settings.volume.load(Ordering::Relaxed), 42);
        second.hub.members_hidden = false;
        second.hub.members_shown = true;
        second.members_drawer = true;
        second.save_panel_layout();
        let mut third = BitWave::default();
        third.read_media(path.clone());
        assert!(third.hub.members_shown && !third.hub.members_hidden && !third.members_drawer);
        assert!(
            third
                .room_layout(rect(0., 0., 1040., 640.))
                .members
                .is_some()
        );
        assert!(
            third
                .room_layout(rect(0., 0., 860., 540.))
                .members
                .is_none()
        );
        std::fs::write(&path, b"{bad")?;
        second.read_media(path.clone());
        second.save_panel_layout();
        assert_eq!(std::fs::read(path)?, b"{bad");
        Ok(())
    }

    #[test]
    fn restart_restores_media_without_opening_streams() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("prefs/media.json");
        let mut first = BitWave::default();
        first.read_media(path.clone());
        first.preferences.look.compact = true;
        first.preferences.chat = composer::Options {
            receipts: delivery::Privacy {
                delivered: false,
                ..Default::default()
            },
            enter_sends: true,
            rows: 6,
            hint: false,
            grow: true,
            keep_drafts: false,
            format: rich::Options::default(),
            spell: spell::Options {
                auto_typos: true,
                ..Default::default()
            },
        };
        first.preferences.auto_pip = true;
        first.preferences.auto_away.minutes = 15;
        first.preferences.auto_away.keep_online = false;
        first.ports = serde_json::from_str(
            r#"{"mic":{"id":"input-7","label":"USB"},"speaker":{"id":"output-3","label":"USB"}}"#,
        )?;
        assert!(first.ports.output_icons.is_empty());
        assert!(!first.ports.auto_headphones);
        first.ports.auto_headphones = true;
        first
            .ports
            .output_icons
            .insert("output-3".into(), crate::audio::OutputKind::Headphones);
        first.keys.config.codes[0] = 0x241;
        first.nodes.enabled = true;
        first.nodes.tcp = "tcp.example.org:42541,second.example.org".into();
        first.nodes.options.mapping = true;
        first.nodes.options.bootstrap = "192.168.1.3:42542".into();
        first.nodes.options.stun = "stun.example.org:3478".into();
        first.keys.config.ptt = true;
        first.voice_settings.volume.store(42, Ordering::Relaxed);
        first
            .voice_settings
            .microphone
            .store(137, Ordering::Relaxed);
        first.voice_settings.set(Settings {
            echo: false,
            peaks: true,
            noise: Noise::Neural,
        });
        let custom = crate::audio::Placement {
            volume: 63,
            pan: -72,
            distance: 32,
            ..Default::default()
        };
        {
            let mut mix = first.voice_settings.mix.lock().unwrap();
            mix.automatic = false;
            mix.spatial = true;
            mix.set(&[9; 32], custom);
        }
        first.quality = Quality {
            effects: crate::video::ShareEffects {
                picture: crate::video::PictureEffect::Warm,
                volume: 75,
                mono: true,
            },
            encoder: crate::video::EncoderChoice::Amf,
            codec: crate::video::VideoCodec::Hevc,
            height: 2160,
            fps: 60,
            kbps: 45000,
            color: Color::Hdr10,
            adaptive: false,
            rate_mode: Default::default(),
        };
        first.preferences.queue = crate::metrics::QueueMode::Performance;
        first.preferences.profile = crate::metrics::Profile::Cinema;
        first.preferences.priority = crate::metrics::Priority::Smooth;
        first.preferences.storage = Policy {
            automatic: true,
            days: 60,
            gib: 12,
            permanent_groups: true,
        };
        first.preferences.tab = Some(Tab::Voice);
        first.preferences.dirty = true;
        first.close_tabs();
        assert!(first.preferences.error.is_none());
        let expected = Media::snapshot(&first);
        drop(first);
        let mut second = BitWave::default();
        second.read_media(path.clone());
        assert_eq!(Media::snapshot(&second), expected);
        assert!(second.call.is_none() && second.sharing.is_none() && second.session.is_none());
        assert_eq!(
            second.voice_settings.mix.lock().unwrap().get(&[9; 32]),
            custom
        );
        assert_eq!(second.voice_settings.get().noise, Noise::Neural);
        second.reset(String::new());
        assert_eq!(Media::snapshot(&second), expected);
        std::fs::write(
            &path,
            br#"{"volume":255,"microphone":250,"quality":{"height":1079,"fps":0}}"#,
        )?;
        second.read_media(path.clone());
        assert_eq!(second.voice_settings.volume.load(Ordering::Relaxed), 100);
        assert_eq!(
            second.voice_settings.microphone.load(Ordering::Relaxed),
            200
        );
        assert_eq!(second.quality, Quality::default());
        assert_eq!(second.preferences.queue, crate::metrics::QueueMode::Auto);
        assert_eq!(second.preferences.profile, crate::metrics::Profile::Auto);
        assert_eq!(second.preferences.priority, crate::metrics::Priority::Fixed);
        assert_eq!(
            *second.voice_settings.mix.lock().unwrap(),
            crate::audio::MixSettings::default()
        );
        assert!(!second.nodes.enabled);
        std::fs::write(&path, b"{bad")?;
        second.read_media(path);
        assert!(second.preferences.error.is_some());
        Ok(())
    }
    #[test]
    fn source_size_does_not_replace_preferred_height() {
        let ctx = Context::default();
        let mut q = Quality {
            height: 2160,
            ..Default::default()
        };
        let _ = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                assert!(BitWave::quality_ui(
                    ui,
                    &mut q,
                    &display_survey::Profile::basic(Some((1920, 1080)), false)
                ));
                assert!(BitWave::quality_ui(
                    ui,
                    &mut q,
                    &display_survey::Profile::basic(Some((999, 701)), true)
                ));
                assert!(!BitWave::quality_ui(
                    ui,
                    &mut q,
                    &display_survey::Profile::basic(Some((1280, 720)), false)
                ));
                assert!(!BitWave::quality_ui(
                    ui,
                    &mut q,
                    &display_survey::Profile::basic(None, true)
                ));
            });
        });
        assert_eq!(q.height, 2160);
    }
}
