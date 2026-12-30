//! Local UI sounds. Only committed changes in the room can signal a remote call.
use super::*;
use serde::{Deserialize, Serialize};
use settings::Preferences;

unsafe extern "C" {
    fn wr_play(pcm: *const u8, bytes: u32, volume: u32) -> i32;
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub(in crate::app) enum Ringtone {
    #[default]
    Wave,
    Dew,
    Sonar,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::app) struct Actions {
    pub(in crate::app) ring: bool,
    pub(super) tone: Ringtone,
    call: bool,
    microphone: bool,
    listening: bool,
    pub(in crate::app) share: bool,
}
impl Default for Actions {
    fn default() -> Self {
        Self {
            ring: true,
            tone: Default::default(),
            call: true,
            microphone: true,
            listening: true,
            share: true,
        }
    }
}
impl Actions {
    pub(super) fn silent() -> Self {
        Self {
            ring: false,
            tone: Default::default(),
            call: false,
            microphone: false,
            listening: false,
            share: false,
        }
    }
}

#[derive(PartialEq, Debug, Clone, Copy)]
pub(in crate::app) enum Cue {
    Ring(Ringtone),
    Join,
    Leave,
    Message,
    Connect,
    Disconnect,
    MicOn,
    MicOff,
    ListenOn,
    ListenOff,
    Share,
    Stop,
}
use Cue::*;
impl Cue {
    fn incoming(self) -> bool {
        matches!(self, Ring(_) | Join | Leave | Message | Share | Stop)
    }
    // Embedded 24 kHz, signed 16-bit mono samples.
    fn pcm(self) -> &'static [u8] {
        match self {
            Ring(Ringtone::Wave) => include_bytes!("sounds/ring.pcm"),
            Ring(Ringtone::Dew) => include_bytes!("sounds/dew.pcm"),
            Ring(Ringtone::Sonar) => include_bytes!("sounds/sonar.pcm"),
            Join => include_bytes!("sounds/join.pcm"),
            Leave => include_bytes!("sounds/leave.pcm"),
            Message => include_bytes!("sounds/message.pcm"),
            Connect => include_bytes!("sounds/connect.pcm"),
            Disconnect => include_bytes!("sounds/disconnect.pcm"),
            MicOn => include_bytes!("sounds/mic_on.pcm"),
            MicOff => include_bytes!("sounds/mic_off.pcm"),
            ListenOn => include_bytes!("sounds/listen_on.pcm"),
            ListenOff => include_bytes!("sounds/listen_off.pcm"),
            Share => include_bytes!("sounds/share.pcm"),
            Stop => include_bytes!("sounds/stop.pcm"),
        }
    }
}
impl Preferences {
    pub(super) fn enabled(self, cue: Cue) -> bool {
        self.volume > 0
            && match cue {
                Join | Leave => self.presence_sound,
                Message => self.message_sound,
                Ring(_) => self.actions.ring,
                Connect | Disconnect => self.actions.call,
                MicOn | MicOff => self.actions.microphone,
                ListenOn | ListenOff => self.actions.listening,
                Share | Stop => self.actions.share,
            }
    }
}
#[derive(Default)]
pub(super) struct Player {
    last_ring: Option<Instant>,
    ring_tab: Option<u64>,
    last_share: Option<Instant>,
    playing: Option<(Cue, Instant, bool)>,
    failed: bool,
}
impl Player {
    pub(super) fn stop_notifications(&mut self) {
        if matches!(self.playing, Some((cue, _, false)) if cue.incoming()) {
            self.stop();
        }
    }
    fn play(&mut self, cue: Cue, volume: u8, preview: bool) {
        self.pcm(cue.pcm(), cue, volume, preview);
    }
    fn pcm(&mut self, data: &[u8], cue: Cue, volume: u8, preview: bool) {
        self.failed = unsafe { wr_play(data.as_ptr(), data.len() as u32, volume.into()) } == 0;
        self.playing = (!self.failed).then(|| {
            (
                cue,
                Instant::now() + Duration::from_secs_f32(data.len() as f32 / 48000.),
                preview,
            )
        });
    }
    fn stop(&mut self) {
        if let Some((_, end, _)) = self.playing.take()
            && Instant::now() < end
        {
            unsafe {
                wr_play(std::ptr::null(), 0, 0);
            }
        }
    }
    pub(super) fn leave_room(&mut self) {
        if self.ring_tab.is_some() || !matches!(self.playing, Some((Ring(_), _, false))) {
            self.reset();
        }
    }
    pub(super) fn reset(&mut self) {
        self.stop();
        *self = Self::default();
    }
    fn allow(&mut self, cue: Cue, now: Instant) -> bool {
        if let Some((Ring(_), end, false)) = self.playing
            && now < end
            && matches!(cue, Join | Leave | Message | Share | Stop)
        {
            return false;
        }
        // Repeated remote toggles must not keep the listener's device ringing.
        let (last, delay) = match cue {
            Ring(_) => (&mut self.last_ring, Duration::from_secs(20)),
            Share | Stop => (&mut self.last_share, Duration::from_millis(650)),
            _ => return true,
        };
        if last.is_some_and(|t| now.saturating_duration_since(t) < delay) {
            return false;
        }
        *last = Some(now);
        true
    }
    pub(super) fn options(&mut self, ui: &mut Ui, p: &mut Preferences) -> bool {
        let mut dragging = false;
        let mut preview = None;
        settings_ui::card(ui, |ui| {
            settings_ui::heading(ui, "Zvuky oznámení a akcí");
            dragging = settings_ui::slider_row(
                ui,
                "Hlasitost",
                Slider::new(&mut p.volume, 0..=100).suffix(" %"),
            )
            .dragged();
            settings_ui::hint(
                ui,
                "Zvuky přehraje výchozí výstup Windows. Hlasitost hovoru se nezmění.",
            );
            ui.separator();
            settings_ui::switch(ui, &mut p.actions.ring, "Vyzvánění při zahájení hovoru");
            ui.horizontal(|ui| {
                for (tone, name) in [
                    (Ringtone::Wave, "Vlna"),
                    (Ringtone::Dew, "Kapky"),
                    (Ringtone::Sonar, "Sonar"),
                ] {
                    if ui
                        .add(settings_ui::choice(name, p.actions.tone == tone))
                        .clicked()
                    {
                        p.actions.tone = tone;
                        preview = Some(Ring(tone));
                    }
                }
                if ui
                    .add_enabled(p.volume > 0, controls::secondary("Poslechnout"))
                    .clicked()
                {
                    preview = Some(Ring(p.actions.tone));
                }
            });
            settings_ui::hint(
                ui,
                "Zazní jednou, když někdo v místnosti zahájí hovor a ty v něm ještě nejsi.",
            );
            ui.separator();
            for (name, enabled, first, second) in [
                (
                    "Zpráva mimo otevřený chat",
                    &mut p.message_sound,
                    ("Zpráva", Message),
                    None,
                ),
                (
                    "Příchody a odchody",
                    &mut p.presence_sound,
                    ("Příchod", Join),
                    Some(("Odchod", Leave)),
                ),
                (
                    "Můj hovor",
                    &mut p.actions.call,
                    ("Připojení", Connect),
                    Some(("Zavěšení", Disconnect)),
                ),
                (
                    "Mikrofon",
                    &mut p.actions.microphone,
                    ("Zapnutí", MicOn),
                    Some(("Ztlumení", MicOff)),
                ),
                (
                    "Poslech",
                    &mut p.actions.listening,
                    ("Zapnutí", ListenOn),
                    Some(("Vypnutí", ListenOff)),
                ),
                (
                    "Sdílení obrazovky",
                    &mut p.actions.share,
                    ("Začátek", Share),
                    Some(("Konec", Stop)),
                ),
            ] {
                let (r, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), TEXT_BOX_HEIGHT),
                    Sense::hover(),
                );
                let x = r.right() - 204.;
                settings_ui::switch_at(ui, r.with_max_x(x - 16.), enabled, name);
                for (i, (label, cue)) in std::iter::once(first).chain(second).enumerate() {
                    let area = rect(x + 105. * i as f32, r.top(), 99., TEXT_BOX_HEIGHT);
                    if ui
                        .put(area, controls::secondary(label))
                        .on_hover_text(format!("Poslechnout · {name}"))
                        .clicked()
                    {
                        preview = Some(cue);
                    }
                }
            }
            settings_ui::hint(
                ui,
                if p.volume == 0 {
                    "Zvuky i ukázky jsou vypnuté. Zvyš hlasitost pro poslech."
                } else {
                    "Tlačítka vpravo přehrají ukázku i u vypnuté volby. Držení Push to Talk je tiché."
                },
            );
            if self.failed {
                ui.colored_label(ROSE, "Výchozí zvukový výstup Windows není dostupný.");
            }
        });
        if p.volume == 0
            || self
                .playing
                .is_some_and(|(c, _, test)| !test && !p.enabled(c))
        {
            self.stop();
        }
        if p.volume > 0
            && let Some(cue) = preview
        {
            self.play(cue, p.volume, true);
        }
        dragging
    }
}

