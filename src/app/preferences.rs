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
use windows_capture::monitor::Monitor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tab {
    Voice,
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
}

#[derive(Default)]
pub(super) struct Panel {
    pub tab: Option<Tab>,
    pub(super) access_jump: bool,
    pub editor: personal::Editor,
    pub look: personal::Look,
    pub(super) appearance: Appearance,
    pub(super) chat: composer::Options,
    pub(super) look_page: appearance::Section,
    pub(super) transition: appearance::Transition,
    pub queue: crate::metrics::QueueMode,
    pub profile: crate::metrics::Profile,
    pub priority: crate::metrics::Priority,
    pub auto_pip: bool,
    pub auto_listen: bool,
    pub(super) protection: endpoint_settings::Draft,
    disk: Option<std::sync::mpsc::Receiver<anyhow::Result<storage::Footprint>>>,
    measured: Option<storage::Footprint>,
    measure_failed: bool,
    storage: Policy,
    disable_seeding: bool,
    path: Option<PathBuf>,
    error: Option<String>,
    dirty: bool,
    pub native: Option<(u32, u32)>,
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
    rooms_collapsed: bool,
    members_hidden: bool,
    members_shown: bool,
    queue: crate::metrics::QueueMode,
    profile: crate::metrics::Profile,
    priority: crate::metrics::Priority,
    quality: Quality,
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
            rooms_collapsed: false,
            members_hidden: false,
            members_shown: false,
            queue: Default::default(),
            profile: Default::default(),
            priority: Default::default(),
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
            rooms_collapsed: app.hub.sidebar.collapsed,
            members_hidden: app.hub.members_hidden,
            members_shown: app.hub.members_shown,
            queue: app.preferences.queue,
            profile: app.preferences.profile,
            priority: app.preferences.priority,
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
        app.preferences.chat = self.chat.normalized();
        app.preferences.queue = self.queue;
        self.queue.configure();
        app.preferences.profile = self.profile;
        app.preferences.priority = self.priority;
        self.profile.configure(self.priority);
        app.preferences.auto_pip = self.auto_pip;
        app.preferences.auto_listen = self.auto_listen;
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
        let dir = path
            .parent()
            .ok_or_else(|| anyhow::anyhow!("Chybí složka nastavení."))?;
        std::fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(file.as_file_mut(), self)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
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

    fn flush_media(&mut self) {
        if !self.preferences.dirty {
            return;
        }
        self.preferences.dirty = false;
        storage::configure(self.preferences.storage);
        crate::files::set_sharing(!self.preferences.disable_seeding);
        crate::net::autonet::configure(&self.nodes.options);
        self.write_media();
    }

