use super::*;

unsafe extern "C" {
    fn wr_bind(slot: u32, code: u32, probe: i32) -> i32;
    fn wr_capture(mode: i32) -> u32;
    fn wr_keys() -> u32;
    fn wr_open_picker();
    fn wr_held(code: u32) -> i32;
}

const MIC: usize = 0;
const SOUND: usize = 1;
const SHARE: usize = 2;
const PUSH: usize = 3;
const RELEASE: u32 = 16;
const LOCK: u32 = 0x64c; // Ctrl + Shift + L
const ROWS: [(&str, Icon); 4] = [
    ("Ztlumit / zapnout mikrofon", Icon::Mic),
    ("Vypnout / zapnout poslech", Icon::Speaker),
    ("Sdílet / ukončit sdílení", Icon::Display),
    ("Push to Talk", Icon::Push),
];

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Config {
    pub codes: [u32; 4],
    pub ptt: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            codes: [0x64d, 0x644, 0x653, 0x78],
            ptt: false,
        }
    }
}
fn valid(code: u32) -> bool {
    let key = code & 255;
    let mods = code >> 8;
    mods <= 7
        && (matches!(key,0x70..=0x7a|0x7c..=0x87)
            || (mods & 3 != 0 && matches!(key,0x20|0x30..=0x39|0x41..=0x5a|0x60..=0x69)))
        && !(mods == 1 && key == 0x73)
}
fn label(code: u32) -> String {
    if code == 0 {
        return "Nepřiřazeno".into();
    }
    let mut name = String::new();
    for (flag, text) in [(0x200, "Ctrl + "), (0x400, "Shift + "), (0x100, "Alt + ")] {
        if code & flag != 0 {
            name.push_str(text);
        }
    }
    let key = code & 255;
    match key {
        32 => name.push_str("Mezerník"),
        0x60..=0x69 => name.push_str(&format!("Num {}", key - 0x60)),
        0x70..=0x87 => name.push_str(&format!("F{}", key - 0x6f)),
        _ => name.push(char::from(key as u8)),
    }
    name
}
impl Config {
    pub(super) fn lock_conflict(self) -> Option<&'static str> {
        self.codes
            .iter()
            .position(|&code| code == LOCK)
            .map(|i| ROWS[i].0)
    }

    pub fn sanitized(mut self) -> Self {
        for i in 0..4 {
            let code = self.codes[i];
            if !valid(code) || self.codes[..i].contains(&code) {
                self.codes[i] = 0;
            }
        }
        // Keep hold-to-talk mode closed even if its binding is missing.
        self
    }
    fn desired(self, slot: usize, room: bool, call: bool) -> u32 {
        if !room || (slot == MIC && !call) || (slot == PUSH && !(call && self.ptt)) {
            return 0;
        }
        self.codes[slot]
    }
    fn conflict(self, slot: usize, code: u32) -> Option<&'static str> {
        (0..4)
            .find(|&n| n != slot && code != 0 && self.codes[n] == code)
            .map(|n| ROWS[n].0)
    }
}
#[derive(Default)]
pub(super) struct Keys {
    pub config: Config,
    before_reset: Option<Config>,
    pub blocked: bool,
    requested: [u32; 4],
    failed: [bool; 4],
    recording: Option<usize>,
    message: String,
}

impl Keys {
    pub(super) fn with_config(config: Config) -> Self {
        Self {
            config,
            ..Default::default()
        }
    }
}
impl BitWave {
    pub(super) fn suspend_call_input(&mut self) {
        if let Some(call) = self.social.audio.as_mut().or(self.call.as_mut()) {
            call.suspend_microphone();
        }
    }

    pub(super) fn restore_call_input(&mut self) {
        let allowed =
            !self.media_locked() && !crate::net::media_blocked() && !self.endpoint.pending_screen();
        if allowed {
            self.register_keys();
        }
        let interrupted = self
            .social
            .audio
            .as_mut()
            .or(self.call.as_mut())
            .is_some_and(Call::take_interrupted_mic);
        if !interrupted {
            return;
        }
        let direct = self.social.audio.is_some();
        let live = if direct {
            self.social
                .audio_target()
                .is_some_and(|s| !s.tx.is_closed())
        } else {
            self.in_room() && self.session.as_ref().is_some_and(|s| !s.tx.is_closed())
        };
        // A held PTT chord belongs to the old HWND. Require a fresh press,
        // preserving the user's PTT block switch and microphone selection.
        if allowed && live && !self.use_ptt() && !self.voice.trial.active() {
            self.start_mic(None);
        } else if direct {
            self.social.sync_audio();
        } else if live && allowed {
            self.sync_call();
        }
    }

