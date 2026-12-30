//! Application-level lock. Windows session events take precedence over a
//! completed Hello operation, hotkeys and reconnect requests in the same frame.
use super::{
    endpoint_native as native,
    endpoint_settings::{Policy, Profile},
    *,
};
use crate::net::history::{History, Startup};
use std::sync::mpsc::{self, Receiver};
use zeroize::Zeroizing;
mod device;
mod prompt;
use crate::vault::{self, Status as DeviceStatus};
mod store;
use prompt::{Challenge, Purpose};
use store::{Record, Verifier};

#[cfg(not(test))]
unsafe extern "C" {
    fn wr_copy_invite(text: *const u16, len: u32, expire: i32) -> u32;
}

#[derive(Default)]
pub(crate) struct Endpoint {
    record: Record,
    device: device::Device,
    fault: Option<String>,
    locked: bool,
    need_home: bool,
    manual: bool,
    status: native::Status,
    settings_open: bool,
    hello: Option<bool>,
    recovery_available: bool,
    save_error: Option<String>,
    check: Option<Receiver<Result<(), &'static str>>>,
    challenge: Option<Challenge>,
    failures: u8,
    retry: Option<Instant>,
    events: VecDeque<String>,
    #[cfg(test)]
    pub(super) clipboard: Option<Zeroizing<String>>,
}
impl Endpoint {
    pub(crate) fn load() -> Self {
        let loaded = || -> anyhow::Result<Self> {
            let status = vault::startup()?;
            let record = Record::load(&Record::path()?)?;
            anyhow::ensure!(
                status == DeviceStatus::Off || device::compatible(record.policy),
                "Chybí odpovídající profil s Windows Hello."
            );
            let mut result = Self {
                record,
                ..Self::default()
            };
            result.device.status = status;
            Ok(result)
        };
        loaded().unwrap_or_else(|e| Self {
            fault: Some(format!("Nastavení zabezpečení nelze načíst. {e}")),
            ..Self::default()
        })
    }
    pub(super) fn vault_required(&self) -> bool {
        self.device.status != DeviceStatus::Off
    }
    pub(super) fn policy(&self) -> Policy {
        self.record.policy
    }
    pub(super) fn shortcut_available(&self) -> bool {
        self.status.hotkey
    }
    pub(super) fn session_watch(&self) -> bool {
        self.status.session_watch
    }
    pub(super) fn idle_seconds(&self) -> Option<u32> {
        self.status.idle_seconds
    }
    pub(super) fn hello_available(&self) -> Option<bool> {
        self.hello
    }
    pub(super) fn events(&self) -> impl Iterator<Item = &str> {
        self.events.iter().map(String::as_str)
    }
    fn note(&mut self, what: &'static str) {
        if what == "Neúspěšné ověření hesla" {
            crate::app::Category::Security.warn(what);
        } else {
            crate::app::Category::Security.record(what);
        }
        self.events.push_front(format!(
            "{}    {what}",
            chrono::Local::now().format("%H:%M:%S")
        ));
        self.events.truncate(8);
    }
    pub(crate) fn can_connect(&self) -> bool {
        self.fault.is_none()
            && (!self.policy().enabled || self.policy().profile == Profile::Standard)
    }
    fn reason(&self, status: native::Status) -> Option<&'static str> {
        if status.lock_requested || (status.session_blocked && !self.locked) {
            Some("Zabezpečení relace Windows")
        } else if self.policy().enabled && (self.manual || status.emergency) {
            Some("Ruční uzamčení")
        } else if !self.locked
            && self.policy().enabled
            && status
                .idle_seconds
                .is_some_and(|s| s >= u32::from(self.policy().idle_minutes) * 60)
        {
            Some("Uzamčeno po nečinnosti")
        } else {
            None
        }
    }
    // Headless egui has no HWND. Keep each simulated desktop isolated and
    // exercise the actual invitation passed to the clipboard in UI tests.
    #[cfg(test)]
    pub(super) fn copy_invite(&mut self, code: String) -> bool {
        self.clipboard = Some(Zeroizing::new(code));
        true
    }
    #[cfg(not(test))]
    pub(super) fn copy_invite(&mut self, code: String) -> bool {
        let code = Zeroizing::new(code);
        let text = Zeroizing::new(code.encode_utf16().chain([0]).collect::<Vec<_>>());
        // SAFETY: NUL terminated UTF-16, copied by the native UI thread before return.
        unsafe {
            wr_copy_invite(
                text.as_ptr(),
                text.len() as u32,
                self.policy().clear_clipboard.into(),
            ) != 0
        }
    }
    pub(crate) fn configuration_loaded(&self) -> bool {
        self.fault.is_none()
    }
    pub(super) fn updating(&self) -> bool {
        self.locked || self.pending_screen() || self.device.busy()
    }
    pub(super) fn pending_screen(&self) -> bool {
        self.manual || self.challenge.is_some()
    }
    pub(super) fn save_error(&self) -> Option<&str> {
        self.save_error.as_deref()
    }
    pub(super) fn refresh_hello(&mut self) {
        self.device.probe();
        self.hello = None;
        self.recovery_available = false;
        self.check = Some(native::check_hello());
    }
    fn poll_hello(&mut self, open: bool) {
        if open && !self.settings_open && self.check.is_none() {
            self.refresh_hello();
        }
        self.settings_open = open;
        if let Some(rx) = &self.check {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                result => {
                    self.recovery_available =
                        matches!(result,Ok(Err(reason)) if native::unavailable(reason));
                    self.hello = Some(matches!(result, Ok(Ok(()))));
                }
            }
            self.check = None;
        }
    }
    fn commit(&mut self, record: Record) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.vault_required() || device::compatible(record.policy),
            "Šifrovaná data vyžadují zvýšenou nebo maximální ochranu."
        );
        record.save(&Record::path()?)?;
        self.save_error = None;
        self.record = record;
        self.configure_native();
        self.note("Nastavení zabezpečení uloženo");
        Ok(())
    }
    fn configure_native(&self) {
        let p = self.policy();
        native::enable_hotkey(p.enabled);
        native::set_idle_limit(
            if p.enabled {
                u32::from(p.idle_minutes) * 60
            } else {
                0
            },
            p.enabled && p.profile == Profile::Maximum,
        );
    }
    fn reset_attempts(&mut self) {
        self.failures = 0;
        self.retry = None;
    }
    fn failed(&mut self) {
        self.failures = self.failures.saturating_add(1);
        let delay = 1u64 << self.failures.saturating_sub(1).min(5);
        self.retry = Some(Instant::now() + Duration::from_secs(delay));
        self.note("Neúspěšné ověření hesla");
    }
}

