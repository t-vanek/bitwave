//! Win32 session events run on the window thread. Each Hello operation has
//! its own channel so that dropping a pending request also discards its result.
use std::sync::mpsc::{self, Receiver};

unsafe extern "C" {
    fn wr_endpoint_poll(idle: *mut u32) -> u32;
    fn wr_endpoint_lock(locked: i32);
    fn wr_endpoint_idle_limit(seconds: u32, on_hide: i32);
    fn wr_endpoint_hotkey(enabled: i32);
    fn wr_capture_indicator(mic: i32, sharing: i32);
    fn wr_hello_owner() -> isize;
    fn wr_hello_task(owner: isize, prompt: *const u16) -> i32;
    fn wr_hello_wake(owner: isize);
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Status {
    pub lock_requested: bool,
    pub emergency: bool,
    pub session_blocked: bool,
    pub hotkey: bool,
    pub session_watch: bool,
    pub idle_seconds: Option<u32>,
}

pub(super) fn poll() -> Status {
    let mut idle = u32::MAX;
    // SAFETY: the bridge only writes to this local variable during the call.
    let flags = unsafe { wr_endpoint_poll(&mut idle) };
    Status {
        lock_requested: flags & 1 != 0,
        emergency: flags & 2 != 0,
        session_blocked: flags & 4 != 0,
        hotkey: flags & 8 != 0,
        session_watch: flags & 16 != 0,
        idle_seconds: (idle != u32::MAX).then_some(idle),
    }
}

pub(super) fn set_locked(locked: bool) {
    unsafe { wr_endpoint_lock(locked.into()) }
}

pub(super) fn set_idle_limit(seconds: u32, on_hide: bool) {
    unsafe { wr_endpoint_idle_limit(seconds, on_hide.into()) }
}

pub(super) fn enable_hotkey(on: bool) {
    unsafe { wr_endpoint_hotkey(on.into()) }
}

pub(super) fn capture_indicator(mic: bool, sharing: bool) {
    unsafe { wr_capture_indicator(mic.into(), sharing.into()) }
}

type Reply = Result<(), &'static str>;

const NO_DEVICE: &str = "Windows Hello není na tomto počítači dostupné.";
const NOT_CONFIGURED: &str = "Nastav Windows Hello v nastavení přihlášení Windows.";
const DISABLED: &str = "Zásady Windows nepovolují Windows Hello.";

// A busy verifier, a cancellation, a timeout and an unknown system error
// must never count as a device with no Hello enrollment.
pub(super) fn unavailable(reason: &str) -> bool {
    matches!(reason, NO_DEVICE | NOT_CONFIGURED | DISABLED)
}

pub(super) fn owner() -> isize {
    // SAFETY: Read the HWND on the window thread only. CNG revalidates it.
    unsafe { wr_hello_owner() }
}
pub(super) fn check_hello() -> Receiver<Reply> {
    request(None)
}

pub(super) fn verify(prompt: &str) -> Receiver<Reply> {
    request(Some(prompt))
}

fn request(prompt: Option<&str>) -> Receiver<Reply> {
    let (send, receive) = mpsc::channel();
    let owner = owner();
    if owner == 0 || prompt.is_some_and(|s| s.trim().is_empty() || s.contains('\0')) {
        let _ = send.send(Err("Ověření vyžaduje otevřené okno BitWave."));
        return receive;
    }
    let text = prompt.map(|s| s.encode_utf16().chain([0]).collect::<Vec<_>>());
    let worker = send.clone();
    if std::thread::Builder::new()
        .name("Windows Hello".into())
        .spawn(move || {
            // SAFETY: the worker owns the terminated string through the whole
            // WinRT call. HWND is validated in native code before each use.
            let result = unsafe {
                wr_hello_task(
                    owner,
                    text.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                )
            };
            if worker.send(hello_result(result)).is_ok() {
                unsafe { wr_hello_wake(owner) };
            }
        })
        .is_err()
    {
        let _ = send.send(Err("Nepodařilo se spustit ověření Windows Hello."));
    }
    receive
}

fn hello_result(code: i32) -> Reply {
    Err(match code {
        1 => return Ok(()),
        2 => NO_DEVICE,
        3 => NOT_CONFIGURED,
        4 => DISABLED,
        5 => "Windows Hello je zaneprázdněné. Zkus to znovu.",
        6 => "Windows Hello vyčerpalo počet pokusů. Zkus to později.",
        7 => "Ověření bylo zrušeno.",
        8 => "Čas pro ověření vypršel.",
        _ => "Windows Hello nemohlo ověření dokončit.",
    })
}

#[test]
fn hello_requires_explicit_success() {
    assert!(hello_result(1).is_ok());
    for code in [-1, 0, 2, 3, 4, 5, 6, 7, 8, 9, i32::MAX] {
        let reason = hello_result(code).unwrap_err();
        assert_eq!(unavailable(reason), (2..=4).contains(&code));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{ptr, time::Duration};
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, PBT_APMSUSPEND, SendMessageW, WM_POWERBROADCAST,
            WM_WTSSESSION_CHANGE, WS_EX_TOOLWINDOW, WS_POPUP, WTS_SESSION_LOCK,
        },
    };

    unsafe extern "C" {
        fn wr_watch_endpoint(window: isize) -> i32;
        fn bw_exposed(left: i32, top: i32, right: i32, bottom: i32) -> i32;
        fn wr_media_blocked() -> i32;
    }

    struct Hidden(HWND);
    impl Drop for Hidden {
        fn drop(&mut self) {
            unsafe { DestroyWindow(self.0) };
        }
    }

    #[test]
    #[ignore = "isolated Win32 window, read-only Hello availability, no authentication prompt"]
    fn hidden_window_endpoint_events() {
        use std::{os::windows::process::CommandExt, process::Command};

        // WM_NCDESTROY deliberately closes the process-wide media gate. Give
        // the synthetic endpoint its own lifetime, even when libtest runs
        // audio, video or call tests concurrently in the parent process.
        const CHILD: &str = "BITWAVE_TEST_ENDPOINT_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let before = crate::net::media_blocked();
            let name = concat!(module_path!(), "::hidden_window_endpoint_events")
                .split_once("::")
                .unwrap()
                .1;
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", name, "--nocapture"])
                .env(CHILD, "1")
                .creation_flags(0x0800_0000)
                .output()
                .unwrap();
            let log = String::from_utf8_lossy(&child.stdout);
            assert!(
                child.status.success() && log.contains("1 passed;"),
                "Endpoint test process exited with {}\n{log}\n{}",
                child.status,
                String::from_utf8_lossy(&child.stderr)
            );
            assert_eq!(crate::net::media_blocked(), before);
            return;
        }
        // This window has neither a tray icon nor a registered shortcut. Only
        // the test window receives the simulated suspend and session messages.
        let w = Hidden(unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                windows_sys::w!("Static"),
                ptr::null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        });
        assert!(!w.0.is_null());
        assert_eq!(unsafe { wr_watch_endpoint(w.0 as isize) }, 1);
        assert_eq!(unsafe { bw_exposed(0, 0, 1, 1) }, 0);
        let initial = poll();
        assert!(initial.session_watch && initial.idle_seconds.is_some());
        assert!(!initial.hotkey && !initial.emergency);
        let result = check_hello().recv_timeout(Duration::from_secs(20)).unwrap();
        println!("Hello available: {}", result.is_ok());
        assert!(
            result.is_ok() || (2..=5).any(|n| result == hello_result(n)),
            "{result:?}"
        );
        set_idle_limit(60, true);
        unsafe { SendMessageW(w.0, WM_POWERBROADCAST, PBT_APMSUSPEND as usize, 0) };
        assert_eq!(unsafe { wr_media_blocked() }, 1);
        assert!(poll().lock_requested);
        assert!(!poll().lock_requested);
        set_locked(true);
        assert_eq!(unsafe { wr_media_blocked() }, 1);
        set_locked(false);
        assert_eq!(
            unsafe { wr_media_blocked() },
            i32::from(initial.session_blocked)
        );
        unsafe { SendMessageW(w.0, WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK as usize, 0) };
        let locked = poll();
        assert!(locked.lock_requested && locked.session_blocked);
        set_locked(false);
        assert_eq!(unsafe { wr_media_blocked() }, 1);
        drop(w);
        assert!(!poll().session_watch);
        assert!(crate::net::media_blocked());
    }
}