    fn write_media(&mut self) {
        if let Some(path) = &self.preferences.path {
            self.preferences.error = Media::snapshot(self)
                .write(path)
                .err()
                .map(|e| format!("Uložení selhalo. {e}"));
        }
    }
    pub(super) fn close_tabs(&mut self) {
        if self.preferences.tab.take().is_some() {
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
            self.flush_media();
        }
    }
    pub(super) fn open_tab(&mut self, tab: Tab) {
        if self.preferences.tab == Some(tab) {
            return;
        }
        self.close_tabs();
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
                self.scan_room_video();
            }
            Tab::Notifications => self.alerts.options(),
            Tab::Chat | Tab::Shortcuts | Tab::Network | Tab::Look | Tab::Performance => (),
            Tab::Storage => {
                self.preferences.measured = None;
                self.preferences.disk = None;
                self.preferences.measure_failed = false;
            }
            Tab::Room => {
                self.prepare_room();
                self.scan_room_video();
            }
            Tab::Updates => self.refresh_updates(),
        }
    }
    pub(super) fn scan_room_video(&mut self) {
        self.preferences.native = Monitor::enumerate()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|m| Some((m.width().ok()?, m.height().ok()?)))
            .max_by_key(|(_, h)| *h);
    }
    pub(super) fn window_source(&self) -> bool {
        if self.sharing.is_some() {
            self.source.target.is_window()
        } else {
            self.gallery
                .as_ref()
                .and_then(|g| g.selected())
                .is_some_and(|s| s.target.is_window())
        }
    }

    fn share_options(&mut self, ui: &mut Ui) -> bool {
        let live = self.sharing.is_some();
        let native = if let Some(share) = &self.sharing {
            *share.video.native.lock().unwrap()
        } else if let Some(g) = &self.gallery {
            g.native()
        } else {
            self.preferences.native
        };
        if self.local.quality(self.quality) != self.quality {
            settings_ui::hint(
                ui,
                "Některé volby přebírá video z nastavení místnosti. Tady měníš základ pro všechny místnosti.",
            );
        }
        let valid = settings_ui::card(ui, |ui| {
            settings_ui::heading(
                ui,
                if live {
                    "Probíhající sdílení"
                } else {
                    "Kvalita obrazu"
                },
            );
            let window = self.window_source();
            Self::quality_ui(ui, &mut self.draft_quality, native, window)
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
        if live {
            if ui
                .add_enabled(
                    valid && self.draft_quality != self.quality,
                    Button::new("Použít změny").fill(swatch().field),
                )
                .clicked()
            {
                if let Some(share) = &self.sharing {
                    share.configure(self.local.quality(self.draft_quality));
                }
                self.quality = self.draft_quality;
            }
        } else {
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
        live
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
            heading(ui, "Přijaté přílohy");
            switch(ui, &mut policy.automatic, "Automaticky uvolňovat místo");
            ui.horizontal(|ui| {
                ui.add_sized([142., 26.], Label::new("Doba uchování"));
                ui.add(
                    Slider::new(&mut policy.days, 1..=3650)
                        .logarithmic(true)
                        .suffix(" dní"),
                );
            });
            ui.horizontal(|ui| {
                ui.add_sized([142., 26.], Label::new("Limit na místnost"));
                ui.add(
                    Slider::new(&mut policy.gib, 1..=1000)
                        .logarithmic(true)
                        .suffix(" GiB"),
                );
            });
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
            switch(
                ui,
                &mut policy.permanent_groups,
                "Trvale komprimovat podpisy ve všech uložených místnostech",
            );
        });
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
                    prefs.measured = Some(measured);
                    prefs.disk = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ui
                    .ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100)),
                _ => {
                    prefs.measure_failed = true;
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
                    || ui.small_button("Přeměřit").clicked())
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
                    Button::new("Optimalizovat podle limitů"),
                )
                .clicked()
            {
                storage::configure(*policy);
                if let Some(s) = &self.session
                    && s.tx.try_send(Input::Optimize).is_err()
                {
                    prefs.error = Some("Úklid se nepodařilo spustit.".into());
                }
            }
            if u.cleaning {
                ui.label("Probíhá úklid…");
            } else if u.runs > 0 {
                ui.label(format!(
                    "Uvolněné přílohy při poslední kontrole  {}",
                    size(u.released)
                ));
            }
        });
    }
    pub(super) fn settings_window(&mut self, ctx: &Context) {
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
        let offset = caption::reserved(ctx) * 0.5;
        let modal = window_modal(id, 0)
            .area(Modal::default_area(id).anchor(Align2::CENTER_CENTER, vec2(0., offset)))
            .show(ctx, |ui| {
                let (mut body, footer, dismissed) = if room {
                    let editor = &self.preferences.editor;
                    let title = editor
                        .detached
                        .as_ref()
                        .map_or(self.find.title.as_str(), |(_, name)| name);
                    let (mut body, footer, close) = settings_ui::room_shell(ui, title);
                    self.room_navigation(ui, &mut body);
                    (body, footer, close)
                } else {
                    settings_ui::app_shell(ui, &mut tab)
                };
                close = dismissed;
                self.open_tab(tab);
                if tab == Tab::Look {
                    let mut tabs =
                        ui.new_child(UiBuilder::new().max_rect(body.with_max_y(body.top() + 34.)));
                    self.preferences.look_page.tabs(&mut tabs);
                    body.min.y += 42.;
                }
                let mut page = ui.new_child(UiBuilder::new().max_rect(body).id_salt((
                    "settings",
                    tab as u8,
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
                let mut scroll = ScrollArea::vertical()
                    .id_salt("content")
                    .max_height(body.height())
                    .auto_shrink([false, false])
                    .show(&mut page, |ui| {
                        ui.set_width(body.width() - 10.);
                        match tab {
                            Tab::Identity => self.identity_ui(ui),
                            Tab::Security => self.endpoint_options(ui),
                            Tab::Storage => self.storage_options(ui),
                            Tab::Voice => self.with_owner(|a| a.voice_options(ui)),
                            Tab::Sharing => self.with_owner(|a| live_share = a.share_options(ui)),
                            Tab::Notifications => self.notification_options(ui),
                            Tab::Chat => self.preferences.chat.settings(ui, &mut self.spellbook),
                            Tab::Shortcuts => self.with_owner(|a| a.shortcuts_ui(ui)),
                            Tab::Network => self.node_options(ui),
                            Tab::Room => self.personal_options(ui),
                            Tab::Look => self.appearance_options(ui),
                            Tab::Updates => self.updates_ui(ui),
                            Tab::Performance => self.performance_ui(ui),
                        }
                    });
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
                    if let Some(e) = &self.preferences.error {
                        ui.add_sized(
                            [footer.width() - 275., 32.],
                            Label::new(RichText::new(e).color(ROSE)).truncate(),
                        )
                        .on_hover_text(e);
                        if self.preferences.path.is_some() && ui.button("Uložit znovu").clicked() {
                            self.preferences.dirty = true;
                        }
                    } else {
                        let hint = match tab {
                            Tab::Identity => "Soukromé klíče chrání Windows.",
                            Tab::Network => "Síťové volby se ukládají automaticky.",
                            Tab::Updates => "BitWave pro Windows 11",
                            Tab::Sharing if live_share => "Kvalitu potvrď tlačítkem Použít změny.",
                            _ => "Změny se ukládají automaticky.",
                        };
                        settings_ui::hint(ui, hint);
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
                                [144., 36.],
                                Button::new(
                                    RichText::new(if self.confirm {
                                        "Zpět k výběru"
                                    } else {
                                        "Hotovo"
                                    })
                                    .color(swatch().ink)
                                    .size(15.),
                                )
                                .fill(swatch().accent)
                                .corner_radius(radius(9)),
                            )
                            .clicked();
                    });
                });
            });
        if let Some(before) = before {
            self.preferences.dirty |= before != Media::snapshot(self);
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
        } else if close || modal.should_close() {
            if room {
                self.request_room_action(room_settings::Action::Close);
            } else {
                self.close_tabs();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{audio::Noise, video::Color};
    #[test]
    fn chat_options_migrate_and_persist_without_draft_contents() {
        let old: Media = serde_json::from_str("{}").unwrap();
        assert_eq!(old.chat, composer::Options::default());
        assert!(!old.chat.enter_sends && old.chat.grow && old.chat.keep_drafts && old.chat.hint);
        assert_eq!(old.chat.rows, 8);
        assert!(old.chat.spell.suggestions && old.chat.spell.words && old.chat.spell.sentences);
        let mut app = BitWave::default();
        app.draft = "secret draft".into();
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
        first.toggle_pin();
        first.hub.sidebar.collapsed = true;
        first.hub.sidebar.drawer = true;
        first.hub.members_hidden = true;
        first.save_panel_layout();
        let mut second = BitWave::default();
        second.read_media(path.clone());
        assert!(second.hub.sidebar.collapsed && second.hub.members_hidden);
        assert!(second.preferences.appearance.always_on_top);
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
        first.ports = serde_json::from_str(
            r#"{"mic":{"id":"input-7","label":"USB"},"speaker":{"id":"output-3","label":"USB"}}"#,
        )?;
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
        };
        {
            let mut mix = first.voice_settings.mix.lock().unwrap();
            mix.automatic = false;
            mix.spatial = true;
            mix.set(&[9; 32], custom);
        }
        first.quality = Quality {
            height: 2160,
            fps: 60,
            kbps: 45000,
            color: Color::Hdr10,
            adaptive: false,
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
                assert!(BitWave::quality_ui(ui, &mut q, Some((1920, 1080)), false));
                assert!(BitWave::quality_ui(ui, &mut q, Some((999, 701)), true));
                assert!(!BitWave::quality_ui(ui, &mut q, Some((1280, 720)), false));
                assert!(!BitWave::quality_ui(ui, &mut q, None, true));
            });
        });
        assert_eq!(q.height, 2160);
    }
}
