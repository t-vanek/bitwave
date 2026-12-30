use super::*;
use crate::updates::{self, Mode, Outcome, Progress, Settings};
use std::sync::{Arc, atomic::Ordering, mpsc};
const INTERVAL: Duration = Duration::from_secs(6 * 3600);
struct Job {
    rx: mpsc::Receiver<Result<Outcome, String>>,
    progress: Arc<Progress>,
    start: Instant,
}
#[derive(Default)]
pub(super) struct Center {
    loaded: bool,
    prefs: Settings,
    job: Option<Job>,
    next: Option<Instant>,
    check_time: String,
    notes: Option<String>,
    history: String,
    history_job: Option<mpsc::Receiver<std::io::Result<String>>>,
    history_dirty: bool,
    initialized: bool,
    installing: bool,
    pending: bool,
    repair: bool,
    last_offer: Option<semver::Version>,
}
fn schedule(mode: Mode, manual: bool) -> Option<bool> {
    match (manual, mode) {
        (true, _) => Some(true),
        (_, Mode::Manual) => None,
        (_, Mode::Notify) => Some(false),
        _ => Some(true),
    }
}
impl Center {
    pub(super) fn after_import(&mut self) {
        self.installing = false;
        self.last_offer = None;
    }
    fn load(&mut self) -> Option<String> {
        if self.loaded {
            return None;
        }
        self.loaded = true;
        self.next = Some(Instant::now() + Duration::from_secs(15));
        self.pending = updates::queued();
        if cfg!(test) {
            self.prefs.mode = Mode::Manual;
            return None;
        }
        match Settings::load() {
            Ok(s) => self.prefs = s,
            Err(e) => {
                self.prefs.mode = Mode::Manual;
                return Some(format!("Nastavení aktualizací nelze načíst. {e:#}"));
            }
        }
        None
    }
    fn stop(&mut self) {
        if let Some(job) = self.job.take() {
            job.progress.cancel.store(true, Ordering::Release);
        }
    }
}
impl Drop for Center {
    fn drop(&mut self) {
        self.stop();
    }
}
impl BitWave {
    fn update_busy(&self) -> bool {
        self.media_busy() || self.performance.benchmark.running()
    }
    pub(super) fn media_busy(&self) -> bool {
        self.call.is_some()
            || self.social.audio.is_some()
            || self.sharing.is_some()
            || self.requesting
            || self.room.sharing.is_some()
            || self.hub.update_busy()
            || self.find.rooms.blocks_chat()
            || self.identity.updating()
            || self.endpoint.updating()
    }
    pub(super) fn refresh_updates(&mut self) {
        if crate::store::EDITION {
            self.ready = false;
            return;
        }
        self.center.load();
        self.publisher_revision = updates::policy_revision();
        self.publisher_status = updates::trust_label();
        let local = updates::local_version();
        self.ready = local.as_ref().is_some_and(updates::newer);
        self.center.notes = local.as_ref().and_then(|_| updates::notes());
        self.center.pending = updates::queued();
        self.center.history_dirty = true;
        if self.center.job.is_none() {
            self.update_status = local
                .map(|v| format!("Ověřený balíček · {v}"))
                .unwrap_or_default();
        }
    }
    fn start_check(&mut self, manual: bool) {
        if self.center.job.is_some() {
            return;
        }
        let Some(download) = schedule(self.center.prefs.mode, manual) else {
            return;
        };
        let (send, peers) = mpsc::channel();
        let mut expected = 0;
        for session in self.session.iter().chain(self.hub.update_sessions()) {
            if session
                .tx
                .try_send(Input::UpdatePeers(send.clone()))
                .is_ok()
            {
                expected += 1
            }
        }
        if expected == 0 {
            if manual {
                self.update_status = "Připoj se k místnosti s dalším členem.".into();
            }
            self.center.next = Some(Instant::now() + Duration::from_secs(60));
            return;
        }
        drop(send);
        let (tx, rx) = mpsc::channel();
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        let cap = self.center.prefs.download;
        self.center.job = Some(Job {
            rx,
            progress,
            start: Instant::now(),
        });
        self.update_status = "Hledám vydání v připojených místnostech…".into();
        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<Outcome> {
                let until = Instant::now() + Duration::from_secs(2);
                let mut list = Vec::new();
                for _ in 0..expected {
                    if let Ok(mut batch) =
                        peers.recv_timeout(until.saturating_duration_since(Instant::now()))
                    {
                        list.append(&mut batch);
                    }
                }
                anyhow::ensure!(
                    !list.is_empty(),
                    "Není dostupný žádný přímý účastník s podporou aktualizací."
                );
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?
                    .block_on(updates::check(list, p, download, cap, false))
            })()
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(result);
        });
    }
    fn schedule_install(&mut self) {
        match updates::install(true) {
            Ok(()) => {
                self.center.pending = true;
                self.update_status = "Připraveno k instalaci při příštím spuštění.".into();
            }
            Err(e) => self.update_status = format!("{e:#}"),
        }
    }
    pub(super) fn update_tick(&mut self, ctx: &Context) {
        if crate::store::EDITION {
            return;
        }
        if let Some(err) = self.center.load() {
            self.update_status = err;
        }
        if !self.center.initialized {
            self.center.initialized = true;
            if updates::engine_v1() && self.center.prefs.mode == Mode::Auto && !self.center.pending
            {
                self.ready = updates::local_version().is_some_and(|v| updates::newer(&v));
            }
        }
        let busy = self.update_busy();
        let prefs = self.center.prefs;
        if !cfg!(test) {
            prefs.apply(busy);
        }
        if let Some(job) = &self.center.job {
            ctx.request_repaint_after(Duration::from_millis(180));
            let result = match job.rx.try_recv() {
                Ok(v) => v,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err("Kontrola byla přerušena.".into()),
            };
            self.center.job = None;
            self.center.check_time = chrono::Local::now().format("%d.%m. %H:%M").to_string();
            self.center.next = Some(
                Instant::now()
                    + if result.is_err() {
                        Duration::from_secs(15 * 60)
                    } else {
                        INTERVAL
                    },
            );
            match &result {
                Ok(Outcome::Current) => Category::Updates.record("Kontrola dokončena bez nové verze"),
                Ok(Outcome::Stored(_)) => Category::Updates.record("Aktualizace ověřena a uložena"),
                Ok(Outcome::Offered(_)) => Category::Updates.record("Dostupná nabídka nové verze"),
                Err(_) => Category::Updates.error("Kontrola aktualizací selhala"),
            }
            self.refresh_updates();
            self.update_status = match result {
                Ok(Outcome::Current) => "Připojení členové nenabízejí novější verzi.".into(),
                Ok(Outcome::Stored(v)) => {
                    self.alerts
                        .update_notice(&format!("Verze {v} je ověřena a připravena."));
                    format!("Oba podpisy verze {v} ověřeny.")
                }
                Ok(Outcome::Offered(v)) => {
                    if self.center.last_offer.as_ref() != Some(&v) {
                        self.alerts.update_notice(
                            "Člen nabízí novou verzi. Ověření proběhne při stažení.",
                        );
                        self.center.last_offer = Some(v.clone());
                    }
                    format!("Nabídka {v} · zatím neověřená. Zvol Stáhnout a ověřit.")
                }
                Err(e) => e,
            };
        }
        if !busy
            && prefs.mode == Mode::Auto
            && self.ready
            && updates::engine_v1()
            && !self.center.pending
            && !self.center.installing
        {
            self.center.installing = true;
            self.schedule_install();
        }
        if prefs.mode != Mode::Manual && !self.center.pending && !self.ready {
            let delay = self
                .center
                .next
                .unwrap_or_else(Instant::now)
                .saturating_duration_since(Instant::now());
            if delay.is_zero()
                && !busy
                && (self.room.members.len() > 1
                    || self.hub.parked().any(|r| r.room.members.len() > 1))
            {
                self.start_check(false);
            } else {
                ctx.request_repaint_after(delay.max(Duration::from_secs(5)));
            }
        }
    }
    pub(super) fn updates_ui(&mut self, ui: &mut Ui) {
        if crate::store::EDITION {
            settings_ui::card(ui, |ui| {
                settings_ui::heading(ui, "Aktualizace aplikace");
                ui.colored_label(
                    swatch().accent,
                    format!("BitWave {}  ·  MSIX", updates::CURRENT),
                );
                ui.label("Vydání z Microsoft Storu aktualizuješ v jeho knihovně. U zkušební edice použij nový balíček MSIX.");
                if ui
                    .action_button("Otevřít aktualizace v Microsoft Storu")
                    .clicked()
                    && !crate::store::open_settings(false)
                {
                    self.update_status = "Microsoft Store se nepodařilo otevřít.".into();
                }
                if !self.update_status.is_empty() {
                    ui.label(&self.update_status);
                }
                ui.separator();
                ui.label("Tato edice má vlastní profil. Před odinstalací nebo resetem ve Windows si zazálohuj identitu a místnosti.");
            });
            return;
        }
        if self.publisher_revision != updates::policy_revision() {
            self.refresh_updates();
        }
        let busy = self.update_busy();
        let managed = updates::engine_root().is_some();
        let modern = updates::engine_v1();
        let running = self.center.job.is_some();
        let can_restart = managed && !busy && !running && !updates::restart_requested();
        settings_ui::card(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(122., 40.), Sense::hover());
                brand(ui.painter(), r.left(), r.center().y);
                ui.colored_label(
                    swatch().accent,
                    format!("{}  ·  Stabilní", updates::CURRENT),
                );
            });
            if !self.update_status.is_empty() {
                ui.label(RichText::new(&self.update_status).color(swatch().text));
            }
            if let Some(job) = &self.center.job {
                let p = &job.progress;
                let n = p.bytes.load(Ordering::Acquire);
                let len = p.total.load(Ordering::Acquire);
                let elapsed = job.start.elapsed().as_secs_f32().max(0.1);
                let paused = p.paused.load(Ordering::Acquire);
                let verifying = p.checking.load(Ordering::Acquire);
                if len > 0 {
                    ui.add(
                        ProgressBar::new((n as f32 / len as f32).min(1.))
                            .show_percentage()
                            .fill(swatch().accent),
                    );
                } else {
                    ui.spinner();
                }
                let status = if verifying {
                    "Ověřuji podpisy a obsah".into()
                } else if paused || (busy && self.center.prefs.pause) {
                    "Pozastaveno".into()
                } else {
                    let eta = if n > 0 && len > n {
                        format!(
                            "  ·  zbývá asi {:.0} s",
                            (len - n) as f32 * elapsed / n as f32
                        )
                    } else {
                        String::new()
                    };
                    format!(
                        "{:.1} MiB   ·   {:.1} MiB/s   ·   Nabídky {}{eta}",
                        n as f32 / 1048576.,
                        n as f32 / 1048576. / elapsed,
                        p.sources.load(Ordering::Acquire)
                    )
                };
                ui.label(status);
                if ui
                    .add_enabled(
                        !verifying,
                        controls::secondary(if paused { "Pokračovat" } else { "Pozastavit" }),
                    )
                    .clicked()
                {
                    p.paused.store(!paused, Ordering::Release);
                }
            } else {
                if !self.center.check_time.is_empty() {
                    ui.weak(format!("Poslední kontrola  {}", self.center.check_time));
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !self.center.pending,
                            controls::secondary(
                                if self.center.last_offer.is_some() && !self.ready {
                                    "Stáhnout a ověřit"
                                } else {
                                    "Vyhledat aktualizaci"
                                },
                            ),
                        )
                        .clicked()
                    {
                        self.start_check(true);
                    }
                    if self.ready
                        && ui
                            .add_enabled(
                                can_restart,
                                settings_ui::primary("Nainstalovat a restartovat"),
                            )
                            .clicked()
                        && let Err(e) = updates::install(false)
                    {
                        self.update_status = format!("{e:#}");
                    }
                    if self.center.pending {
                        if ui.action_button("Zrušit odloženou instalaci").clicked() {
                            match updates::cancel_queue() {
                                Ok(()) => {
                                    self.center.pending = false;
                                    self.center.installing = true;
                                    self.update_status = "Odložená instalace zrušena.".into();
                                }
                                Err(e) => self.update_status = e.to_string(),
                            }
                        }
                    } else if self.ready
                        && modern
                        && ui
                            .add_enabled(can_restart, controls::secondary("Při příštím spuštění"))
                            .clicked()
                    {
                        self.schedule_install();
                    }
                });
            }
            if self.center.pending {
                ui.colored_label(swatch().accent, "Instalace proběhne při příštím startu.");
            }
            if busy {
                ui.weak("S restartem počkáme na ukončení hovorů, sdílení a práce s profilem.");
            }
            if !modern {
                ui.weak("Pro opravu a odložené instalace spusť nový instalátor BitWave.");
            } else if managed && updates::legacy_layout() {
                ui.weak("Pro stálou cestu k aplikaci spusť jednou nový instalátor BitWave ve stejné složce.");
            }
            if let Some(notes) = &self.center.notes {
                ui.collapsing("Novinky v ověřeném vydání", |ui| {
                    ui.label(notes);
                });
            }
        });
        let old = self.center.prefs;
        settings_ui::card(ui, |ui| {
            settings_ui::heading(ui, "Automatické aktualizace");
            let s = &mut self.center.prefs;
            settings_ui::combo("update-mode")
                .selected_text(mode_text(s.mode))
                .width(ui.available_width().min(360.))
                .show_ui(ui, |ui| {
                    for mode in [Mode::Auto, Mode::Confirm, Mode::Notify, Mode::Manual] {
                        ui.selectable_value(&mut s.mode, mode, mode_text(mode));
                    }
                });
            settings_ui::hint(
                ui,
                if s.mode == Mode::Manual {
                    "Soubor .bwupdate můžeš přetáhnout do okna."
                } else {
                    "Kontrola po připojení a pak každých 6 hodin. Aktualizaci můžeš také přetáhnout do okna jako soubor .bwupdate."
                },
            );
            if s.mode != Mode::Manual
                && let Some(next) = self.center.next
            {
                let minutes = next
                    .saturating_duration_since(Instant::now())
                    .as_secs()
                    .div_ceil(60);
                settings_ui::hint(
                    ui,
                    &format!("Plán další kontroly · přibližně za {minutes} min při připojení."),
                );
            }
            settings_ui::switch(ui, &mut s.pause, "Pozastavit přenos při hovoru a sdílení");
            settings_ui::switch(ui, &mut s.share, "Nabízet ověřený balíček ostatním členům");
            ui.collapsing("Limity přenosu", |ui| {
                ui.label("MiB/s na přenos · 0 znamená bez omezení");
                settings_ui::slider_row(ui, "Stahování", Slider::new(&mut s.download, 0..=64));
                ui.add_enabled_ui(s.share, |ui| {
                    settings_ui::slider_row(ui, "Odesílání", Slider::new(&mut s.upload, 0..=64));
                });
            });
        });
        if self.center.prefs != old {
            if let Err(e) = self.center.prefs.save() {
                self.center.prefs = old;
                self.update_status = e.to_string();
            } else {
                if old.mode != self.center.prefs.mode {
                    self.center.stop();
                    self.update_status = "Nastavení aktualizací uloženo.".into();
                    self.center.installing = false;
                    self.center.next = Some(Instant::now() + Duration::from_secs(10));
                    if old.mode == Mode::Auto
                        && self.center.pending
                        && updates::cancel_queue().is_ok()
                    {
                        self.center.pending = false;
                    }
                }
                self.center.prefs.apply(busy);
            }
        }
        settings_ui::card(ui, |ui| {
            settings_ui::heading(ui, "Zabezpečení a údržba");
            ui.label(&self.publisher_status);
            ui.weak(format!(
                "Update Engine {}  ·  Ed25519 + ML-DSA-65",
                std::env::var("BITWAVE_ENGINE_VERSION").unwrap_or_else(|_| "–".into())
            ));
            settings_ui::hint(ui, "Podepsanou změnu klíčů (.bwkeys) přetáhni do okna.");
            ui.collapsing("Historie aktualizací", |ui| {
                if std::mem::take(&mut self.center.history_dirty) {
                    self.center.history_job = Some(crate::event_log::snapshot());
                }
                if let Some(rx) = &self.center.history_job {
                    match rx.try_recv() {
                        Ok(Ok(data)) => self.center.history = logging::update_history(&data),
                        Err(mpsc::TryRecvError::Empty) => {
                            ui.ctx().request_repaint_after(Duration::from_millis(80));
                            ui.weak("Načítám historii…");
                            return;
                        }
                        _ => self.center.history = "Historii nelze načíst.".into(),
                    }
                    self.center.history_job = None;
                }
                if self.center.history.is_empty() {
                    ui.weak("Zatím bez záznamů.");
                } else {
                    ui.label(&self.center.history);
                }
            });
            if self.center.repair {
                ui.label("Oprava nahradí soubory programu z ověřeného balíčku a restartuje BitWave. Profil zůstane zachovaný.");
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(can_restart, controls::secondary("Opravit a restartovat"))
                        .clicked()
                        && let Err(e) = updates::repair()
                    {
                        self.update_status = format!("{e:#}");
                    }
                    if ui.action_button("Zrušit").clicked() {
                        self.center.repair = false;
                    }
                });
            } else if ui
                .add_enabled(
                    modern && !self.center.pending,
                    controls::secondary("Opravit instalaci"),
                )
                .clicked()
            {
                self.center.repair = true;
            }
        });
    }
}
fn mode_text(mode: Mode) -> &'static str {
    match mode {
        Mode::Auto => "Automaticky při příštím spuštění",
        Mode::Confirm => "Stáhnout a počkat na potvrzení",
        Mode::Notify => "Pouze upozornit na nabídku",
        Mode::Manual => "Pouze ručně",
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mode_controls_payload_and_roundtrips() {
        assert_eq!(Settings::default().mode, Mode::Confirm);
        assert!(!Settings::default().share);
        assert_eq!(schedule(Mode::Manual, false), None);
        assert_eq!(schedule(Mode::Notify, false), Some(false));
        for mode in [Mode::Confirm, Mode::Auto, Mode::Notify, Mode::Manual] {
            assert_eq!(schedule(mode, true), Some(true));
            let s = Settings {
                mode,
                ..Default::default()
            };
            assert_eq!(
                serde_json::from_slice::<Settings>(&serde_json::to_vec(&s).unwrap()).unwrap(),
                s
            );
        }
    }
}
