//! Taskbar navigation only. Shell arguments never contain room keys or contact data.
use super::*;
use std::{ffi::OsStr, os::windows::ffi::OsStrExt};

unsafe extern "C" {
    fn bw_jump_action(argument: *const u16) -> u32;
    fn bw_jump_identity() -> i32;
    fn bw_publish_jumps(exe: *const u16, supervised: i32, dry_run: i32) -> i32;
    fn bw_take_jump() -> u32;
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

pub(crate) fn action(argument: &OsStr) -> u32 {
    // The parser and the links use the same fixed command table.
    unsafe { bw_jump_action(wide(argument).as_ptr()) }
}

pub(crate) fn register() {
    let launcher = crate::updates::engine_root().map(|root| root.join("BitWave.exe"));
    let supervised = launcher.is_some();
    // Set the launcher's identity before creating the splash or logon window.
    // MSIX supplies its own identity and standalone builds use Explorer's default.
    if supervised && unsafe { bw_jump_identity() } == 0 {
        Category::Startup.warn("Nelze nastavit identitu hlavního panelu.");
        return;
    }
    let Some(exe) = launcher.or_else(|| std::env::current_exe().ok()) else {
        return;
    };
    if std::thread::Builder::new()
        .name("jump-list".into())
        .spawn(move || {
            let path = wide(exe.as_os_str());
            if unsafe { bw_publish_jumps(path.as_ptr(), supervised.into(), 0) } == 0 {
                Category::Startup.warn("Nabídku na hlavním panelu se nepodařilo aktualizovat.");
            }
        })
        .is_err()
    {
        Category::Startup.warn("Nabídku na hlavním panelu se nepodařilo spustit.");
    }
}

impl BitWave {
    pub(super) fn poll_jump_list(&mut self, ctx: &Context) {
        // A restored room may still be connecting on the first frame. Do not
        // change its form or consume a launch request behind the lock screen.
        if self.jump_blocked() {
            return;
        }
        // Only the UI thread reads the single pending navigation command.
        let code = unsafe { bw_take_jump() };
        if code != 0 {
            self.apply_jump(ctx, code);
        }
    }

    fn jump_blocked(&self) -> bool {
        self.media_locked()
            || self.alerts.private
            || self.endpoint.updating()
            || (self.session.is_some() && !self.in_room())
    }

    fn apply_jump(&mut self, ctx: &Context, code: u32) {
        // Treat window messages as untrusted. They can open a page but cannot
        // accept a call, join a room, change settings or dismiss a confirmation.
        if !(1..=5).contains(&code)
            || self.jump_blocked()
            || self.find.offline.is_some()
            || ctx.memory(|m| m.top_modal_layer().is_some()) && self.preferences.tab.is_none()
        {
            return;
        }
        if self.preferences.tab.is_some() {
            if code == 5 {
                self.guard_settings(settings_nav::Destination::Page(Tab::Voice, 0, ""));
                return;
            }
            self.guard_settings(settings_nav::Destination::Close);
        }
        if self.room_dialog_open() {
            return;
        }
        self.view.fullscreen = false;
        self.expanded = false;
        match code {
            1 | 2 => self.jump_room_form(code == 2),
            3 => self.open_people(),
            4 => self.open_quick(),
            5 => self.guard_settings(settings_nav::Destination::Page(Tab::Voice, 0, "")),
            _ => unreachable!(),
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jump_list_builds_shell_links_without_publishing() {
        let exe = std::env::current_exe().unwrap();
        let path = wide(exe.as_os_str());
        assert_eq!(unsafe { bw_publish_jumps(path.as_ptr(), 0, 1) }, 5);
        for (i, flag) in [
            "--jump-invite",
            "--jump-create",
            "--jump-people",
            "--jump-search",
            "--jump-audio",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(action(OsStr::new(flag)), i as u32 + 1);
        }
        for other in ["--tray", "--jump", "--jump-invite secret", "--jump-mic", ""] {
            assert_eq!(action(OsStr::new(other)), 0);
        }
    }

    #[test]
    fn jump_list_navigates_without_joining_or_submitting_drafts() {
        let ctx = Context::default();
        let mut app = BitWave::default();
        app.apply_jump(&ctx, 2);
        app.find.title = "Rozpracovaná místnost".into();
        app.apply_jump(&ctx, 1);
        assert!(app.join && !app.find.active);
        app.invite = "Rozepsaná pozvánka".into();
        app.apply_jump(&ctx, 3);
        assert!(app.social.open);
        app.apply_jump(&ctx, 2);
        assert!(!app.join && !app.social.open);
        assert_eq!(app.find.title, "Rozpracovaná místnost");
        app.apply_jump(&ctx, 1);
        assert_eq!(app.invite, "Rozepsaná pozvánka");
        assert!(app.session.is_none());
        app.apply_jump(&ctx, 4);
        assert!(app.quick.open);
    }

    #[test]
    fn jump_list_respects_privacy_modals_and_settings_guards() {
        let ctx = Context::default();
        let mut app = BitWave::default();
        app.alerts.private = true;
        app.apply_jump(&ctx, 3);
        assert!(!app.social.open);
        app.alerts.private = false;
        app.confirm = true;
        app.apply_jump(&ctx, 1);
        assert!(app.confirm && !app.join);
        app.confirm = false;
        app.preferences.tab = Some(Tab::Sharing);
        app.preferences.nav.confirm_quality = true;
        app.draft_quality.height = app.quality.height + 1;
        app.apply_jump(&ctx, 5);
        assert_eq!(app.preferences.tab, Some(Tab::Sharing));
        assert_eq!(
            app.preferences.nav.pending,
            Some(settings_nav::Destination::Page(Tab::Voice, 0, ""))
        );
        app.apply_jump(&ctx, u32::MAX);
        assert_eq!(app.preferences.tab, Some(Tab::Sharing));
    }

    #[test]
    fn jump_list_keeps_live_room_and_chat_draft() {
        let ctx = Context::default();
        let mut app = BitWave {
            session: Some(Session::start("Alice".into(), None)),
            ..Default::default()
        };
        let end = Instant::now() + Duration::from_secs(14);
        while !app.in_room() {
            assert!(Instant::now() < end, "{}", app.error);
            app.poll(&ctx);
            std::thread::sleep(Duration::from_millis(12));
        }
        let original = app.tab_id;
        app.draft = "Rozepsaná zpráva".into();
        app.apply_jump(&ctx, 1);
        assert!(app.join && app.session.is_none());
        assert!(app.hub.parked().any(|r| r.id == original));
        app.activate(original);
        assert!(app.in_room());
        assert_eq!(app.draft, "Rozepsaná zpráva");
    }
}
