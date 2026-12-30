//! Render the inline page at the minimum desktop size. No app polling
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
                if self.app.social.open {
                    self.app.people_page(ui);
                } else {
                    self.app.social_button(ui, rect(260., 23., 210., 34.));
                }
            });
            self.app.notices(ctx);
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
        self.click_at(pos);
    }

    fn back_to_room(&mut self) {
        self.click_at(pos2(89., 29.));
        assert!(!self.app.social.open);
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
fn auto_away_note_edit_preserves_online_but_explicit_away_stays_away() {
    let mut desktop = Desktop::new(1);
    desktop.app.update_auto_away(&desktop.ctx, Some(300));
    desktop.click("Přátelé a zprávy");
    desktop.label("Pryč · auto");
    desktop.click("Moje zpráva pro přátele");
    desktop.frame(vec![E::Text("Pracuji".into())]);
    desktop.click("Uložit");
    assert_eq!(desktop.app.social.book.note, "Pracuji");
    assert_eq!(desktop.app.social.book.status, Presence::Online);
    desktop.click("Pryč · auto");
    desktop.click("Pryč");
    desktop.app.update_auto_away(&desktop.ctx, Some(0));
    assert_eq!(desktop.app.social.book.status, Presence::Away);
    assert!(!desktop.app.social.auto_away);
}

#[test]
fn editing_in_people_preserves_the_timer_until_a_different_status_is_chosen() {
    let mut desktop = Desktop::new(1);
    let until = chrono::Utc::now().timestamp() + 900;
    assert!(desktop.app.start_quiet(Some(until)));
    desktop.click("Přátelé a zprávy");
    desktop.click("Moje zpráva pro přátele");
    desktop.frame(vec![E::Text("Pracuji".into())]);
    desktop.click("Uložit");
    assert_eq!(desktop.app.social.book.quiet_timer.unwrap().until, until);
    desktop.click("Nerušit");
    desktop.click("Pryč");
    assert_eq!(desktop.app.social.book.quiet_timer, None);
    assert_eq!(desktop.app.social.book.status, Presence::Away);
    assert!(!desktop.app.alerts.quiet);
}

#[test]
fn minimum_window_edits_status_and_changes_do_not_disturb() {
    let mut desktop = Desktop::new(1);
    desktop.click("Přátelé a zprávy");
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
    desktop.back_to_room();
}

#[test]
fn minimum_window_sends_and_accepts_a_friend_request() {
    let mut anna = Desktop::new(1);
    let mut bob = Desktop::new(2);
    anna.click("Přátelé a zprávy");
    anna.click("Poslat žádost");
    anna.label("Znovu poslat");
    anna.label("Zrušit žádost");
    let request = &anna.app.social.book.people[&BOB];
    assert!(request.relation == Relation::Sent);
    let token = request.secret;

    bob.app.room_signal(ANNA, Signal::Offer(token));
    bob.click("Přátelé a zprávy");
    bob.label("Odmítnout");
    bob.click("Přijmout");
    let accepted = &bob.app.social.book.people[&ANNA];
    assert!(accepted.relation == Relation::Friend);
    assert_eq!(accepted.secret, token);
    assert_eq!(bob.app.social.count(), 0);

    anna.app.room_signal(BOB, Signal::Accept(accepted.secret));
    assert!(anna.app.social.book.people[&BOB].relation == Relation::Friend);
    for desktop in [&mut anna, &mut bob] {
        desktop.back_to_room();
        assert!(desktop.app.social.links.is_empty());
    }
}

impl BitWave {
    pub(in crate::app) fn active_direct_fixture() -> Self {
        let mut app = Self::direct_fixture();
        app.direct_signal(BOB, Some(Signal::Ring(77)));
        app.social.call.as_mut().unwrap().phase = Phase::Active;
        app.leave_people();
        app
    }

    pub(in crate::app) fn people_fixture() -> Self {
        let mut app = Self::direct_fixture();
        for (id, name, relation) in [
            (3, "Klára", Relation::Friend),
            (4, "Matěj", Relation::Friend),
            (5, "Tereza", Relation::Incoming),
            (6, "Jakub", Relation::Sent),
        ] {
            app.social.book.people.insert(
                [id; 32],
                Contact {
                    name: name.into(),
                    secret: rand::random(),
                    relation,
                },
            );
        }
        app.ensure_links();
        let stamp = app.social.links[&BOB].messages.back().unwrap().stamp;
        for (id, name, body, age) in [
            (3, "Klára", "Připojím se v osm.", 2),
            (4, "Matěj", "Díky za fotky!", 43),
        ] {
            let key = [id; 32];
            let chat = app.social.links.get_mut(&key).unwrap();
            chat.unread = u32::from(id == 3);
            chat.messages.push_back(crate::net::archive::Post {
                details: crate::net::archive::Details {
                    id: key,
                    ..Default::default()
                },
                name: name.into(),
                key,
                stamp: stamp - 60_000 * age,
                body: body.into(),
                image: None,
                mine: false,
                historical: false,
            });
        }
        app.open_friends(false);
        app.social.choose(BOB);
        app
    }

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
    desktop.click("Přátelé a zprávy");
    desktop.click("Napsat");
    desktop
}

#[test]
fn pencil_selects_only_friends_and_opens_their_editor_directly() {
    let mut desktop = private_desktop();
    desktop.app.alerts.private = false;
    for (id, name, relation) in [
        (3, "Žaneta", Relation::Friend),
        (4, "Evžen", Relation::Incoming),
    ] {
        desktop.app.social.book.people.insert(
            [id; 32],
            Contact {
                name: name.into(),
                secret: [id; 24],
                relation,
            },
        );
    }
    desktop.app.ensure_links();
    desktop.app.social.links.get_mut(&BOB).unwrap().draft = "Rozepsáno".into();
    let y = desktop.label("Hledat podle jména").y;
    let pencil = pos2(rooms::lobby_width(860.) - 12. - TEXT_BOX_HEIGHT * 0.5, y);
    desktop.click_at(pencil);
    desktop.label("Nová zpráva");
    assert!(desktop.app.social.conversations);
    assert_eq!(desktop.app.exposed_conversation(), None);
    assert!(desktop.app.quick_conversation().is_none());
    desktop.app.social.route_paste(Some(42));
    assert!(desktop.app.social.paste.is_none());
    desktop.label("Bob");
    desktop.label("Žaneta");
    let contains = |frame: FullOutput, text: &str| {
        frame
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Text(label) if label.galley.text() == text))
    };
    assert!(!contains(desktop.frame(vec![]), "Evžen"));
    desktop.frame(vec![E::Text("zane".into())]);
    assert!(!contains(desktop.frame(vec![]), "Bob"));
    desktop.click("Žaneta");
    assert!(desktop.app.social.conversations);
    assert_eq!(desktop.app.exposed_conversation(), Some([3; 32]));
    desktop.frame(vec![E::Text("První zpráva".into())]);
    assert_eq!(desktop.app.social.links[&[3; 32]].draft, "První zpráva");
    assert_eq!(desktop.app.social.links[&BOB].draft, "Rozepsáno");
}