impl Alerts {
    pub(super) fn room_prefs(&self) -> Preferences {
        let n = self.room;
        let mut p = self.prefs;
        p.visuals = n.visuals.unwrap_or(p.visuals);
        p.previews = n.previews.unwrap_or(p.previews);
        p.presence = n.presence.unwrap_or(p.presence);
        p.presence_sound = n.presence_sound.unwrap_or(p.presence_sound);
        p.message_sound = n.message_sound.unwrap_or(p.message_sound);
        p.volume = n.volume.unwrap_or(p.volume);
        p.actions.ring = n.ring.unwrap_or(p.actions.ring);
        p.actions.share = n.share.unwrap_or(p.actions.share);
        p.messages = n.messages.unwrap_or(p.messages);
        p.chime = n.chime.unwrap_or(p.chime);
        p
    }
    pub(in crate::app) fn play_clip(&mut self, data: &[u8]) {
        let volume = self.room_prefs().volume;
        if !self.private
            && !self.quiet
            && !self.room.muted()
            && self.attached
            && volume > 0
            && data.len() <= 48000
        {
            self.sounds.pcm(data, Message, volume, true);
        }
    }
    pub(in crate::app) fn pack_sample(&mut self, cue: Cue) {
        let volume = self.room_prefs().volume;
        if !self.private && !self.quiet && !self.room.muted() && self.attached && volume > 0 {
            self.sounds.play(cue, volume, true);
        }
    }
    pub(in crate::app) fn direct_cue(&mut self, cue: Cue) {
        self.cue_for(cue, None);
    }
    pub(in crate::app) fn cue(&mut self, cue: Cue) {
        self.cue_for(cue, Some(self.tab));
    }
    pub(super) fn direct_ring(&mut self) {
        self.cue_for(Ring(self.prefs.actions.tone), None);
    }
    fn cue_for(&mut self, cue: Cue, ring_tab: Option<u64>) {
        let p = if ring_tab.is_some() {
            self.room_prefs()
        } else {
            self.prefs
        };
        if !self.private
            && !((self.quiet || (ring_tab.is_some() && self.room.muted())) && cue.incoming())
            && self.attached
            && p.enabled(cue)
            && self.sounds.allow(cue, Instant::now())
        {
            if matches!(cue, Ring(_)) {
                self.sounds.ring_tab = ring_tab;
            }
            use crate::net::history::ambience::Chime;
            let sample = if cue == Join && ring_tab.is_some() {
                self.entry_chime.unwrap_or(Join)
            } else if cue == Message && ring_tab.is_some() {
                match p.chime {
                    Chime::Message => Message,
                    Chime::Join => Join,
                    Chime::Connect => Connect,
                    Chime::Listen => ListenOn,
                }
            } else {
                cue
            };
            self.sounds.play(sample, p.volume, false);
            if let Some((playing, _, _)) = &mut self.sounds.playing {
                *playing = cue;
            }
        }
    }
    pub(in crate::app) fn stop_ring(&mut self) {
        self.stop_ring_for(Some(self.tab));
    }
    pub(in crate::app) fn stop_direct_ring(&mut self) {
        self.stop_ring_for(None);
    }
    fn stop_ring_for(&mut self, tab: Option<u64>) {
        if let Some(tab) = tab {
            self.end_ringing(Target::Room(tab));
        } else if let Some((target @ Target::Social(DirectCall(_)), _)) = self.ringing {
            self.end_ringing(target);
        }
        if self.sounds.ring_tab == tab && matches!(self.sounds.playing, Some((Ring(_), _, false))) {
            self.sounds.stop();
        }
    }
    pub(in crate::app) fn stop_preview(&mut self) {
        if matches!(self.sounds.playing, Some((_, _, true))) {
            self.sounds.stop();
        }
    }
}
fn room_cue(
    old: &Room,
    next: &Room,
    me: Peer,
    listening: bool,
    initial: bool,
    tone: Ringtone,
) -> Option<Cue> {
    if initial || !old.members.contains_key(&me) || !next.members.contains_key(&me) {
        return None;
    }
    let first_caller = !listening
        && !old.members.values().any(|m| m.listening)
        && next
            .members
            .values()
            .any(|m| m.id != me && m.listening && old.members.contains_key(&m.id));
    if first_caller {
        return Some(Ring(tone));
    }
    match (old.sharing, next.sharing) {
        (a, Some(id)) if a != Some(id) && old.members.contains_key(&id) => Some(Share),
        (Some(id), None) if next.members.contains_key(&id) => Some(Stop),
        _ => None,
    }
}
impl BitWave {
    pub(in crate::app) fn room_sounds(&mut self, next: &Room, initial: bool) {
        let Some(me) = self.me else { return };
        let busy = self.call.is_some() || self.social.call.is_some();
        if busy || !next.members.values().any(|m| m.id != me && m.listening) {
            self.alerts.stop_ring();
        }
        if let Some(sound) = room_cue(
            &self.room,
            next,
            me,
            busy,
            initial,
            self.alerts.prefs.actions.tone,
        ) {
            if matches!(sound, Ring(_)) {
                self.alerts.notify(Kind::Call, &self.find.title, "");
            } else {
                self.alerts.cue(sound);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_new_call_in_the_current_room_rings() {
        let mut old = Room::default();
        for (i, name) in [(1, "Eva"), (2, "Jan"), (3, "Lukáš")] {
            old.join(i, name.into()).unwrap();
        }
        let mut next = old.clone();
        let event = |a: &Room, b: &Room| room_cue(a, b, 1, false, false, Ringtone::Sonar);
        next.members.get_mut(&2).unwrap().listening = true;
        assert_eq!(event(&old, &next), Some(Ring(Ringtone::Sonar)));
        assert_eq!(event(&Room::default(), &next), None);
        assert_eq!(event(&next, &next), None);
        assert_eq!(room_cue(&old, &next, 1, false, true, Ringtone::Dew), None);
        assert_eq!(room_cue(&old, &next, 1, true, false, Ringtone::Wave), None);
        let mut other = next.clone();
        other.members.get_mut(&3).unwrap().listening = true;
        assert_eq!(event(&next, &other), None);
        assert_eq!(event(&other, &old), None);
        let mut self_only = old.clone();
        self_only.members.get_mut(&1).unwrap().listening = true;
        assert_eq!(event(&old, &self_only), None);
        old.leave(2);
        assert_eq!(event(&old, &next), None);
        other.sharing = Some(2);
        assert_eq!(event(&next, &other), Some(Share));
        assert_eq!(event(&other, &next), Some(Stop));
        assert_eq!(event(&other, &old), None);
        assert_eq!(event(&other, &other), None);
    }

    #[test]
    fn ringing_has_priority_and_a_cooldown() {
        let mut player = Player::default();
        let t = Instant::now();
        let ring = Ring(Ringtone::Dew);
        assert!(player.allow(ring, t));
        player.playing = Some((ring, t + Duration::from_secs(1), false));
        assert!(!player.allow(Message, t));
        assert!(!player.allow(Join, t));
        assert!(player.allow(Connect, t));
        assert!(player.allow(Message, t + Duration::from_secs(2)));
        assert!(!player.allow(ring, t + Duration::from_secs(19)));
        assert!(player.allow(ring, t + Duration::from_secs(20)));
        assert!(player.allow(Share, t + Duration::from_secs(21)));
        assert!(!player.allow(Stop, t + Duration::from_secs(21)));
    }

    #[test]
    fn quiet_stops_incoming_alerts_but_preserves_manual_previews() {
        let mut alerts = Alerts::default();
        let ring = Ring(Ringtone::Dew);
        for cue in [Join, Leave, Message, ring, Share, Stop] {
            assert!(cue.incoming());
            alerts.sounds.playing = Some((cue, Instant::now(), false));
            alerts.sounds.stop_notifications();
            assert!(alerts.sounds.playing.is_none());
            alerts.sounds.playing = Some((cue, Instant::now(), true));
            alerts.sounds.stop_notifications();
            assert!(alerts.sounds.playing.is_some());
        }
        alerts.sounds.playing = Some((ring, Instant::now(), false));
        alerts.stop_ring();
        assert!(alerts.sounds.playing.is_some());
        alerts.stop_direct_ring();
        assert!(alerts.sounds.playing.is_none());
    }

    #[test]
    fn sound_bank_is_distinct_bounded_and_can_be_silenced() {
        let bank = [
            Ring(Ringtone::Wave),
            Ring(Ringtone::Dew),
            Ring(Ringtone::Sonar),
            Join,
            Leave,
            Message,
            Connect,
            Disconnect,
            MicOn,
            MicOff,
            ListenOn,
            ListenOff,
            Share,
            Stop,
        ];
        let quiet = Preferences {
            actions: Actions::silent(),
            presence_sound: false,
            ..Default::default()
        };
        let zero = Preferences {
            volume: 0,
            message_sound: true,
            ..Default::default()
        };
        for (i, cue) in bank.iter().copied().enumerate() {
            assert!(!quiet.enabled(cue) && !zero.enabled(cue));
            let pcm = cue.pcm();
            assert!((2400..=96000).contains(&pcm.len()) && pcm.len().is_multiple_of(2));
            assert!(bank[..i].iter().all(|other| other.pcm() != pcm));
            let peak = pcm
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| i16::from_le_bytes(*p).unsigned_abs())
                .max()
                .unwrap();
            assert!((2000..8000).contains(&peak));
            assert!(
                i16::from_le_bytes(pcm[pcm.len() - 2..].try_into().unwrap()).unsigned_abs() < 10
            );
        }
    }

    #[test]
    #[ignore = "Uses the default Windows sound output with silent samples"]
    fn windows_sound_bank_silent_playback() {
        let data = [0u8; 96000];
        unsafe {
            assert_eq!(wr_play(data.as_ptr(), 1, 50), 0);
            assert_eq!(wr_play(data.as_ptr(), 2400, 0), 0);
            assert_ne!(wr_play(data.as_ptr(), data.len() as u32, 100), 0);
            assert_ne!(wr_play(data.as_ptr(), 2400, 25), 0);
            assert_ne!(wr_play(std::ptr::null(), 0, 0), 0);
        }
    }
}
