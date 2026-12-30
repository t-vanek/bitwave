//! Only the synthetic window chosen by the test launcher may be captured.
use super::*;
use crate::{
    network_tests,
    video::{Color, Quality},
};
use windows_capture::window::Window;

impl BitWave {
    pub(crate) fn begin_recovery_fixture(&mut self, pid: u32) -> Session {
        let w = Window::from_name("BitWave controlled media fixture").unwrap();
        assert_eq!(w.process_id().unwrap(), pid);
        self.source = screen::Source {
            title: w.title().unwrap(),
            target: screen::Target::Window(w, pid),
        };
        let host = Session::start("host".into(), None);
        let Output::Invite(code) = host.rx.recv_timeout(Duration::from_secs(8)).unwrap() else {
            panic!("local invite missing");
        };
        let guest = Session::start("guest".into(), Some(code));
        for session in [&host, &guest] {
            network_tests::full(session, 2);
        }
        assert!(host.action(Action::Share(true)));
        let expiry = Instant::now() + Duration::from_secs(8);
        loop {
            let time = expiry.saturating_duration_since(Instant::now());
            if let Output::Report(Event::State(room)) = host.rx.recv_timeout(time).unwrap()
                && room.sharing.is_some()
            {
                self.me = room.sharing;
                self.room = room;
                break;
            }
        }
        self.draft = "bitwave-recovery-test".into();
        self.quality = Quality {
            height: 2160,
            kbps: 45000,
            color: Color::Hdr10,
            ..Default::default()
        };
        self.sharing = Some(Share::start(
            host.tx.clone(),
            self.source.clone(),
            false,
            self.quality,
            host.metrics.clone(),
            None,
        ));
        self.session = Some(host);
        guest
    }

    pub(crate) fn verify_recovery_fixture(&self, guest: &mut Session, restored: bool) {
        let host = self.session.as_ref().unwrap();
        assert_eq!(self.draft, "bitwave-recovery-test");
        assert!(self.me.is_some() && self.me == self.room.sharing);
        assert!(self.source.target.valid());
        assert_eq!(network_tests::stats(host).0, 1);
        assert_eq!(network_tests::stats(guest).0, 1);
        assert!(!crate::net::media_blocked());
        let share = self.sharing.as_ref().expect("presenter did not resume");
        if restored {
            assert!(
                guest.latest.borrow().is_none(),
                "old decoder texture retained"
            );
            guest.video_visible(true);
        }
        guest.metrics.hdr_requested.store(true, Ordering::Release);
        assert_eq!(self.quality.color, Color::Hdr10);
        let expected =
            crate::live_tests::expected_capture_color(self.source.target, self.quality.color);
        let start = Instant::now();
        let mut frames = 0;
        while frames < 12 {
            assert!(
                start.elapsed() < Duration::from_secs(9),
                "only {frames} frames after {:?}",
                start.elapsed()
            );
            if let Ok(error) = share.errors.try_recv() {
                panic!("{error}");
            }
            if guest.latest.has_changed().unwrap()
                && let Some((id, image)) = guest.latest.borrow_and_update().as_ref()
            {
                assert_eq!(self.me, Some(*id));
                assert_eq!(image.color, expected);
                assert_eq!(image.size, [3840, 2160]);
                frames += 1;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        println!(
            "Local room restored={restored}, {frames} fresh 4K {expected:?} frames received in {:?}, same presenter, draft and connection",
            start.elapsed()
        );
    }
}
