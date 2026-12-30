mod desktop;
mod inbox;
pub(super) mod settings;
mod sounds;
mod thumbnail;
use super::*;
use crate::net::social::Profile;
use SocialTarget::{Direct, DirectCall, Request};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
pub(super) use sounds::Cue;

unsafe extern "C" {
    fn wr_install(window: isize) -> i32;
    fn wr_wait(start: i32, visuals: i32, sounds: i32) -> u32;
    fn wr_state() -> u32;

}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Message,
    Call,
    Viewer,
    Joined,
    Left,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    Updates,
    Room(u64),
    Social(SocialTarget),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SocialTarget {
    Direct(Profile),
    DirectCall(Profile),
    Request(Profile),
}
struct Toast {
    target: Target,
    kind: Kind,
    title: String,
    text: String,
    since: Instant,
}
#[derive(Default)]
pub(super) struct Alerts {
    pub tab: u64,
    pub entry_chime: Option<Cue>,
    pub room: crate::net::history::ambience::Notices,
    pub context: Option<String>,
    sharing_display: bool,
    system_target: Option<(Target, Kind)>,
    tools: Option<thumbnail::Toolbar>,
    ringing: Option<(Target, Instant)>,
    pub(super) unread_mentions: u32,
    pub(super) quiet: bool,
    social_jump: Option<SocialTarget>,
    pub attached: bool,
    pub private: bool,
    pub focused: bool,
    pub reading: bool,
    pub hidden: bool,
    pub prefs: settings::Preferences,
    pub requested: bool,
    pub(super) dirty: bool,
    autostart: bool,
    pub(super) save_error: Option<String>,
    startup_error: Option<String>,
    pub unread: u32,
    pub jump: bool,
    pub initial_peers: bool,
    toast: Option<Toast>,
    pub(super) center_open: bool,
    inbox: VecDeque<inbox::Notice>,
    notice_serial: u64,
    sounds: sounds::Player,
}
fn excerpt(s: &str, limit: usize) -> String {
    let line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = line.chars();
    let mut result = chars.by_ref().take(limit).collect::<String>();
    if chars.next().is_some() {
        result.push('…');
    }
    result
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().filter(|v| *v != 0).chain([0]).collect()
}
impl Alerts {
    fn read_state(&mut self, ctx: &Context) {
        if self.quiet {
            self.toast = None;
            self.sounds.stop_notifications();
        }
        if self.attached {
            // Only the main UI thread touches the Win32 subclass.
            let state = unsafe { wr_state() };
            self.focused = state & 1 != 0;
            self.hidden = state & 2 != 0;
            self.jump |= state & 4 != 0;
            let visuals = state & 8 == 0;
            let sounds = state & 16 == 0;
            if visuals != self.prefs.visuals
                || sounds != self.prefs.presence_sound
                || (self.hidden && self.dirty)
            {
                self.prefs.visuals = visuals;
                self.prefs.presence_sound = sounds;
                self.save_prefs();
                self.dirty = false;
            }
            if state & 32 != 0 {
                self.requested = true;
            }
            if self.hidden || !self.focused {
                self.toast = None;
            }
        } else {
            self.focused = ctx.input(|i| i.focused);
        }
    }
    pub fn clear(&mut self) {
        self.set_unread(0);
    }
    pub fn set_unread(&mut self, count: u32) {
        self.unread = count;
        self.unread_mentions = self.unread_mentions.min(count);
    }
    pub(super) fn retry_save(&mut self) {
        self.dirty = true;
        self.flush_alerts();
    }
    pub fn flush_alerts(&mut self) {
        if self.dirty {
            self.save_prefs();
            self.dirty = false;
        }
    }
    pub fn reset(&mut self) -> Self {
        self.sounds.leave_room();
        self.center_open = false;
        self.room = Default::default();
        self.clear();
        if self
            .toast
            .as_ref()
            .is_some_and(|t| !matches!(t.target, Target::Social(_)))
        {
            self.toast = None;
        }
        self.reading = false;
        self.initial_peers = false;
        self.jump = false;
        self.end_ringing(Target::Room(self.tab));
        if !matches!(self.system_target, Some((Target::Social(_), _))) {
            self.clear_system();
        }
        std::mem::take(self)
    }
    pub(super) fn protect_notices(&mut self, locked: bool) {
        self.private = locked;
        self.tools = None;
        self.reading = false;
        self.toast = None;
        self.jump = false;
        self.social_jump = None;
        self.clear_system();
        self.ringing = None;
        if locked {
            self.clear_center();
            self.sounds.reset();
        }
    }
    pub fn set_display_sharing(&mut self, sharing: bool) {
        if sharing && !self.sharing_display {
            // Dismiss even a preview created just before the picker opened.
            self.toast = None;
            self.clear_system();
        }
        self.sharing_display = sharing;
    }
    pub fn notify(&mut self, kind: Kind, name: &str, body: &str) {
        self.notify_inner(kind, name, body, false);
    }
    pub(super) fn update_notice(&mut self, body: &str) {
        if self.prefs.visuals && !self.private && !self.quiet && !self.sharing_display {
            self.deliver(
                Target::Updates,
                Kind::Message,
                "Aktualizace BitWave",
                "Aktualizace BitWave".into(),
                body.into(),
            );
        }
    }
    pub(super) fn friend_request_notice(&mut self, peer: Profile) {
        if self.prefs.visuals && !self.private && !self.quiet {
            let title = "Nová žádost o přátelství";
            self.deliver(
                Target::Social(Request(peer)),
                Kind::Message,
                title,
                title.into(),
                "Žádost najdeš v Přátelích.".into(),
            );
        }
    }
    pub(super) fn direct_notice(&mut self, peer: Profile, call: bool) {
        if self.private || self.quiet {
            return;
        }
        let title = if call {
            self.direct_ring();
            "Příchozí hovor"
        } else {
            self.direct_cue(Cue::Message);
            "Nová soukromá zpráva"
        };
        if self.prefs.visuals {
            self.deliver(
                Target::Social(if call { DirectCall(peer) } else { Direct(peer) }),
                if call { Kind::Call } else { Kind::Message },
                title,
                title.into(),
                if call {
                    "Otevři BitWave pro přijetí nebo odmítnutí hovoru."
                } else {
                    "Otevři soukromé zprávy."
                }
                .into(),
            );
        }
    }
    fn notify_inner(&mut self, kind: Kind, name: &str, body: &str, mention: bool) {
        if kind == Kind::Message {
            self.unread = self.unread.saturating_add(1);
            if mention {
                self.unread_mentions = self.unread_mentions.saturating_add(1);
            }
        }
        if self.private || self.quiet {
            return;
        }
        let prefs = self.room_prefs();
        use crate::net::history::ambience::Messages;
        if self.room.muted()
            || (kind == Kind::Message
                && match prefs.messages {
                    Messages::All => false,
                    Messages::Mentions => !mention,
                    Messages::None => true,
                })
        {
            return;
        }
        if self.attached && (kind != Kind::Message || !self.reading) {
            self.cue(match kind {
                Kind::Message => Cue::Message,
                Kind::Joined | Kind::Viewer => Cue::Join,
                Kind::Left => Cue::Leave,
                Kind::Call => Cue::Ring(prefs.actions.tone),
            });
        }
        if !prefs.visuals || (!matches!(kind, Kind::Message | Kind::Call) && !prefs.presence) {
            return;
        }
        // Build one redacted payload for both the Windows and egui paths.
        let hide =
            self.sharing_display || (matches!(kind, Kind::Message | Kind::Call) && !prefs.previews);
        let (title, details) = match kind {
            Kind::Call => (
                "Příchozí hovor v místnosti".to_owned(),
                if hide || name.is_empty() {
                    "Otevři místnost pro připojení.".to_owned()
                } else {
                    format!("{} · Otevři místnost pro připojení.", excerpt(name, 32))
                },
            ),
            Kind::Viewer if hide => (
                "Nový příjemce obrazu".into(),
                "Další člen může přijímat sdílenou obrazovku.".into(),
            ),
            Kind::Viewer => ("Nový příjemce obrazu".into(), format!("{name} · {body}")),
            Kind::Joined if hide => (
                "Nový člen místnosti".to_owned(),
                "Někdo se připojil k místnosti.".to_owned(),
            ),
            Kind::Left if hide => (
                "Odchod z místnosti".to_owned(),
                "Někdo opustil místnost.".to_owned(),
            ),
            Kind::Joined => (
                "Nový člen místnosti".to_owned(),
                format!("{name} je v místnosti."),
            ),
            Kind::Left => (
                "Odchod z místnosti".to_owned(),
                format!("{name} opouští místnost."),
            ),
            Kind::Message if hide => (
                if mention && !self.sharing_display {
                    "Nová zmínka"
                } else {
                    "Nová zpráva"
                }
                .to_owned(),
                "Otevři společný chat pro přečtení zprávy.".to_owned(),
            ),
            Kind::Message if mention => (
                format!("{} · Zmínka o tobě", excerpt(name, 17)),
                excerpt(body, 104),
            ),
            Kind::Message => (
                format!("{} · Nová zpráva", excerpt(name, 17)),
                excerpt(body, 104),
            ),
        };
        let title = if let Some(room) = &self.context
            && kind != Kind::Call
            && !hide
        {
            format!("{} · {title}", excerpt(room, 20))
        } else {
            title
        };
        let summary = match kind {
            Kind::Call => "Příchozí hovor v místnosti",
            Kind::Viewer => "Nový příjemce obrazu",
            Kind::Joined => "Nový člen místnosti",
            Kind::Left => "Odchod z místnosti",
            Kind::Message if mention => "Nová zmínka",
            Kind::Message => "Nová zpráva",
        };
        self.deliver(Target::Room(self.tab), kind, summary, title, details);
    }
    fn deliver(
        &mut self,
        target: Target,
        kind: Kind,
        summary: &'static str,
        title: String,
        details: String,
    ) {
        self.record_notice(target, kind, summary);
        if kind == Kind::Call {
            if let Some((previous, _)) = self.ringing
                && previous != target
            {
                self.end_ringing(previous);
            }
            self.ringing = Some((target, Instant::now()));
        } else if self.ringing.is_some() {
            // New messages still count, but never displace a ringing call.
            return;
        }
        if self.attached && !self.focused {
            self.system_notice(target, kind, &title, &details);
        }
        if self.focused {
            self.toast = Some(Toast {
                target,
                kind,
                title,
                text: details,
                since: Instant::now(),
            });
        }
    }
    // Only react to an already permitted, live visual notification. Never
    // retain text or replay a pulse from another room after switching tabs.
    pub(super) fn wave_pulse(&self, tab: u64) -> f32 {
        if self.private || self.quiet || self.sharing_display || !self.focused || self.hidden {
            return 0.;
        }
        let Some(t) = self
            .toast
            .as_ref()
            .filter(|t| t.target == Target::Room(tab))
        else {
            return 0.;
        };
        let (strength, duration) = match t.kind {
            Kind::Message => (1., 0.75),
            Kind::Joined => (0.65, 1.15),
            _ => return 0.,
        };
        let fraction = t.since.elapsed().as_secs_f32() / duration;
        if fraction >= 1. {
            return 0.;
        }
        strength * (std::f32::consts::PI * fraction).sin().powi(2)
    }
    fn overlay(&mut self, ctx: &Context, right_inset: f32) -> bool {
        let Some(t) = &self.toast else { return false };
        let age = t.since.elapsed().as_secs_f32();
        if age >= 3.6 {
            self.toast = None;
            return false;
        }
        ctx.request_repaint_after(Duration::from_secs_f32((3.61 - age).max(0.01)));
        let mut clicked = false;
        let mut dismiss = false;
        Area::new(Id::new("notice"))
            .order(Order::Foreground)
            .movable(false)
            .anchor(Align2::RIGHT_TOP, vec2(-24. - right_inset, 78.))
            .show(ctx, |ui| {
                let color = match t.kind {
                    Kind::Message | Kind::Call => swatch().accent,
                    Kind::Joined | Kind::Viewer => IRIS,
                    Kind::Left => ROSE,
                };
                let body = ui.painter().layout(
                    t.text.clone(),
                    FontId::proportional(14.),
                    swatch().text,
                    252.,
                );
                let (r, _) =
                    ui.allocate_exact_size(vec2(334., body.size().y + 47.), Sense::hover());
                let p = ui.painter();
                p.rect_filled(
                    r.translate(vec2(0., 4.)).expand(2.),
                    radius(14),
                    Color32::from_black_alpha(65),
                );
                panel(p, r, 13, swatch().card, swatch().border);
                let at = r.min + vec2(23., 23.);
                p.circle_filled(at, 14., color.gamma_multiply(0.13));
                if t.kind == Kind::Call {
                    icon(p, at, Icon::Phone, color);
                } else if matches!(t.target, Target::Social(Request(_))) {
                    icon(p, at, Icon::Members, color);
                } else if t.kind == Kind::Message {
                    icon(p, at, Icon::Chat, color);
                } else {
                    center(
                        p,
                        at,
                        if t.kind == Kind::Left { "−" } else { "+" },
                        20.,
                        color,
                    );
                }
                text(
                    &p.with_clip_rect(r.shrink2(vec2(36., 0.))),
                    r.left() + 46.,
                    r.top() + 19.,
                    &t.title,
                    14.,
                    color,
                );
                p.galley(r.min + vec2(46., 31.), body, swatch().text);
                center(p, r.right_top() + vec2(-18., 19.), "×", 18., swatch().sub);
                if !self.prefs.reduced_motion && motion::visible(ui, r) {
                    ctx.request_repaint_after(Duration::from_millis(32));
                    let x = r.left() + 14.;
                    p.hline(
                        x..=x + (r.width() - 28.) * (1. - age / 3.6),
                        r.bottom() - 2.,
                        Stroke::new(1.6_f32, color),
                    );
                }
                let mut hit = r;
                hit.max.x -= 34.;
                clicked = ui
                    .interact(hit, ui.id().with(("open", t.since)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked();
                dismiss = ui
                    .interact(
                        rect(hit.right(), r.top(), 34., 36.),
                        ui.id().with(("close", t.since)),
                        Sense::click(),
                    )
                    .on_hover_text("Zavřít")
                    .clicked();
            });
        let jump = clicked && matches!(t.kind, Kind::Message | Kind::Call);
        if clicked || dismiss {
            self.toast = None;
        }
        jump
    }
}
impl BitWave {
    // Apply the original destination after the desktop has loaded the contact book.
    pub(super) fn poll_social_notice(&mut self) {
        // The source picker belongs to the room. Keep it reachable until closed.
        if self.confirm {
            return;
        }
        let Some(target) = self.alerts.social_jump.take() else {
            return;
        };
        if self.alerts.private || self.media_locked() || self.endpoint.updating() {
            return;
        }
        if self.preferences.tab.is_some() {
            self.guard_settings(settings_nav::Destination::Close);
            if self.preferences.tab.is_some() {
                return;
            }
        }
        self.downloads_open = false;
        match target {
            Direct(peer) => self.quick_message(peer),
            DirectCall(peer) => self.open_call_contact(peer),
            Request(peer) => self.open_friend_request(peer),
        }
    }
    pub(super) fn attach_window(&mut self, cc: &eframe::CreationContext<'_>) {
        self.alerts.attached = false;
        if let Ok(handle) = cc.window_handle()
            && let RawWindowHandle::Win32(win) = handle.as_raw()
        {
            use windows_sys::Win32::Graphics::Dwm::{
                DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
            };
            let dark = 1_i32;
            // The HWND belongs to the live viewport. DWM copies this BOOL
            // during the call. Keep the system caption if unsupported.
            unsafe {
                DwmSetWindowAttribute(
                    win.hwnd.get() as _,
                    DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                    std::ptr::from_ref(&dark).cast(),
                    std::mem::size_of_val(&dark) as u32,
                );
            }
            self.alerts.attached = unsafe { wr_install(win.hwnd.get()) != 0 };
        }
    }
    pub(super) fn restore_window(&mut self, cc: &eframe::CreationContext<'_>) {
        self.attach_window(cc);
        self.alerts.tools = None;
        // The new native tray starts with its own defaults. Seed it before
        // read_state can mistake those defaults for user preference changes.
        self.alerts.mirror();
        if self.alerts.attached {
            self.alerts.read_state(&cc.egui_ctx);
        } else {
            // Without a shell icon we must keep the window accessible.
            self.alerts.hidden = false;
        }
    }
    pub fn attach_desktop(&mut self, cc: &eframe::CreationContext<'_>, options: bool) {
        self.attach_window(cc);
        self.alerts.load_prefs();
        self.load_media_preferences();
        if options {
            self.open_tab(Tab::Notifications);
        }
        if let Some(error) = &self.alerts.save_error {
            self.error = error.clone();
        }
        if !self.alerts.attached {
            self.error = "Ikona v oznamovací oblasti není dostupná. Křížek aplikaci ukončí.".into();
        }
    }
    pub(super) fn begin_desktop(&mut self, ctx: &Context) {
        let was_jump = self.alerts.jump;
        self.alerts.read_state(ctx);
        if self.alerts.private {
            self.alerts.requested = false;
            self.alerts.jump = false;
            return;
        }
        if self.alerts.jump && !was_jump {
            self.desktop_notice_click();
        }
        if std::mem::take(&mut self.alerts.requested) {
            self.guard_settings(settings_nav::Destination::Page(Tab::Notifications, 0, ""));
        }
        if self.alerts.hidden {
            self.view.fullscreen = false;
            self.view.hdr = None;
            if self.confirm {
                self.close_picker();
            }
        }
        if self.alerts.jump {
            self.leave_people();
            self.view.fullscreen = false;
            self.expanded = false;
        }
    }
    pub(super) fn notices(&mut self, ctx: &Context) {
        self.sync_desktop_alerts(ctx);
        self.sync_thumbnail();
        self.prune_notices();
        if self.alerts.center_open {
            self.alerts.toast = None;
            self.notice_center(ctx);
            return;
        }
        if self.preferences.tab.is_some() || self.alerts.quiet {
            self.alerts.toast = None;
        }
        let target = self.alerts.toast.as_ref().map(|t| (t.target, t.kind));
        let right_inset = if self.in_room() && !self.social.open && !self.view.fullscreen {
            self.room_layout(ctx.content_rect())
                .members
                .map_or(0., |r| r.width())
        } else {
            0.
        };
        if self.alerts.overlay(ctx, right_inset)
            && let Some((target, kind)) = target
        {
            self.alerts.read_latest(target, kind);
            self.follow_notice(target);
            ctx.request_repaint();
        }
    }
    pub(super) fn notify_chat(&mut self, name: &str, body: &str) {
        self.notify_post(name, body, false);
    }
    pub(super) fn notify_post(&mut self, name: &str, body: &str, reply: bool) {
        let mention = reply
            || body.contains('@') && mentions::Roster::new(&self.room, self.me).mentions_me(body);
        self.alerts.notify_inner(Kind::Message, name, body, mention);
    }
    pub(super) fn incoming_chat(&mut self, id: Peer, name: String, body: String) {
        if self.me != Some(id) {
            self.notify_chat(&name, &body);
        }
        self.add(Some((id, name)), body);
    }
}
#[test]
fn message_excerpt_is_one_short_line() {
    assert_eq!(excerpt("   text\n  v  chatu ", 30), "text v chatu");
    assert_eq!(excerpt("Příliš", 3), "Pří…");
}

#[test]
fn only_other_people_generate_chat_alerts() {
    let mut app = BitWave {
        me: Some(1),
        ..Default::default()
    };
    app.incoming_chat(1, "Eva".into(), "moje".into());
    assert_eq!(app.alerts.unread, 0);
    app.incoming_chat(2, "Jan".into(), "první".into());
    app.incoming_chat(2, "Jan".into(), "druhá".into());
    assert_eq!(app.alerts.unread, 2);
    assert!(app.alerts.toast.is_none());
    app.alerts.clear();
    app.alerts.focused = true;
    app.alerts.prefs.previews = true;
    app.incoming_chat(2, "Jan".into(), "třetí".into());
    assert_eq!(app.alerts.toast.as_ref().unwrap().text, "třetí");
    app.reset(String::new());
    assert!(app.alerts.toast.is_none() && app.alerts.unread == 0);
}
#[test]
fn presence_alerts_track_changes_only() {
    let mut app = BitWave {
        me: Some(1),
        join: true,
        ..Default::default()
    };
    app.alerts.focused = true;
    let mut room = Room::default();
    room.join(1, "Eva".into()).unwrap();
    app.state(room.clone());
    room.join(2, "Jan".into()).unwrap();
    app.state(room.clone());
    assert!(app.alerts.toast.is_none());
    room.join(3, "Klára".into()).unwrap();
    app.state(room.clone());
    assert!(app.alerts.toast.take().unwrap().kind == Kind::Joined);
    room.members.get_mut(&3).unwrap().mic = true;
    app.state(room.clone());
    assert!(app.alerts.toast.is_none());
    room.leave(3);
    app.state(room);
    assert!(app.alerts.toast.take().unwrap().kind == Kind::Left);
    assert_eq!(app.alerts.unread, 0);
}

pub(crate) fn launch(tray: bool, reconnect: bool) -> Option<bool> {
    settings::migrate_startup();
    let mut alerts = Alerts::default();
    if tray {
        alerts.load_prefs();
    }
    loop {
        // With no rooms to restore, a logon launch can wait in the Win32
        // message loop without creating a renderer or audio device.
        let state = unsafe {
            wr_wait(
                if tray && reconnect { 2 } else { tray.into() },
                alerts.prefs.visuals.into(),
                alerts.prefs.presence_sound.into(),
            )
        };
        match state {
            0 => return None,
            1 => return Some(false),
            2 => return Some(true),
            flags => {
                alerts.prefs.visuals = flags & 8 == 0;
                alerts.prefs.presence_sound = flags & 16 == 0;
                alerts.save_prefs();
            }
        }
    }
}

#[test]
fn mentions_and_direct_alerts_honor_redaction_and_do_not_disturb() {
    let mut app = BitWave {
        me: Some(1),
        ..Default::default()
    };
    app.room.join(1, "Žaneta".into()).unwrap();
    app.alerts.focused = true;
    app.alerts.context = Some("Práce".into());
    app.alerts.prefs.previews = true;
    app.incoming_chat(2, "Pavel".into(), "Ahoj @Žaneta!".into());
    let toast = app.alerts.toast.take().unwrap();
    assert!(toast.title.contains("Zmínka o tobě"));
    app.alerts.prefs.previews = false;
    app.incoming_chat(2, "Pavel".into(), "@everyone tajné".into());
    let toast = app.alerts.toast.take().unwrap();
    assert_eq!(toast.title, "Nová zmínka");
    assert!(!toast.text.contains("tajné"));
    app.alerts.direct_notice([2; 32], false);
    let toast = app.alerts.toast.take().unwrap();
    assert_eq!(toast.target, Target::Social(Direct([2; 32])));
    assert_eq!(toast.title, "Nová soukromá zpráva");
    app.alerts.quiet = true;
    app.incoming_chat(2, "Pavel".into(), "@Žaneta".into());
    app.alerts.notify(Kind::Joined, "Pavel", "");
    app.alerts.notify(Kind::Left, "Pavel", "");
    app.alerts.direct_notice([2; 32], true);
    app.alerts.direct_notice([2; 32], false);
    assert!(app.alerts.toast.is_none());
    assert_eq!(app.alerts.unread, 3);
}

#[test]
fn private_preview_and_quiet_mode_preserve_unread() {
    let mut a = Alerts {
        focused: true,
        ..Default::default()
    };
    a.prefs.previews = false;
    a.notify(Kind::Message, "Pavel", "soukromá zpráva");
    let toast = a.toast.take().unwrap();
    assert_eq!(toast.title, "Nová zpráva");
    assert!(!toast.text.contains("soukromá"));
    a.prefs.presence = false;
    a.notify(Kind::Joined, "Jan", "");
    assert!(a.toast.is_none());
    a.prefs.visuals = false;
    a.notify(Kind::Message, "Jan", "další");
    assert!(a.toast.is_none());
    assert_eq!(a.unread, 2);
    let next = a.reset();
    assert_eq!(next.unread, 0);
    assert!(!next.prefs.visuals && !next.prefs.previews);
}

#[test]
fn monitor_sharing_hides_all_rooms_and_restores_explicit_previews() {
    let mut alerts = Alerts {
        focused: true,
        context: Some("Kancelář".into()),
        tab: 7,
        ..Default::default()
    };
    alerts.prefs.previews = true;
    alerts.notify(Kind::Message, "Pavel", "Před sdílením");
    assert_eq!(alerts.toast.as_ref().unwrap().text, "Před sdílením");
    alerts.set_display_sharing(true);
    assert!(alerts.toast.is_none());
    for kind in [Kind::Message, Kind::Joined, Kind::Left, Kind::Viewer] {
        alerts.notify(kind, "Pavel", "Obsah zprávy");
        alerts.set_display_sharing(true);
        let toast = alerts.toast.take().unwrap();
        assert_eq!(toast.target, Target::Room(7));
        let content = format!("{} {}", toast.title, toast.text);
        for value in ["Kancelář", "Pavel", "Obsah zprávy"] {
            assert!(!content.contains(value));
        }
    }
    assert_eq!(alerts.unread, 2);
    alerts.set_display_sharing(false);
    alerts.notify(Kind::Message, "Pavel", "Po sdílení");
    let toast = alerts.toast.take().unwrap();
    assert!(toast.title.contains("Kancelář") && toast.title.contains("Pavel"));
    assert_eq!(toast.text, "Po sdílení");
}

#[test]
fn locked_notifications_keep_counts_private_and_viewer_join_is_announced_once() {
    let mut a = BitWave {
        me: Some(1),
        ..Default::default()
    };
    a.alerts.focused = true;
    let mut room = Room::default();
    room.join(1, "Eva".into()).unwrap();
    room.sharing = Some(1);
    a.room = room.clone();
    room.join(2, "Jan".into()).unwrap();
    let member = room.members.get_mut(&2).unwrap();
    member.av1 = true;
    member.profile = Some([3; 32]);
    a.state(room.clone());
    let toast = a.alerts.toast.take().unwrap();
    assert!(toast.kind == Kind::Viewer && toast.text.contains("Jan"));
    a.state(room);
    assert!(a.alerts.toast.is_none());
    a.alerts.protect_notices(true);
    a.alerts.notify(Kind::Message, "Pavel", "test");
    a.alerts.notify(Kind::Viewer, "Jan", "test");
    assert!(a.alerts.toast.is_none());
    assert_eq!(a.alerts.unread, 1);
}

#[test]
fn muted_and_mentions_only_rooms_keep_unread_without_silencing_friends() {
    use crate::net::history::ambience::Messages;
    let mut a = Alerts {
        focused: true,
        ..Default::default()
    };
    a.room.messages = Some(Messages::Mentions);
    a.room.previews = Some(true);
    a.notify(Kind::Message, "Eva", "text");
    assert!(a.toast.is_none());
    a.notify_inner(Kind::Message, "Eva", "odpověď", true);
    assert_eq!(a.toast.take().unwrap().text, "odpověď");
    a.room.muted_until = u64::MAX;
    a.notify_inner(Kind::Message, "Eva", "zmínka", true);
    assert!(a.toast.is_none());
    assert_eq!(a.unread, 3);
    a.direct_notice([3; 32], false);
    assert_eq!(
        a.toast.take().unwrap().target,
        Target::Social(Direct([3; 32]))
    );
    a.room.muted_until = 1;
    a.set_display_sharing(true);
    a.notify_inner(Kind::Message, "Eva", "citlivá zpráva", true);
    assert!(!a.toast.unwrap().text.contains("citlivá"));
}

#[test]
fn wave_pulses_only_for_recent_allowed_events_in_the_visible_room() {
    let mut alerts = Alerts {
        focused: true,
        tab: 3,
        ..Default::default()
    };
    for kind in [Kind::Message, Kind::Joined, Kind::Left, Kind::Viewer] {
        alerts.notify(kind, "Eva", "test");
        alerts.toast.as_mut().unwrap().since = Instant::now() - Duration::from_millis(310);
        assert_eq!(
            alerts.wave_pulse(3) > 0.,
            matches!(kind, Kind::Message | Kind::Joined)
        );
        assert_eq!(alerts.wave_pulse(4), 0.);
        alerts.quiet = true;
        assert_eq!(alerts.wave_pulse(3), 0.);
        alerts.quiet = false;
        alerts.toast.as_mut().unwrap().since = Instant::now() - Duration::from_secs(2);
        assert_eq!(alerts.wave_pulse(3), 0.);
        alerts.toast = None;
    }
    alerts.room.muted_until = u64::MAX;
    alerts.notify(Kind::Message, "Eva", "test");
    assert_eq!(alerts.wave_pulse(3), 0.);
}
