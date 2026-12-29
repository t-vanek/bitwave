//! The enrollment wizard only runs before the first room is opened. A worker
//! may finish writing an atomic migration step after cancellation, but it can
//! never install a session key. Only the current lock screen can do that.
use super::*;
use crate::vault::{self, Action, Key, Progress, Status};
use std::sync::{Arc, atomic::Ordering};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Page {
    #[default]
    Idle,
    Save,
    Confirm,
    Unlock,
    Recover,
}
struct Job {
    rx: Receiver<Result<Key, String>>,
    progress: Arc<Progress>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.progress.canceled.store(true, Ordering::Release);
    }
}
#[derive(Default)]
pub(super) struct Device {
    pub(super) status: Status,
    pub(super) deferred: bool,
    page: Page,
    code: Option<Key>,
    typed: Zeroizing<String>,
    entry_id: u64,
    job: Option<Job>,
    error: String,
    probe: Option<Receiver<Result<(), String>>>,
    tpm: Option<Result<(), String>>,
}

pub(super) fn compatible(policy: Policy) -> bool {
    policy.enabled && policy.hello && policy.profile != Profile::Standard
}
fn decode_code(text: &str) -> Option<Key> {
    let mut result = Key::default();
    let mut count = 0;
    for c in text
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '-')
    {
        let digit = c.to_digit(16)? as u8;
        let byte = result.get_mut(count / 2)?;
        *byte = (*byte << 4) | digit;
        count += 1;
    }
    (count == 64).then_some(result)
}
impl Device {
    pub(super) fn bound(&self) -> bool {
        matches!(self.status, Status::Active | Status::Migrating)
    }
    pub(super) fn needs_privacy(&self) -> bool {
        matches!(self.page, Page::Save | Page::Confirm | Page::Recover) && self.job.is_none()
    }
    pub(super) fn needed(&self) -> bool {
        self.page != Page::Idle
    }
    pub(super) fn busy(&self) -> bool {
        self.job.is_some() || self.probe.is_some()
    }
    pub(super) fn probe(&mut self) {
        if cfg!(test) || self.probe.is_some() {
            return;
        }
        let (send, recv) = mpsc::channel();
        self.tpm = None;
        self.probe = Some(recv);
        let _ = std::thread::Builder::new()
            .name("BitWave TPM".into())
            .spawn(move || {
                let _ = send.send(vault::available().map_err(|e| e.to_string()));
            });
    }
    pub(super) fn poll(&mut self) {
        if let Some(rx) = &self.probe {
            self.tpm = match rx.try_recv() {
                Ok(reply) => Some(reply),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Kontrola TPM se přerušila.".into()))
                }
                Err(_) => return,
            };
            self.probe = None;
        }
    }
    fn change(&mut self, page: Page) {
        self.job = None;
        self.page = page;
        self.typed = Default::default();
        self.entry_id = rand::random();
        self.error.clear();
        if !matches!(page, Page::Save | Page::Confirm) {
            self.code = None;
        }
    }
    pub(super) fn reset(&mut self) {
        // A suspend can interrupt activation just after the header commits.
        // On the next unlock, continue with the committed binding.
        if self.job.take().is_some()
            && self.status == Status::Requested
            && let Ok(status @ (Status::Active | Status::Migrating)) = vault::status()
        {
            self.status = status;
        }
        self.change(if self.bound() {
            Page::Unlock
        } else {
            Page::Idle
        });
    }
    pub(super) fn begin_setup(&mut self) {
        self.change(Page::Save);
        self.code = Some(Zeroizing::new(rand::random()));
    }
    fn start(&mut self) {
        let action = match self.page {
            Page::Unlock => Action::Unlock,
            Page::Confirm | Page::Recover => {
                let typed = std::mem::take(&mut self.typed);
                let Some(code) = decode_code(&typed) else {
                    self.error = "Zadej všech 64 znaků obnovovacího kódu.".into();
                    return;
                };
                if self.page == Page::Confirm {
                    if self.code.as_ref() != Some(&code) {
                        self.error = "Kód nesouhlasí. Zkontroluj uloženou kopii.".into();
                        return;
                    }
                    Action::Enroll(code)
                } else {
                    Action::Rebind(code)
                }
            }
            _ => return,
        };
        self.error.clear();
        let owner = native::owner();
        let (tx, rx) = mpsc::channel();
        let progress = Arc::new(Progress::default());
        let worker = progress.clone();
        let result = std::thread::Builder::new()
            .name("BitWave vault".into())
            .spawn(move || {
                let result = vault::run(owner, action, &worker).map_err(|e| format!("{e:#}"));
                let _ = tx.send(result);
            });
        if result.is_ok() {
            self.job = Some(Job { rx, progress });
        } else {
            self.error = "Nelze spustit úlohu šifrování.".into();
        }
    }
    fn draw(&mut self, ui: &mut Ui) -> bool {
        let title = match self.page {
            Page::Save => "Ulož si obnovovací kód",
            Page::Confirm => "Ověř uloženou kopii",
            Page::Recover => "Spárovat nové klíče",
            _ if self.status == Status::Migrating => "Dokončit šifrování",
            _ => "Odemknout BitWave",
        };
        ui.heading(RichText::new(title).color(swatch().text).size(23.));
        ui.add_space(8.);
        if let Some(job) = &self.job {
            let n = job.progress.count.load(Ordering::Relaxed);
            ui.spinner();
            ui.label(if n == 0 {
                "Ověřuji zařízení a data. Potvrď případnou výzvu Windows Hello.".to_owned()
            } else {
                format!("Ověřeno souborů při převodu dat  ·  {n}")
            });
            ui.label("BitWave zůstane zamčený až do dokončení.");
            return false;
        }
        let label = match self.page {
            Page::Save => {
                ui.label("Opiš obě řádky na bezpečné místo mimo počítač. Kód nikomu neposílej. Po aktivaci ho znovu nezobrazíme.");
                ui.add_space(10.);
                if let Some(code) = &self.code {
                    for row in code.chunks(16) {
                        let line = Zeroizing::new(row.iter().enumerate().fold(
                            String::with_capacity(35),
                            |mut s, (i, c)| {
                                use std::fmt::Write;
                                if i > 0 && i % 4 == 0 {
                                    s.push('-');
                                }
                                let _ = write!(s, "{c:02X}");
                                s
                            },
                        ));
                        ui.add(
                            Label::new(
                                RichText::new(line.as_str())
                                    .monospace()
                                    .size(16.)
                                    .color(swatch().accent),
                            )
                            .selectable(false),
                        );
                    }
                }
                ui.add_space(10.);
                ui.label("Pro obnovu potřebuješ i původní profil Windows. Pro jiný počítač si zvlášť zálohuj identitu i místnosti.");
                "Kód mám uložený"
            }
            Page::Confirm => {
                ui.label("Zadej kód z uložené kopie. Následuje ověření TPM a Windows Hello a trvalé zašifrování místních dat. Starší verze je neotevřou.");
                "Ověřit a zašifrovat"
            }
            Page::Unlock => {
                ui.label("Identitu a historii chrání TPM 2.0 a Windows Hello.");
                if self.status == Status::Migrating {
                    ui.label("BitWave po ověření naváže na přerušený převod.");
                }
                "Odemknout přes Windows Hello"
            }
            Page::Recover => {
                ui.label("Zadej obnovovací kód a potvrď nové spárování pomocí Windows Hello. Potřebuješ funkční TPM 2.0 a původní profil Windows. Kód zůstane platný.");
                "Obnovit a spárovat"
            }
            Page::Idle => return false,
        };
        let enter = if matches!(self.page, Page::Confirm | Page::Recover) {
            ui.add_space(8.);
            let input = ui.add(
                TextEdit::singleline(&mut *self.typed)
                    .id_salt(("recovery", self.entry_id))
                    .hint_text("Obnovovací kód")
                    .password(true)
                    .char_limit(96)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(10, 9)),
            );
            ui.label(format!(
                "{} / 64 znaků",
                self.typed.chars().filter(char::is_ascii_hexdigit).count()
            ));
            input.lost_focus() && ui.input(|i| i.key_pressed(KeyCode::Enter))
        } else {
            false
        };
        if !self.error.is_empty() {
            ui.colored_label(ROSE, &self.error);
        }
        ui.add_space(10.);
        if ui
            .add_sized(
                [ui.available_width(), 40.],
                Button::new(RichText::new(label).strong().color(swatch().ink))
                    .fill(swatch().accent)
                    .corner_radius(radius(10)),
            )
            .clicked()
            || enter
        {
            if self.page == Page::Save {
                self.change(Page::Confirm);
            } else {
                self.start();
            }
            return false;
        }
        match self.page {
            Page::Confirm | Page::Save => {
                if self.page == Page::Confirm && ui.link("Znovu zobrazit kód").clicked() {
                    self.change(Page::Save);
                }
                if ui.button("Zrušit aktivaci").clicked() {
                    match vault::cancel_setup() {
                        Ok(()) => {
                            self.status = Status::Off;
                            self.change(Page::Idle);
                            return true;
                        }
                        Err(e) => self.error = e.to_string(),
                    }
                }
            }
            Page::Recover if ui.link("Zpět k odemčení").clicked() => self.change(Page::Unlock),
            Page::Unlock
                if ui
                    .link("Obnovit přístup po výměně TPM nebo změně Hello")
                    .clicked() =>
            {
                self.change(Page::Recover)
            }
            _ => {}
        }
        false
    }
}
use eframe::egui::Key as KeyCode;