impl BitWave {
    pub(crate) fn start_endpoint(&mut self, endpoint: Endpoint, home: Option<(History, Startup)>) {
        self.endpoint = endpoint;
        self.endpoint.configure_native();
        if let Some((history, plan)) = home
            && self.endpoint.can_connect()
        {
            self.open_home(history, plan);
        }
        if self.endpoint.policy().enabled || self.endpoint.fault.is_some() {
            self.lock_endpoint("Uzamčeno při spuštění");
        }
    }
    pub(super) fn restore_endpoint(&mut self) {
        self.endpoint.configure_native();
        // Preserve the locked state and never replay pending authentication.
        let status = native::poll();
        self.endpoint.status = status;
        if let Some(reason) = self.endpoint.reason(status) {
            self.lock_endpoint(reason);
        } else if self.endpoint.locked
            || self.endpoint.pending_screen()
            || self.endpoint.fault.is_some()
            || self.endpoint.device.needs_privacy()
            || self.alerts.hidden
                && self.endpoint.policy().enabled
                && self.endpoint.policy().profile == Profile::Maximum
        {
            self.lock_endpoint("Obnovení grafického zařízení");
        } else {
            native::set_locked(false);
        }
    }
    fn lock_endpoint(&mut self, reason: &'static str) {
        // Dropping the challenge revokes its receiver and any one-use action.
        self.endpoint.challenge = None;
        self.endpoint.manual = false;
        self.endpoint.device.reset();
        self.endpoint.note(reason);
        self.alerts.protect_notices(true);
        if !cfg!(test) {
            native::set_locked(true);
        }
        if !self.endpoint.locked {
            self.endpoint.locked = true;
            self.lock_media();
            self.close_tabs();
            self.access = Default::default();
            self.identity = Default::default();
            self.spellbook = Default::default();
            self.find.rooms = Default::default();
            self.copied = None;
            if !self.endpoint.can_connect() {
                self.drop_locked_rooms();
                self.endpoint.need_home = true;
            }
        }
        vault::lock();
        if self.endpoint.policy().enabled
            && self.endpoint.fault.is_none()
            && !self.endpoint.device.bound()
        {
            self.endpoint.challenge = Some(Challenge::new(Purpose::Unlock, self.endpoint.policy()));
        }
    }
    fn unlock_endpoint(&mut self) {
        if self.endpoint.status.session_blocked || self.endpoint.fault.is_some() {
            return;
        }
        if self.endpoint.device.status == DeviceStatus::Requested && !self.endpoint.device.deferred
        {
            self.endpoint.device.begin_setup();
            return;
        }
        if self.endpoint.device.bound() && !vault::is_open() {
            return;
        }
        self.endpoint.locked = false;
        self.endpoint.challenge = None;
        self.endpoint.reset_attempts();
        if !cfg!(test) {
            native::set_locked(false);
        }
        if std::mem::take(&mut self.endpoint.need_home) {
            let history = History::load();
            let plan = history.startup();
            self.open_home(history, plan);
        }
        self.unlock_media();
        self.alerts.protect_notices(false);
        self.endpoint.note("Odemčeno");
    }
    pub(super) fn request_endpoint_lock(&mut self) {
        if self.endpoint.policy().enabled {
            self.endpoint.manual = true;
        }
    }
    pub(super) fn request_endpoint_policy(&mut self, policy: Policy) {
        if (self.endpoint.vault_required() && !device::compatible(policy))
            || !policy.valid()
            || self.endpoint.locked
            || self.endpoint.challenge.is_some()
        {
            return;
        }
        if !self.endpoint.policy().enabled
            && policy.enabled
            && self.keys.config.lock_conflict().is_some()
        {
            return;
        }
        if !self.endpoint.policy().enabled && !policy.enabled {
            if let Err(e) = self.endpoint.commit(Record {
                policy,
                verifier: None,
            }) {
                self.endpoint.save_error =
                    Some(format!("Změnu zabezpečení se nepodařilo uložit. {e}"));
            }
            return;
        }
        self.endpoint.challenge = Some(Challenge::new(
            Purpose::Policy(policy),
            self.endpoint.policy(),
        ));
    }
    pub(super) fn request_endpoint_password(&mut self) {
        if self.endpoint.policy().enabled
            && !self.endpoint.locked
            && self.endpoint.challenge.is_none()
        {
            self.endpoint.challenge =
                Some(Challenge::new(Purpose::Password, self.endpoint.policy()));
        }
    }
    pub(super) fn authorize(
        &mut self,
        label: &'static str,
        action: impl FnOnce(&mut BitWave) + 'static,
    ) {
        if self.endpoint.locked || self.endpoint.challenge.is_some() {
            return;
        }
        if self.endpoint.policy().enabled {
            self.endpoint.challenge = Some(Challenge::new(
                Purpose::Operation(label, Box::new(action)),
                self.endpoint.policy(),
            ));
        } else {
            action(self);
        }
    }
    pub(super) fn media_controls(&mut self) {
        self.thumbnail_click();
        self.with_owner(|a| {
            a.handle_keys();
            native::capture_indicator(
                a.active_mic() || a.voice.trial.recording(),
                a.sharing.is_some(),
            );
        });
    }
    pub(super) fn endpoint_frame(&mut self, ctx: &Context) -> bool {
        let status = native::poll();
        self.endpoint.status = status;
        let tray_lock = self.alerts.hidden
            && !self.endpoint.locked
            && self.endpoint.policy().enabled
            && self.endpoint.policy().profile == Profile::Maximum;
        let conceal = self.endpoint.device.needs_privacy()
            && (self.alerts.hidden
                || status
                    .idle_seconds
                    .is_some_and(|s| s >= u32::from(self.endpoint.policy().idle_minutes) * 60));
        if let Some(reason) = self
            .endpoint
            .reason(status)
            .or(conceal.then_some("Skrytí obnovovacího kódu"))
            .or(tray_lock.then_some("Skrytí do oznamovací oblasti"))
        {
            self.lock_endpoint(reason);
        } else if self.endpoint.locked
            && !status.session_blocked
            && !self.endpoint.policy().enabled
            && self.endpoint.fault.is_none()
        {
            self.unlock_endpoint();
        }
        if self.endpoint.locked {
            spell::clear_private(ctx);
        }
        self.endpoint
            .poll_hello(!self.endpoint.locked && self.preferences.tab == Some(Tab::Security));
        if self.endpoint.policy().enabled || self.endpoint.locked {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        self.endpoint.device.poll();
        if self.endpoint.device.busy()
            || self.endpoint.check.is_some()
            || self
                .endpoint
                .challenge
                .as_ref()
                .is_some_and(Challenge::working)
        {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        if !self.endpoint.locked && self.endpoint.challenge.is_none() {
            return false;
        }
        self.alerts.reading = false;
        if !self.endpoint.locked || self.endpoint.can_connect() {
            self.poll(ctx);
            if !self.endpoint.locked {
                self.media_controls();
            }
        }
        self.draw_endpoint(ctx);
        true
    }
}
