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
        let pos = if label == "Zavřít" {
            pos2(803., 52.)
        } else {
            self.label(label)
        };
        self.click_at(pos);
    }

    fn click_at(&mut self, pos: Pos2) {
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

impl BitWave {
    pub(in crate::app) fn direct_fixture() -> Self {
        use crate::net::{
            archive::{Details, Post},
            receipts::{Event, Receipt, Revision},
        };
        use chrono::TimeZone;
        let mut app = private_desktop().app;
        app.social.open = true;
        app.social.conversations = true;
        app.social.choose(BOB);
        let owner = app.social.book.owner.unwrap();
        let chat = app.social.links.get_mut(&BOB).unwrap();
        chat.connected = true;
        chat.presence = Some((Presence::Online, String::new()));
        for (i, (mine, text)) in [
            (false, "Ahoj, pošleš mi pozvánku?"),
            (true, "Jasně!"),
            (
                true,
                "Stačí přijít večer. Po připojení si spolu projdeme všechny novinky.",
            ),
            (false, "Díky, budu tam."),
            (true, "Těším se."),
        ]
        .into_iter()
        .enumerate()
        {
            let stamp = chrono::Local
                .with_ymd_and_hms(2026, 12, 19, 19, 10 + i as u32, 0)
                .single()
                .unwrap()
                .timestamp_millis() as u64;
            let post = Post {
                details: Details {
                    id: [10 + i as u8; 32],
                    payload: [10 + i as u8; 32],
                    ..Default::default()
                },
                name: if mine { "Anna".into() } else { "Bob".into() },
                key: if mine { owner } else { BOB },
                stamp,
                body: text.into(),
                image: None,
                mine,
                historical: false,
            };
            if mine {
                let revision = Revision::of(&post);
                let peer = (BOB, "Bob".into());
                chat.delivery.event(Event::Dispatch {
                    revision,
                    targets: vec![peer.clone()],
                    queued: true,
                    failed: false,
                });
                if i < 4 {
                    chat.delivery.event(Event::Confirmed(
                        peer,
                        vec![Receipt {
                            revision,
                            read: i == 1,
                            at: None,
                        }],
                    ));
                }
            }
            chat.messages.push_back(post);
        }
        app
    }
}

fn private_desktop() -> Desktop {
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
    desktop
}

#[test]
fn private_drop_uses_only_the_open_chat_and_cannot_consume_a_room_paste() {
    let mut desktop = private_desktop();
    let dir = tempfile::tempdir().unwrap();
    let mut files = vec![];
    for name in ["Dopis.txt", "Výlet.mp4"] {
        let path = dir.path().join(name);
        std::fs::write(&path, name).unwrap();
        files.push(DroppedFile {
            path: Some(path),
            ..Default::default()
        });
    }
    let pos = desktop.label("Soukromá zpráva…");
    let _ = desktop.ctx.run(
        RawInput {
            screen_rect: Some(rect(0., 0., 860., 590.)),
            events: vec![E::PointerMoved(pos)],
            dropped_files: files,
            ..Default::default()
        },
        |ctx| desktop.app.social_ui(ctx),
    );
    desktop.label("Dopis.txt");
    desktop.label("Výlet.mp4");
    assert_eq!(desktop.app.social.links[&BOB].attachment.count(), 2);
    assert!(!desktop.app.media.has_attachment());
    assert_eq!(desktop.app.draft, "Veřejný koncept");
    assert_eq!(desktop.app.social.route_paste(Some(42)), None);
    assert_eq!(desktop.app.social.paste, Some((BOB, 42)));
    desktop.app.social.open = false;
    assert_eq!(desktop.app.social.route_paste(Some(43)), Some(43));
    assert!(desktop.app.social.paste.is_none());
}

#[test]
fn private_batch_pages_and_sends_all_remaining_with_one_caption() {
    let mut desktop = private_desktop();
    let dir = tempfile::tempdir().unwrap();
    let paths = ["A.txt", "B.pdf", "C.mp4"].map(|name| {
        let path = dir.path().join(name);
        std::fs::write(&path, name).unwrap();
        path
    });
    let chat = desktop.app.social.links.get_mut(&BOB).unwrap();
    chat.stage_files(paths.into());
    chat.draft = "Tři přílohy".into();
    desktop.label("A.txt");
    desktop.label("B.pdf");
    desktop.label("1/2");
    desktop.click("›");
    desktop.label("C.mp4");
    desktop.click("‹");
    desktop.label("A.txt");
    desktop.click("Odeslat vše");
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        desktop.app.poll_social(&desktop.ctx);
        let chat = &desktop.app.social.links[&BOB];
        assert!(
            chat.failure.is_none() && chat.problem.is_empty(),
            "{}",
            chat.problem
        );
        if chat
            .messages
            .iter()
            .filter(|m| m.details.file.is_some())
            .count()
            == 3
            && chat.attachment.available()
        {
            assert_eq!(
                chat.messages
                    .iter()
                    .filter(|m| m.body == "Tři přílohy")
                    .count(),
                1
            );
            assert!(chat.draft.is_empty());
            break;
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(desktop.app.draft, "Veřejný koncept");
}

#[test]
fn private_attachment_needs_confirmation_and_keeps_drafts_separate() {
    let mut desktop = private_desktop();
    desktop.label("Soubor");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Rozpočet.pdf");
    std::fs::write(&path, b"example").unwrap();
    let chat = desktop.app.social.links.get_mut(&BOB).unwrap();
    chat.stage_file(path.clone());
    desktop.label("Rozpočet.pdf");
    desktop.label(&crate::files::size(7));
    desktop.label("Platnost");
    desktop.click("24 hodin");
    desktop.click("Do přesunutí");
    desktop.label("Do přesunutí");
    assert!(matches!(
        &desktop.app.social.links[&BOB].attachment,
        attachments::Attachment::Pending { files, .. } if files[0].lifetime.original_only()
    ));
    desktop.label("Odeslat soubor");
    desktop.click("Popisek (nepovinný)…");
    desktop.frame(vec![E::Text("Jen pro Boba".into())]);
    desktop.frame(vec![E::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    let send = desktop.label("Odeslat soubor");
    let file = desktop.label("Rozpočet.pdf");
    desktop.click_at(pos2(send.x + 63., file.y + 4.));
    desktop.label("Soubor");
    let chat = desktop.app.social.links.get_mut(&BOB).unwrap();
    assert!(matches!(chat.attachment, attachments::Attachment::None));
    assert_eq!(chat.draft, "Jen pro Boba\n");
    chat.stage_file(path.clone());
    desktop.label("24 hodin");
    std::fs::write(path, b"changed size").unwrap();
    desktop.click("Odeslat soubor");
    let chat = &desktop.app.social.links[&BOB];
    assert!(chat.problem.contains("Soubor se změnil"));
    assert!(matches!(chat.attachment, attachments::Attachment::None));
    assert_eq!(chat.draft, "Jen pro Boba\n");
    assert_eq!(desktop.app.draft, "Veřejný koncept");
    assert!(desktop.app.chat.is_empty());
}

#[test]
fn private_messages_put_own_text_and_time_right_of_the_centered_date() {
    use crate::net::archive::{Details, Post};
    let mut desktop = private_desktop();
    let owner = desktop.app.social.book.owner.unwrap();
    let chat = desktop.app.social.links.get_mut(&BOB).unwrap();
    for (key, stamp, body) in [(owner, 1, "Odesláno"), (BOB, 60_001, "Přijato")] {
        chat.messages.push_back(Post {
            details: Details {
                id: [stamp as u8; 32],
                ..Default::default()
            },
            key,
            name: "Stejná přezdívka".into(),
            stamp,
            body: body.into(),
            image: None,
            mine: key == owner,
            historical: true,
        });
    }
    let (day, sent) = bubbles::local_time(1);
    let (_, received) = bubbles::local_time(60_001);
    let middle = desktop
        .label(&day.unwrap().format("%d. %m. %Y").to_string())
        .x;
    assert!(desktop.label("Odesláno").x > middle && desktop.label(&sent).x > middle);
    assert!(desktop.label("Přijato").x < middle && desktop.label(&received).x < middle);
}

#[test]
fn private_message_shows_file_without_opening_it() {
    use crate::net::archive::{Details, Post};
    let mut desktop = private_desktop();
    let chat = desktop.app.social.links.get_mut(&BOB).unwrap();
    chat.messages.push_back(Post {
        details: Details {
            id: [9; 32],
            file: Some(Box::new(crate::files::Meta {
                name: "Plán.zip".into(),
                size: 1024,
                token: [1; 32],
                hash: [2; 32],
                root: [3; 32],
                validity: Default::default(),
            })),
            ..Default::default()
        },
        key: BOB,
        name: "Bob".into(),
        stamp: 1,
        body: "Plán na výlet".into(),
        image: None,
        mine: false,
        historical: true,
    });
    desktop.label("Plán na výlet");
    desktop.label("Plán.zip");
    desktop.label(&crate::files::size(1024));
    desktop.label("Uložit jako…");
    assert!(
        !desktop.frame(vec![]).shapes.into_iter().any(|s| {
            matches!(s.shape, Shape::Text(t) if t.galley.text() == "Ukončit sdílení")
        })
    );
    let chat = desktop.app.social.links.get_mut(&BOB).unwrap();
    assert!(matches!(chat.attachment, attachments::Attachment::None));
    chat.messages[0].details.file.as_mut().unwrap().validity = crate::files::Validity::Original;
    let size = crate::files::size(1024);
    desktop.label(&format!("{size} · Do přesunutí"));
    desktop.label("Uložit jako…");
    let chat = desktop.app.social.links.get_mut(&BOB).unwrap();
    chat.messages[0].details.file.as_mut().unwrap().validity = crate::files::Validity::Until(1);
    desktop.label(&format!("{size} · Platnost vypršela"));
    assert!(
        !desktop
            .frame(vec![])
            .shapes
            .into_iter()
            .any(|s| matches!(s.shape, Shape::Text(t) if t.galley.text() == "Uložit jako…"))
    );
    let chat = desktop.app.social.links.get_mut(&BOB).unwrap();
    chat.messages[0].details.deleted = true;
    desktop.label("Zpráva byla smazána");
    assert!(!desktop.frame(vec![]).shapes.into_iter().any(|s| {
        matches!(s.shape, Shape::Text(t) if matches!(t.galley.text(), "Plán.zip" | "Uložit jako…"))
    }));
}

#[test]
fn private_author_can_stop_a_file_offline_without_losing_a_draft() {
    let mut desktop = private_desktop();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Poznámky.txt");
    std::fs::write(&path, b"soukrome").unwrap();
    let chat = desktop.app.social.links.get_mut(&BOB).unwrap();
    chat.stage_file(path.clone());
    chat.draft = "Pro Boba".into();
    desktop.click("Odeslat soubor");
    let wait = |desktop: &mut Desktop, shared| {
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            desktop.app.poll_social(&desktop.ctx);
            let chat = &desktop.app.social.links[&BOB];
            assert!(chat.failure.is_none(), "{}", chat.problem);
            if chat
                .messages
                .front()
                .is_some_and(|m| m.details.file.is_some() == shared)
            {
                return;
            }
            assert!(Instant::now() < end, "{}", chat.problem);
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    wait(&mut desktop, true);
    let chat = desktop.app.social.links.get_mut(&BOB).unwrap();
    let id = chat.messages[0].details.id;
    chat.draft = "Další zpráva".into();
    desktop.click("Ukončit sdílení");
    desktop.label("Ukončit sdílení souboru?");
    desktop.label("Stažené kopie příjemci zůstanou.");
    desktop.click("Zpět");
    assert_eq!(desktop.app.social.stopping, None);
    desktop.click("Ukončit sdílení");
    desktop.label("Poznámky.txt");
    desktop.click("Ano, ukončit");
    wait(&mut desktop, false);
    let chat = &desktop.app.social.links[&BOB];
    assert_eq!(chat.messages.len(), 1);
    assert_eq!(chat.messages[0].details.id, id);
    assert!(!chat.messages[0].details.deleted);
    assert!(chat.messages[0].body.contains("Pro Boba"));
    assert_eq!(chat.draft, "Další zpráva");
    assert_eq!(std::fs::read(path).unwrap(), b"soukrome");
    assert!(desktop.app.chat.is_empty());
}

#[test]
fn private_spelling_keyboard_cannot_submit_or_change_room() {
    let mut desktop = private_desktop();
    desktop.click("Soukromá zpráva…");
    desktop.frame(vec![E::Text("prijdu".into())]);
    let key = |key, modifiers| E::Key {
        key,
        modifiers,
        physical_key: None,
        pressed: true,
        repeat: false,
    };
    desktop.frame(vec![key(Key::Space, Modifiers::CTRL | Modifiers::COMMAND)]);
    for _ in 0..150 {
        desktop.frame(vec![]);
        if Popup::is_any_open(&desktop.ctx) {
            break;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    desktop.label("přijdu");
    desktop.frame(vec![key(Key::Enter, Modifiers::NONE)]);
    let chat = &desktop.app.social.links[&BOB];
    assert_eq!(chat.draft, "přijdu");
    assert!(chat.messages.is_empty());
    assert_eq!(desktop.app.draft, "Veřejný koncept");
}

#[test]
fn private_predictions_are_isolated_and_never_sent_by_tab() {
    let mut desktop = private_desktop();
    desktop.click("Soukromá zpráva…");
    desktop.frame(vec![E::Text("Pošlu ti poz".into())]);
    for _ in 0..250 {
        let out = desktop.frame(vec![]);
        if out
            .shapes
            .iter()
            .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.text()=="pozvánku"))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    desktop.label("pozvánku");
    desktop.frame(vec![E::Key {
        key: Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert_eq!(desktop.app.social.links[&BOB].draft, "Pošlu ti pozvánku");
    assert!(desktop.app.social.links[&BOB].messages.is_empty());
    assert_eq!(desktop.app.draft, "Veřejný koncept");
}

#[test]
fn private_composer_sends_only_to_the_pair_while_offline() {
    let mut desktop = private_desktop();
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
    assert_eq!(desktop.app.social.links[&BOB].draft, "Jen pro Boba\n");
    desktop.frame(vec![
        E::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        },
        E::Paste("\r\nDruhý odstavec".into()),
    ]);
    assert_eq!(
        desktop.app.social.links[&BOB].draft,
        "Jen pro Boba\n\nDruhý odstavec"
    );
    desktop.frame(vec![E::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::CTRL,
    }]);
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        desktop.app.poll_social(&desktop.ctx);
        let chat = &desktop.app.social.links[&BOB];
        assert!(chat.failure.is_none(), "{}", chat.problem);
        if let Some(first) = chat.messages.front() {
            assert_eq!(first.body, "Jen pro Boba\n\nDruhý odstavec");
            assert!(first.mine && !chat.connected && chat.draft.is_empty());
            break;
        }
        assert!(Instant::now() < end, "{}", chat.problem);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(desktop.app.chat.is_empty());
    assert_eq!(desktop.app.draft, "Veřejný koncept");
}