    pub(super) fn in_room(&self) -> bool {
        self.me
            .is_some_and(|id| self.room.members.contains_key(&id))
            && self.session.is_some()
    }
    pub(super) fn release_keys(&mut self) {
        if self.alerts.attached {
            unsafe {
                wr_capture(0);
                for i in 0..4 {
                    wr_bind(i, 0, 0);
                }
                wr_keys();
            }
        }
        self.keys.requested = [0; 4];
        self.keys.failed = [false; 4];
    }
    pub(super) fn cancel_record(&mut self) {
        if self.keys.recording.take().is_some() && self.alerts.attached {
            unsafe {
                wr_capture(0);
            }
        }
    }
    pub(super) fn use_ptt(&self) -> bool {
        if self.social.audio.is_some() {
            self.keys.config.ptt
        } else {
            self.local.audio.ptt.unwrap_or(self.keys.config.ptt)
        }
    }
    pub(super) fn register_keys(&mut self) {
        if !self.alerts.attached {
            return;
        }
        for i in 0..4 {
            // A restored media.json can predate protection. Keep its saved
            // binding but never register it in place of the emergency lock.
            let code = if self.reserved_key(i) || (i == SHARE && self.social.call.is_some()) {
                0
            } else {
                Config {
                    ptt: self.use_ptt(),
                    ..self.keys.config
                }
                .desired(
                    i,
                    self.in_room() || self.social.audio.is_some(),
                    self.call.is_some() || self.social.audio.is_some(),
                )
            };
            if code == self.keys.requested[i] {
                continue;
            }
            self.keys.requested[i] = code;
            self.keys.failed[i] = unsafe { wr_bind(i as u32, code, 0) } == 0;
            if self.keys.failed[i] {
                unsafe {
                    wr_bind(i as u32, 0, 0);
                }
                self.error = format!(
                    "Zkratka {} je obsazená. Změň ji v Nastavení → Klávesové zkratky.",
                    label(code)
                );
            }
        }
    }
    fn reserved_key(&self, slot: usize) -> bool {
        self.keys.config.codes[slot] == LOCK && self.endpoint.policy().enabled
    }
    fn set_shortcut(&mut self, slot: usize, code: u32) {
        self.keys.message.clear();
        if code == LOCK && self.endpoint.policy().enabled {
            self.keys.message = "Ctrl + Shift + L je vyhrazeno pro uzamčení BitWave.".into();
            return;
        }
        if code != 0 && !valid(code) {
            self.keys.message="Použij Ctrl nebo Alt s písmenem, číslem či mezerníkem, případně F1–F11 nebo F13–F24.".into();
            return;
        }
        if let Some(other) = self.keys.config.conflict(slot, code) {
            self.keys.message = format!("{} už používá akce „{other}“.", label(code));
            return;
        }
        if self.alerts.attached && code != 0 && unsafe { wr_bind(slot as u32, code, 1) } == 0 {
            self.keys.message = format!(
                "{} je obsazená nebo ji Windows nepovolují. Původní zkratka zůstala zachovaná.",
                label(code)
            );
            return;
        }
        if slot == PUSH && self.use_ptt() {
            self.stop_mic();
        }
        self.keys.config.codes[slot] = code;
        self.keys.requested[slot] = u32::MAX;
        self.register_keys();
    }