impl BitWave {
    pub(super) fn render_device(&mut self, ui: &mut Ui) {
        let d = &mut self.endpoint.device;
        let result = d.job.as_ref().and_then(|job| match job.rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("Operace se přerušila.".into())),
            Err(_) => None,
        });
        if let Some(r) = result {
            d.job = None;
            match r {
                Ok(key) => {
                    // A long migration may have outlasted the idle interval.
                    // Commit its result on disk, then require a fresh gesture.
                    if self.alerts.hidden
                        || self.endpoint.status.idle_seconds.is_some_and(|s| {
                            s >= u32::from(self.endpoint.record.policy.idle_minutes) * 60
                        })
                    {
                        d.status = Status::Active;
                        d.change(Page::Unlock);
                        return;
                    }
                    let recovering = d.page == Page::Recover;
                    d.status = Status::Active;
                    d.change(Page::Idle);
                    vault::activate(key);
                    if recovering {
                        self.endpoint.note("Obnoveno spárování TPM a Windows Hello");
                    }
                    self.unlock_endpoint();
                    ui.ctx().request_repaint();
                    return;
                }
                Err(message) => {
                    // A failed migration can already have committed its key.
                    // Never treat that case as a cancellable first enrollment.
                    match vault::status() {
                        Ok(status @ (Status::Active | Status::Migrating)) => {
                            d.status = status;
                            d.change(Page::Unlock);
                        }
                        Ok(Status::Requested) if d.status == Status::Requested => {}
                        _ => {
                            self.endpoint.fault = Some(
                                "Zkontroluj původní profil Windows a restartuj BitWave.".into(),
                            );
                            return;
                        }
                    }
                    d.error = message;
                }
            }
        }
        if d.draw(ui) {
            self.unlock_endpoint();
            ui.ctx().request_repaint();
        }
    }
}