#[test]
fn enter_confirms_only_one_matching_recipient_and_never_sends_the_draft() {
    let mut desktop = private_desktop();
    desktop.app.alerts.private = false;
    desktop.app.social.links.get_mut(&BOB).unwrap().draft = "Rozepsáno".into();
    let y = desktop.label("Hledat podle jména").y;
    desktop.click_at(pos2(
        rooms::lobby_width(860.) - 12. - TEXT_BOX_HEIGHT * 0.5,
        y,
    ));
    desktop.frame(vec![E::Text("bob".into())]);
    desktop.frame(vec![E::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert_eq!(desktop.app.exposed_conversation(), Some(BOB));
    assert_eq!(desktop.app.social.links[&BOB].draft, "Rozepsáno");
    assert!(desktop.app.social.links[&BOB].messages.is_empty());
}

#[test]
fn escape_from_recipient_picker_restores_conversation_and_filter() {
    let mut desktop = private_desktop();
    let y = desktop.label("Hledat podle jména").y;
    desktop.app.social.query = "Bob".into();
    desktop.click_at(pos2(
        rooms::lobby_width(860.) - 12. - TEXT_BOX_HEIGHT * 0.5,
        y,
    ));
    desktop.label("Nová zpráva");
    desktop.frame(vec![E::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert!(desktop.app.social.open && desktop.app.social.recipient_query.is_none());
    assert_eq!(desktop.app.social.query, "Bob");
    assert_eq!(desktop.app.exposed_conversation(), Some(BOB));
}

#[test]
fn incoming_call_keeps_people_tabs_and_search_in_place() {
    let mut desktop = private_desktop();
    let tabs = desktop.label("Zprávy");
    let search = desktop.label("Hledat podle jména");
    desktop.app.social.links.get_mut(&BOB).unwrap().connected = true;
    desktop.app.direct_signal(BOB, Some(Signal::Ring(77)));
    assert_eq!(tabs, desktop.label("Zprávy"));
    assert_eq!(search, desktop.label("Hledat podle jména"));
    assert!(desktop.label("Volá Bob").x > rooms::lobby_width(860.));
    desktop.label("Přijmout");
    desktop.click("Odmítnout");
    assert!(desktop.app.social.call.is_none());
    assert_eq!(search, desktop.label("Hledat podle jména"));
}

#[test]
fn friends_is_a_profile_and_never_opens_or_reads_a_chat_implicitly() {
    let mut desktop = private_desktop();
    desktop.app.alerts.focused = true;
    desktop.click("Soukromá zpráva…");
    desktop.frame(vec![E::Text("Rozepsáno jen pro Boba".into())]);
    desktop.click("Přátelé");
    desktop.app.social.links.get_mut(&BOB).unwrap().unread = 3;
    desktop.label("Napsat");
    assert!(desktop.ctx.memory(|m| m.top_modal_layer().is_none()));
    assert_eq!(desktop.app.exposed_conversation(), None);
    assert_eq!(desktop.app.social.route_paste(Some(42)), None);
    assert!(desktop.app.social.paste.is_none());
    desktop.click("Zprávy");
    desktop.label("Vyber konverzaci");
    assert_eq!(desktop.app.private_unread(), 3);
    desktop.click("Bob");
    desktop.label("Rozepsáno jen pro Boba");
    assert_eq!(desktop.app.private_unread(), 0);
    assert_eq!(desktop.app.exposed_conversation(), Some(BOB));
    desktop.back_to_room();
    assert_eq!(desktop.app.draft, "Veřejný koncept");
    desktop.app.social.links.get_mut(&BOB).unwrap().unread = 2;
    desktop.app.open_people();
    desktop.label("Vyber konverzaci");
    assert_eq!(desktop.app.private_unread(), 2);
    assert_eq!(
        desktop.app.social.links[&BOB].draft,
        "Rozepsáno jen pro Boba"
    );
}

#[test]
fn notices_select_the_right_person_and_only_messages_open_chat() {
    let mut desktop = private_desktop();
    let eva = [3; 32];
    let app = &mut desktop.app;
    app.social.book.people.insert(
        eva,
        Contact {
            name: "Eva".into(),
            secret: rand::random(),
            relation: Relation::Friend,
        },
    );
    app.ensure_links();
    app.alerts.private = false;
    app.alerts.focused = true;
    app.alerts.prefs.previews = false;
    app.social.links.get_mut(&BOB).unwrap().unread = 2;
    app.social.links.get_mut(&eva).unwrap().unread = 1;
    app.open_friends(false);
    app.social.choose(BOB);
    app.media.search.open = true;
    app.alerts.direct_notice(eva, true);
    desktop.click("Příchozí hovor");
    desktop.app.poll_social_notice();
    desktop.label("Napsat");
    assert_eq!(desktop.app.social.chosen, Some(eva));
    assert!(!desktop.app.social.conversations);
    assert_eq!(desktop.app.private_unread(), 3);
    desktop.app.alerts.stop_direct_ring();
    desktop.app.alerts.direct_notice(eva, false);
    desktop.click("Nová soukromá zpráva");
    desktop.app.poll_social_notice();
    desktop.label("Soukromá zpráva…");
    assert_eq!(desktop.app.exposed_conversation(), Some(eva));
    assert_eq!(desktop.app.private_unread_for(BOB), 2);
    assert_eq!(desktop.app.private_unread_for(eva), 0);
    desktop.back_to_room();
    assert!(desktop.app.media.search.open);
}

#[test]
fn a_new_request_reveals_its_own_profile_without_opening_a_chat() {
    let mut desktop = private_desktop();
    let app = &mut desktop.app;
    app.alerts.private = false;
    app.alerts.focused = true;
    app.open_friends(false);
    app.social.choose(BOB);
    for id in 3..=17 {
        app.social.book.people.insert(
            [id; 32],
            Contact {
                name: format!("Příchozí {id:02}"),
                secret: [id; 24],
                relation: Relation::Incoming,
            },
        );
    }
    app.alerts.friend_request_notice([17; 32]);
    desktop.click("Nová žádost o přátelství");
    desktop.app.poll_social_notice();
    assert_eq!(desktop.app.social.chosen, Some([17; 32]));
    assert!(!desktop.app.social.conversations);
    desktop.label("Přijmout");
    assert_eq!(desktop.app.friend_requests(), 15);
}

#[test]
fn dialog_focus_and_minimization_protect_private_unread() {
    let mut desktop = private_desktop();
    desktop.app.social.links.get_mut(&BOB).unwrap().unread = 2;
    desktop.app.alerts.focused = true;
    for i in 0..6 {
        desktop.app.quick.open = i == 0;
        desktop.app.alerts.center_open = i == 1;
        desktop.app.downloads_open = i == 2;
        desktop.app.was_minimized = i == 3;
        desktop.app.preferences.tab = (i == 4).then_some(Tab::General);
        desktop.app.alerts.focused = i != 5;
        desktop.frame(vec![]);
        assert_eq!(desktop.app.private_unread(), 2);
    }
    desktop.app.alerts.focused = true;
    desktop.frame(vec![]);
    assert_eq!(desktop.app.private_unread(), 0);
}

#[test]
fn only_the_selected_tab_is_restored_from_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("media.json");
    let mut desktop = private_desktop();
    desktop.app.read_media(path.clone());
    desktop.app.open_friends(false);
    desktop.app.quick_message(BOB);
    let mut app = BitWave::default();
    app.read_media(path);
    assert!(!app.social.open);
    app.open_people();
    assert!(app.social.conversations);
    assert!(app.social.chosen.is_none() && app.social.query.is_empty());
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
        |ctx| {
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| desktop.app.people_page(ui));
        },
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while desktop.app.social.links[&BOB].opening.is_some() {
        desktop.app.poll_social(&desktop.ctx);
        assert!(Instant::now() < deadline, "private drop timeout");
        std::thread::sleep(Duration::from_millis(5));
    }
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
fn private_square_photo_width_follows_image_on_both_sides() {
    let mut desktop = Desktop {
        ctx: Context::default(),
        app: BitWave::direct_fixture(),
    };
    let mut right = Vec::new();
    for mine in [false, true] {
        let chat = desktop.app.social.links.get_mut(&BOB).unwrap();
        let mut post = chat.messages.pop_front().unwrap();
        chat.messages.clear();
        post.mine = mine;
        post.key = if mine { ANNA } else { BOB };
        post.body.clear();
        post.image = Some(std::sync::Arc::new(crate::picture::square_gif()));
        chat.messages.push_back(post);
        for _ in 0..4 {
            desktop.frame(vec![]);
        }
        let out = desktop.frame(vec![]);
        let rects: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| {
                if let Shape::Rect(r) = &s.shape {
                    Some(r)
                } else {
                    None
                }
            })
            .collect();
        let photo = rects
            .iter()
            .find(|r| {
                // The modal fade changes its opacity. Compare the geometry,
                // including the actual left/right padding, independently of color.
                (r.rect.width() - r.rect.height()).abs() < 1. && r.rect.height() > 80.
            })
            .unwrap_or_else(|| {
                panic!(
                    "private photo, mine={mine}, rectangles={:?}",
                    rects.iter().map(|r| r.rect).collect::<Vec<_>>()
                )
            })
            .rect;
        let tile = rects
            .iter()
            .find(|r| {
                r.rect.contains_rect(photo) && (r.rect.width() - photo.width() - 24.).abs() < 1.
            })
            .expect("tight private bubble")
            .rect;
        assert!(
            (tile.left() + 12. - photo.left()).abs() < 1.
                && (tile.right() - 12. - photo.right()).abs() < 1.
        );
        right.push(tile.right());
    }
    assert!(right[1] > right[0]);
}

#[test]
fn private_gif_sends_inline_with_caption_and_keeps_animation() {
    let mut desktop = private_desktop();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Animace.gif");
    std::fs::write(&path, crate::picture::fixture(true)).unwrap();
    let chat = desktop.app.social.links.get_mut(&BOB).unwrap();
    chat.prepare_files(&desktop.ctx, vec![path]);
    chat.draft = "Moje animace".into();
    let end = Instant::now() + Duration::from_secs(10);
    while desktop.app.social.links[&BOB].opening.is_some() {
        desktop.app.poll_social(&desktop.ctx);
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(10));
    }
    desktop.label("Animace.gif");
    desktop.click("Odeslat obrázek");
    loop {
        desktop.app.poll_social(&desktop.ctx);
        let chat = &desktop.app.social.links[&BOB];
        assert!(
            chat.failure.is_none() && chat.problem.is_empty(),
            "{}",
            chat.problem
        );
        if let Some(m) = chat.messages.iter().find(|m| m.body == "Moje animace") {
            assert!(m.details.file.is_none());
            assert_eq!(
                crate::picture::decode(m.image.as_ref().unwrap())
                    .unwrap()
                    .frames
                    .len(),
                2
            );
            break;
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(10));
    }
    desktop.label("Moje animace");
    assert_eq!(desktop.app.draft, "Veřejný koncept");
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
        attachments::Attachment::Pending { files, .. } if matches!(&files[0], media::Selected::File{lifetime,..} if lifetime.original_only())
    ));
    desktop.label("Odeslat soubor");
    desktop.click("Popisek (nepovinný)…");
    desktop.frame(vec![E::Text("Jen pro Boba".into())]);
    // Ctrl+Enter inserts a newline. Plain Enter confirms the attachment.
    let enter = |modifiers| {
        [true, false].map(|pressed| E::Key {
            key: Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }).to_vec()
    };
    desktop.frame(enter(Modifiers::CTRL));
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
    desktop.click("Jen pro Boba\n");
    desktop.frame(enter(Modifiers::NONE));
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
    assert!(desktop.app.social.open && desktop.app.social.conversations);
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
fn private_blank_enter_keeps_placeholder_and_allows_paragraphs_after_text() {
    let mut desktop = private_desktop();
    desktop.click("Soukromá zpráva…");
    let initial = desktop.label("Soukromá zpráva…");
    let enter = || {
        [true, false]
            .map(|pressed| E::Key {
                key: Key::Enter,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::CTRL,
            })
            .to_vec()
    };
    desktop.frame(enter());
    assert!(desktop.app.social.links[&BOB].draft.is_empty());
    assert_eq!(desktop.label("Soukromá zpráva…"), initial);
    desktop.frame(vec![E::Text("První".into())]);
    desktop.frame(enter());
    desktop.frame(enter());
    desktop.frame(vec![E::Text("Druhý".into())]);
    assert_eq!(desktop.app.social.links[&BOB].draft, "První\n\nDruhý");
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
        modifiers: Modifiers::CTRL,
    }]);
    assert_eq!(desktop.app.social.links[&BOB].draft, "Jen pro Boba\n");
    desktop.frame(vec![
        E::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::CTRL,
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
        modifiers: Modifiers::NONE,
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