    pub(super) fn stop_mic(&mut self) {
        if let Some(call) = &mut self.social.audio {
            call.mute();
            self.social.sync_audio();
            return;
        }
        if let Some(call) = &mut self.call
            && call.mic()
        {
            call.mute();
            self.sync_call();
        }
    }
    fn start_mic(&mut self, hold: Option<u32>) {
        if self.voice.trial.active() {
            return;
        }
        if let Some(tx) = self.social.audio_target().map(|session| session.tx.clone())
            && let Some(audio) = &mut self.social.audio
        {
            if let Err(e) = audio.enable(tx, self.auto_audio.input(&self.ports.mic), hold) {
                self.social.error = format!("Mikrofon se nepodařilo zapnout. {e}");
            }
            self.social.sync_audio();
            return;
        }
        if self.my_room_key().is_some_and(|k|self.media.board.blocked(k,crate::net::custom::moderation::MUTE)){
            self.error="Mikrofon je v místnosti ztlumený moderátorem.".into();
            return;
        }
        let (Some(call), Some(session)) = (&mut self.call, &self.session) else {
            return;
        };
        if let Err(e) = call.enable(session.tx.clone(), self.auto_audio.input(&self.ports.mic), hold) {
            self.error = format!("Mikrofon: {e}");
        }
        self.sync_call();
    }
    pub(super) fn toggle_mic(&mut self) {
        if self.call.is_none() && self.social.audio.is_none() {
            return;
        }
        let enabled = if self.use_ptt() {
            self.keys.blocked = !self.keys.blocked;
            self.stop_mic();
            !self.keys.blocked
        } else if self.active_mic() {
            self.stop_mic();
            false
        } else {
            self.start_mic(None);
            if !self.active_mic() {
                return;
            }
            true
        };
        self.alerts.cue(if enabled {
            alerts::Cue::MicOn
        } else {
            alerts::Cue::MicOff
        });
    }
    pub(super) fn unavailable(&self) -> bool {
        self.keys.config.codes[PUSH] == 0 || self.keys.failed[PUSH] || self.reserved_key(PUSH)
    }
    pub(super) fn mic_hint(&self) -> String {
        if self.use_ptt() {
            if self.unavailable() {
                "Nastav dostupnou klávesu v Nastavení → Klávesové zkratky.".into()
            } else {
                format!(
                    "Pro mluvení drž {}. Kliknutím povolíš nebo zablokuješ Push to Talk.",
                    label(self.keys.config.codes[PUSH])
                )
            }
        } else {
            format!("Mikrofon · {}", label(self.keys.config.codes[MIC]))
        }
    }
    pub(super) fn toggle_sound(&mut self) {
        self.voice_settings
            .set_silent(!self.voice_settings.silent());
        self.alerts.cue(if self.voice_settings.silent() {
            alerts::Cue::ListenOff
        } else {
            alerts::Cue::ListenOn
        });
    }
    pub(super) fn choose_source(&mut self) {
        if !self.role_allows_share() {
            self.error = "Tvoje role nepovoluje sdílení obrazovky.".into();
            return;
        }
        if self.social.call.is_some() {
            self.open_direct_call();
            self.social.error = "Nejdřív ukonči soukromý hovor.".into();
            return;
        }
        self.leave_people();
        self.gallery = Some(gallery::Gallery::new(screen::sources()));
        self.sound = false;
        if let Some((target, sound)) = self.paused_share
            && let Some(gallery) = &mut self.gallery
        {
            self.sound = gallery.restore_target(target) && sound && target.is_window();
        }
        self.confirm = true;
    }
    fn shortcut_share(&mut self) {
        if self.sharing.is_some() || self.requesting || self.room.sharing == self.me {
            self.stop_share();
        } else if self.hub.controlling_other() {
            self.hub.select(self.tab_id);
        } else if self.confirm {
            self.close_picker();
        } else if self.room.sharing.is_none() {
            self.close_tabs();
            self.view.fullscreen = false;
            self.expanded = false;
            if self.alerts.attached {
                unsafe { wr_open_picker() };
                self.alerts.hidden = false;
            }
            self.choose_source();
        } else {
            self.error = "Obrazovku už sdílí někdo jiný.".into();
        }
    }
    pub(super) fn handle_keys(&mut self) {
        if !self.alerts.attached {
            return;
        }
        self.register_keys();
        let events = unsafe { wr_keys() };
        if !self.in_room() && self.social.audio.is_none() {
            return;
        }
        if events & RELEASE != 0 && self.use_ptt() {
            self.stop_mic();
        }
        if self.keys.recording.is_some() {
            return;
        }
        if events & (1 << MIC) != 0 && !self.reserved_key(MIC) {
            self.toggle_mic();
        }
        if events & (1 << SOUND) != 0 && !self.reserved_key(SOUND) {
            self.toggle_sound();
        }
        if self.social.call.is_none() && events & (1 << SHARE) != 0 && !self.reserved_key(SHARE) {
            self.shortcut_share();
        }
        let code = self.keys.config.codes[PUSH];
        if events & (1 << PUSH) != 0
            && self.use_ptt()
            && !self.keys.blocked
            && !self.unavailable()
            && unsafe { wr_held(code) } != 0
        {
            self.start_mic(Some(code));
        }
    }
    pub(super) fn shortcuts_ui(&mut self, ui: &mut Ui) {
        if let Some(slot) = self.keys.recording {
            let key = unsafe { wr_capture(-1) };
            if key != 0 {
                self.cancel_record();
                if key & 255 != 27 {
                    self.set_shortcut(slot, key);
                }
            }
        }
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Ovládání v místnosti")
                    .size(16.)
                    .color(swatch().text),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.action_button("Obnovit výchozí").clicked() {
                    self.cancel_record();
                    self.stop_mic();
                    self.release_keys();
                    let previous = self.keys.config;
                    self.keys = Keys::default();
                    self.keys.before_reset = Some(previous);
                    self.register_keys();
                }
                if self.keys.before_reset.is_some()
                    && ui.action_button("Vrátit reset").clicked()
                    && let Some(previous) = self.keys.before_reset.take()
                {
                    self.cancel_record();
                    self.stop_mic();
                    self.release_keys();
                    self.keys = Keys::with_config(previous);
                    self.register_keys();
                }
            });
        });
        if !self.alerts.attached && !cfg!(test) {
            ui.colored_label(
                ROSE,
                "Globální zkratky nejsou dostupné. Zkus aplikaci znovu spustit.",
            );
        }
        ui.label(RichText::new("V místnosti fungují i na pozadí. Klikni na kombinaci a stiskni novou. Esc úpravu zruší.").color(swatch().sub));
        ui.add_space(3.);
        settings_ui::card(ui, |ui| {
            for (slot, (name, glyph)) in ROWS.into_iter().enumerate() {
                let code = self.keys.config.codes[slot];
                let editing = self.keys.recording == Some(slot);
                let tint = if self.keys.failed[slot] || self.reserved_key(slot) {
                    ROSE
                } else if editing || code != 0 {
                    swatch().accent
                } else {
                    swatch().sub
                };
                ui.horizontal(|ui| {
                    let (r, _) =
                        ui.allocate_exact_size(Vec2::splat(TEXT_BOX_HEIGHT), Sense::hover());
                    ui.painter().rect_filled(r, radius(8), swatch().field);
                    icon(ui.painter(), r.center(), glyph, tint);
                    let key_width = (ui.available_width() * 0.43).min(255.);
                    let (title, _) = ui.allocate_exact_size(
                        vec2(
                            ui.available_width()
                                - key_width
                                - TEXT_BOX_HEIGHT
                                - 2. * ui.spacing().item_spacing.x,
                            TEXT_BOX_HEIGHT,
                        ),
                        Sense::hover(),
                    );
                    text(
                        ui.painter(),
                        title.left() + 4.,
                        title.center().y,
                        name,
                        15.,
                        swatch().text,
                    );
                    let shortcut = if editing {
                        "Stiskni zkratku…".into()
                    } else {
                        label(code)
                    };
                    let mut button = controls::secondary(RichText::new(&shortcut).color(tint));
                    if editing || self.keys.failed[slot] {
                        button = button.border(tint);
                    }
                    let edit = ui.add_sized([key_width, TEXT_BOX_HEIGHT], button);
                    let action = format!("Změnit zkratku · {name} · {shortcut}");
                    edit.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, edit.enabled(), action.as_str())
                    });
                    if edit.has_focus() {
                        edit.show_tooltip_text(&action);
                    }
                    if edit.on_hover_text(&action).clicked() {
                        self.cancel_record();
                        self.keys.message.clear();
                        if !editing && self.alerts.attached {
                            self.keys.recording = Some(slot);
                            unsafe {
                                wr_capture(1);
                            }
                        }
                    }
                    let remove = ui
                        .add_enabled(
                            code != 0,
                            controls::secondary(RichText::new("×").color(swatch().sub).size(16.))
                                .min_size(Vec2::splat(TEXT_BOX_HEIGHT)),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand);
                    let title = format!("Odebrat zkratku · {name}");
                    remove.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, remove.enabled(), title.as_str())
                    });
                    if remove.has_focus() {
                        remove.show_tooltip_text(&title);
                    }
                    if remove.on_hover_text(&title).clicked() {
                        self.cancel_record();
                        self.set_shortcut(slot, 0);
                    }
                });
            }
        });
        if settings_ui::switch(
            ui,
            &mut self.keys.config.ptt,
            "Push to Talk · mluvit jen při držení zkratky",
        )
        .changed()
        {
            self.cancel_record();
            self.stop_mic();
            self.keys.blocked = false;
            self.register_keys();
        }
        ui.label(RichText::new("Ztlumení mikrofonu zablokuje i Push to Talk.").color(swatch().sub));
        ui.label(
            RichText::new("Sdílení vždy začíná výběrem zdroje. Dalším stiskem přenos ukončíš.")
                .color(swatch().sub),
        );
        ui.collapsing("Další zkratky BitWave", |ui| {
            for (key, description) in [
                ("Ctrl + K", "Vyhledávání a příkazy"),
                ("Ctrl + F", "Hledat v chatu nebo v nastavení"),
                ("/", "Vyhledat místnost mimo rozepsanou zprávu"),
                ("Alt + ← / →", "Historie navigace"),
                (self.preferences.chat.shortcut(), "Odeslat zprávu"),
                ("Shift + Enter", "Nový řádek"),
            ] {
                ui.horizontal(|ui| {
                    ui.colored_label(swatch().accent, key);
                    ui.label(description);
                });
            }
        });
        if !self.keys.message.is_empty() {
            ui.colored_label(ROSE, &self.keys.message);
        } else if self.endpoint.policy().enabled && self.keys.config.lock_conflict().is_some() {
            ui.colored_label(
                ROSE,
                "Ctrl + Shift + L nyní zamyká BitWave. Pro označenou akci vyber jinou zkratku.",
            );
        } else if self.keys.failed.iter().any(|b| *b) {
            ui.colored_label(
                ROSE,
                "Zkratka označená červeně není dostupná. Vyber jinou kombinaci.",
            );
        } else if self.keys.config.ptt && self.keys.config.codes[PUSH] == 0 {
            ui.colored_label(
                ROSE,
                "Pro Push to Talk přiřaď klávesu. Do té doby zůstane mikrofon vypnutý.",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn renderer_reset_forgets_native_bindings_but_keeps_ptt_configuration() {
        let mut a = BitWave::default();
        a.keys.config.ptt = true;
        a.keys.blocked = true;
        a.keys.recording = Some(PUSH);
        a.keys.requested = a.keys.config.codes;
        a.keys.failed[MIC] = true;
        let config = a.keys.config;
        a.suspend_graphics();
        assert!(a.keys.recording.is_none());
        assert_eq!(a.keys.requested, [0; 4]);
        assert_eq!(a.keys.failed, [false; 4]);
        assert!(a.keys.blocked);
        assert_eq!(a.keys.config, config);
    }

    #[test]
    fn lock_conflict_preserves_saved_chord() {
        let mut config = Config::default();
        assert_eq!(config.lock_conflict(), None);
        config.codes[PUSH] = LOCK;
        let saved = config.sanitized();
        assert_eq!(saved.lock_conflict(), Some("Push to Talk"));
        assert_eq!(saved.codes[PUSH], LOCK);
    }
    #[test]
    fn chords_and_duplicates() {
        assert_eq!(label(Config::default().codes[MIC]), "Ctrl + Shift + M");
        assert_eq!(label(Config::default().codes[PUSH]), "F9");
        for bad in [0x41, 0x420, 0x441, 0x7b, 0x173, 0x841, 0x10041] {
            assert!(!valid(bad));
        }
        for good in [0x241, 0x120, 0x7a, 0x87, 0x365, 0x653] {
            assert!(valid(good));
        }
        let mut a = BitWave::default();
        let old = a.keys.config;
        a.set_shortcut(MIC, old.codes[SHARE]);
        assert!(!a.keys.message.is_empty());
        assert_eq!(old, a.keys.config);
        a.set_shortcut(MIC, 0);
        a.set_shortcut(SOUND, old.codes[MIC]);
        assert_eq!(a.keys.config.codes[SOUND], old.codes[MIC]);
        a.set_shortcut(SOUND, 0x41);
        assert_eq!(a.keys.config.codes[SOUND], old.codes[MIC]);
    }
    #[test]
    fn scope_and_missing_push_key() {
        let mut c = Config::default();
        for i in 0..4 {
            assert_eq!(c.desired(i, false, true), 0);
        }
        assert_eq!(c.desired(MIC, true, false), 0);
        assert_eq!(c.desired(SHARE, true, false), c.codes[SHARE]);
        assert_eq!(c.desired(PUSH, true, true), 0);
        c.ptt = true;
        assert_eq!(c.desired(PUSH, true, true), c.codes[PUSH]);
        c.codes[PUSH] = c.codes[SOUND];
        let saved = c.sanitized();
        assert!(saved.ptt);
        assert_eq!(saved.codes[PUSH], 0);
    }
    #[test]
    fn output_toggle_preserves_volume_and_mic() {
        let mut app = BitWave::default();
        app.voice_settings
            .volume
            .store(37, std::sync::atomic::Ordering::Relaxed);
        app.toggle_sound();
        assert_eq!(app.voice_settings.output_gain(), 0.);
        app.toggle_mic();
        assert!(app.call.is_none());
        app.toggle_sound();
        assert_eq!(app.voice_settings.output_gain(), 0.37);
        app.toggle_sound();
        app.reset(String::new());
        assert_eq!(app.voice_settings.output_gain(), 0.37);
    }
}