impl BitWave {
    pub(in crate::app) fn vault_options(&mut self, ui: &mut Ui, unchanged: bool) {
        let e = &self.endpoint;
        let mut toggle = None;
        settings_ui::card(ui, |ui| {
            settings_ui::heading(ui, "Šifrování identity a historie");
            let status = e.device.status;
            if e.device.bound() {
                ui.label(
                    RichText::new("Aktivní   ·   TPM 2.0 a Windows Hello")
                        .color(swatch().accent)
                        .strong(),
                );
                settings_ui::hint(
                    ui,
                    "Při každém zamčení se uzavře i úložiště. Pro výměnu TPM potřebuješ obnovovací kód a původní profil Windows. Místní heslo k odemčení dat nestačí.",
                );
            } else if status == Status::Requested {
                ui.label(RichText::new("Čeká na další spuštění").color(swatch().accent));
                settings_ui::hint(
                    ui,
                    "Ukonči BitWave přes nabídku u hodin a znovu ho otevři. Po ověření dostaneš obnovovací kód. Data dosud chrání původní ochrana účtu Windows.",
                );
                if ui.button("Zrušit plánovanou aktivaci").clicked() {
                    toggle = Some(false);
                }
            } else {
                ui.label(RichText::new("Ochrana účtem Windows   ·   DPAPI").color(swatch().sub));
                match &e.device.tpm {
                    Some(Ok(())) => {
                        ui.colored_label(swatch().accent, "TPM 2.0 je dostupné.");
                    }
                    Some(Err(message)) => {
                        ui.colored_label(ROSE, message);
                    }
                    None => {
                        ui.label("Kontroluji dostupnost TPM 2.0…");
                    }
                }
                if !compatible(e.policy()) || !unchanged {
                    settings_ui::hint(
                        ui,
                        "Nejdřív ulož Zvýšený nebo Maximální profil s Windows Hello.",
                    );
                } else {
                    settings_ui::hint(
                        ui,
                        "Před aktivací zálohuj identitu i místnosti. Při dalším spuštění si uložíš obnovovací kód. Převod je trvalý. Starší verze data neotevřou.",
                    );
                    if ui
                        .add_enabled(
                            e.hello == Some(true) && matches!(e.device.tpm, Some(Ok(()))),
                            Button::new("Připravit šifrování při dalším spuštění…"),
                        )
                        .clicked()
                    {
                        toggle = Some(true);
                    }
                }
            }
        });
        if let Some(enable) = toggle {
            let label = if enable {
                "Připravit šifrování dat"
            } else {
                "Zrušit plánované šifrování"
            };
            self.authorize(label, move |app| match vault::schedule(enable) {
                Ok(()) => {
                    app.endpoint.device.status = if enable {
                        Status::Requested
                    } else {
                        Status::Off
                    };
                    app.endpoint.device.deferred = enable;
                    app.endpoint.save_error = None;
                }
                Err(e) => {
                    app.endpoint.save_error = Some(format!("Nastavení šifrování se nezdařilo. {e}"))
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_code_format_and_incomplete_entry() {
        let text = "01234567-89ABCDEF-01234567-89ABCDEF\n01234567-89ABCDEF-01234567-89ABCDEF";
        let key = decode_code(text).unwrap();
        assert_eq!(key[0], 1);
        assert_eq!(key[31], 239);
        assert!(decode_code(&text[1..]).is_none());
        assert!(decode_code(&(text.to_string() + "0")).is_none());
        assert!(decode_code(&text.replace('B', "X")).is_none());
        assert!(decode_code(&text.to_lowercase()).unwrap() == key);
        let mut d = Device::default();
        d.begin_setup();
        d.change(Page::Confirm);
        d.typed.push_str("00");
        d.start();
        assert!(d.typed.is_empty() && d.job.is_none() && !d.error.is_empty());
        d.reset();
        assert!(d.code.is_none() && !d.needed());
    }
    #[test]
    fn locked_storage_only_opens_on_the_current_worker_success() {
        let mut a = BitWave::default();
        a.endpoint.record.policy = Policy::for_profile(Profile::Enhanced);
        a.endpoint.device.status = Status::Requested;
        a.lock_endpoint("test");
        assert!(a.endpoint.challenge.is_some());
        // Simulate the completion of the old lock's Hello approval.
        a.endpoint.challenge = None;
        a.unlock_endpoint();
        assert!(a.endpoint.locked && a.endpoint.device.page == Page::Save);
        let ctx = Context::default();
        let draw = |a: &mut BitWave| {
            ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 860., 590.)),
                    ..Default::default()
                },
                |ctx| a.draw_endpoint(ctx),
            )
        };
        let out = draw(&mut a);
        assert!(out.shapes.iter().any(
            |entry| matches!(&entry.shape,Shape::Text(t) if t.galley.text()=="Kód mám uložený")
        ));
        a.endpoint.device.status = Status::Active;
        a.lock_endpoint("test");
        assert!(a.endpoint.device.code.is_none() && a.endpoint.challenge.is_none());
        let send_result = |a: &mut BitWave, value| {
            let (send, rx) = mpsc::channel();
            send.send(value).unwrap();
            a.endpoint.device.job = Some(Job {
                rx,
                progress: Arc::default(),
            });
            let _ = draw(a);
        };
        a.alerts.hidden = true;
        send_result(&mut a, Ok(Zeroizing::new([12; 32])));
        assert!(a.endpoint.locked && !vault::is_open());
        a.alerts.hidden = false;
        send_result(&mut a, Ok(Zeroizing::new([12; 32])));
        assert!(!a.endpoint.locked && vault::is_open());
        a.lock_endpoint("test");
        assert!(a.endpoint.locked && !vault::is_open());
    }
    #[test]
    fn vault_lock_discards_worker_and_forbids_downgrade() {
        let mut a = BitWave::default();
        a.endpoint.record.policy = Policy::for_profile(Profile::Maximum);
        a.endpoint.device.status = Status::Active;
        a.request_endpoint_policy(Policy::for_profile(Profile::Standard));
        assert!(a.endpoint.challenge.is_none());
        a.request_endpoint_policy(Policy::default());
        assert!(a.endpoint.challenge.is_none());
        let progress = Arc::new(Progress::default());
        let (send, rx) = mpsc::channel();
        vault::test_unlock();
        a.endpoint.device.job = Some(Job {
            rx,
            progress: progress.clone(),
        });
        a.lock_endpoint("test");
        assert!(send.send(Ok(Key::default())).is_err());
        assert!(progress.canceled.load(Ordering::Acquire));
        assert!(a.endpoint.locked && !vault::is_open());
        a.unlock_endpoint();
        assert!(a.endpoint.locked && a.endpoint.device.page == Page::Unlock);
        assert!(a.endpoint.challenge.is_none());
    }
}
