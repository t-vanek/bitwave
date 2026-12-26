//! Render the real modal at the minimum desktop size. No app polling, sessions
//! or live profiles: Book::save validates in memory under cfg(test).
use super::*;
use eframe::egui::Event as E;

const ANNA: Profile = [1; 32];
const BOB: Profile = [2; 32];

struct Desktop {
    ctx: Context,
    app: BitWave,
}

impl Desktop {
    fn new(me: Peer) -> Self {
        let mut app = BitWave {
            me: Some(me),
            ..Default::default()
        };
        for (id, name, profile) in [(1, "Anna", ANNA), (2, "Bob", BOB)] {
            app.room.join(id, name.into()).unwrap();
            app.room.members.get_mut(&id).unwrap().profile = Some(profile);
        }
        app.refresh_contacts();
        Self {
            ctx: Context::default(),
            app,
        }
    }

    fn frame(&mut self, events: Vec<E>) -> FullOutput {
        let input = RawInput {
            screen_rect: Some(rect(0., 0., 860., 590.)),
            events,
            ..Default::default()
        };
        self.ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                self.app.social_button(ui, rect(260., 23., 116., 34.));
            });
            self.app.social_ui(ctx);
        })
    }

    #[track_caller]
    fn label(&mut self, label: &str) -> Pos2 {
        // Areas and popup menus measure themselves before becoming interactive.
        self.frame(vec![]);
        for clipped in self.frame(vec![]).shapes {
            if let Shape::Text(text) = clipped.shape
                && text.galley.text() == label
            {
                let bounds = Rect::from_min_size(text.pos, text.galley.size());
                let visible = clipped.clip_rect.intersect(self.ctx.content_rect());
                assert!(
                    visible.expand(1.).contains_rect(bounds),
                    "{label} is clipped at 860×590: {bounds:?} in {visible:?}"
                );
                return bounds.center();
            }
        }
        panic!("Missing control {label} at 860×590");
    }

    #[track_caller]
    fn click(&mut self, label: &str) {
        let pos = self.label(label);
        self.frame(vec![E::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![
                E::PointerMoved(pos),
                E::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
    }
}

#[test]
fn minimum_window_edits_status_and_changes_do_not_disturb() {
    let mut desktop = Desktop::new(1);
    desktop.click("Přátelé");
    assert!(desktop.app.social.open);
    desktop.click("Moje zpráva pro přátele");
    desktop.frame(vec![E::Text("Na schůzce".into())]);
    desktop.click("Uložit");
    assert_eq!(desktop.app.social.book.note, "Na schůzce");
    desktop.click("Online");
    desktop.label("Pryč");
    desktop.label("Neviditelný");
    desktop.click("Nerušit");
    assert_eq!(desktop.app.social.book.status, Presence::Busy);
    assert!(desktop.app.alerts.quiet);
    desktop.click("Nerušit");
    desktop.click("Neviditelný");
    assert!(!desktop.app.alerts.quiet);
    assert_eq!(
        desktop.app.social.presence(),
        Signal::Presence(Presence::Invisible, String::new())
    );
    desktop.click("Zavřít");
    assert!(!desktop.app.social.open);
}

#[test]
fn minimum_window_sends_and_accepts_a_friend_request() {
    let mut anna = Desktop::new(1);
    let mut bob = Desktop::new(2);
    anna.click("Přátelé");
    anna.click("Poslat žádost");
    anna.label("Znovu poslat");
    anna.label("Zrušit žádost");
    let request = &anna.app.social.book.people[&BOB];
    assert!(request.relation == Relation::Sent);
    let token = request.secret;

    bob.app.room_signal(ANNA, Signal::Offer(token));
    bob.click("Přátelé · 1");
    bob.label("Odmítnout");
    bob.click("Přijmout");
    let accepted = &bob.app.social.book.people[&ANNA];
    assert!(accepted.relation == Relation::Friend);
    assert_eq!(accepted.secret, token);
    assert_eq!(bob.app.social.count(), 0);

    anna.app.room_signal(BOB, Signal::Accept(accepted.secret));
    assert!(anna.app.social.book.people[&BOB].relation == Relation::Friend);
    for desktop in [&mut anna, &mut bob] {
        desktop.click("Zavřít");
        assert!(!desktop.app.social.open);
        assert!(desktop.app.social.links.is_empty());
    }
}

#[test]
fn private_composer_sends_only_to_the_pair_while_offline() {
    let owner = identity::test_profile();
    let mut desktop = Desktop::new(1);
    let app = &mut desktop.app;
    app.alerts.private = true;
    app.room.members.get_mut(&1).unwrap().profile = Some(owner);
    app.social.book.owner = Some(owner);
    app.social.loaded = true;
    app.social.book.people.insert(
        BOB,
        Contact {
            name: "Bob".into(),
            secret: rand::random(),
            relation: Relation::Friend,
        },
    );
    app.ensure_links();
    app.draft = "Veřejný koncept".into();
    desktop.click("Přátelé");
    desktop.click("Soukromá zpráva…");
    desktop.frame(vec![E::Text("Jen pro Boba".into())]);
    assert_eq!(desktop.app.social.links[&BOB].draft, "Jen pro Boba");
    desktop.frame(vec![E::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        desktop.app.poll_social(&desktop.ctx);
        let chat = &desktop.app.social.links[&BOB];
        assert!(chat.failure.is_none(), "{}", chat.problem);
        if let Some(first) = chat.messages.front() {
            assert_eq!(first.body, "Jen pro Boba");
            assert!(first.mine && !chat.connected && chat.draft.is_empty());
            break;
        }
        assert!(Instant::now() < end, "{}", chat.problem);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(desktop.app.chat.is_empty());
    assert_eq!(desktop.app.draft, "Veřejný koncept");
}
