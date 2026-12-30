use super::*;
use eframe::egui::Event as E;

fn paint(ctx: &Context, app: &mut BitWave, events: Vec<E>) {
    render(ctx, app, events);
}

fn desktop(ui: &mut Ui, app: &mut BitWave) {
    let r = ui.max_rect();
    if app.social.open {
        app.people_page(ui);
    } else if let Some(me) = app.me
        && app.room.members.contains_key(&me)
    {
        // A simulated current room can render the real footer without a network session.
        let area = app.draw_room_bar(ui, r, true);
        app.room_ui(ui, area, me);
    } else {
        let area = app.room_bar(ui, r);
        app.lobby(ui, area);
    }
}

fn render(ctx: &Context, app: &mut BitWave, events: Vec<E>) -> FullOutput {
    app.poll(ctx);
    let input = RawInput {
        screen_rect: Some(rect(0., 0., 1040., 680.)),
        events,
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            desktop(ui, app);
        });
        app.room_dialogs(ctx);
        app.downloads_dialog(ctx);
        app.settings_window(ctx);
    })
}

fn header() -> room_layout::Header {
    let layout = room_layout::RoomLayout::new(rect(0., 0., 1040., 628.), true, false);
    room_layout::Header::new(layout.main, false)
}
fn click_control(ctx: &Context, app: &mut BitWave, area: Rect) {
    click(ctx, app, area.center().x, area.center().y);
}

fn room_action(ctx: &Context, app: &mut BitWave, label: &str) {
    paint(ctx, app, vec![]);
    click_control(ctx, app, header().title);
    paint(ctx, app, vec![]);
    click_label(ctx, app, label);
}

fn click_label(ctx: &Context, app: &mut BitWave, label: &str) {
    let mut out = render(ctx, app, vec![]);
    if app.media.files.open {
        // The overview and chat bar can have identical controls.
        out.shapes.reverse();
    }
    let point = out
        .shapes
        .into_iter()
        .find_map(|s| {
            if let Shape::Text(t) = s.shape
                && t.galley.text() == label
            {
                return Some(t.pos + t.galley.size() * 0.5);
            }
            None
        })
        .unwrap_or_else(|| panic!("Missing label {label}"));
    // Separate travel and press so the scroll area doesn't see a drag.
    paint(ctx, app, vec![E::PointerMoved(point)]);
    click(ctx, app, point.x, point.y);
}

fn click(ctx: &Context, app: &mut BitWave, x: f32, y: f32) {
    let pos = pos2(x, y);
    for pressed in [true, false] {
        paint(
            ctx,
            app,
            vec![
                E::PointerMoved(pos),
                E::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
}

#[track_caller]
fn until(ctx: &Context, app: &mut BitWave, done: impl Fn(&BitWave) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(app) {
        assert!(Instant::now() < deadline, "UI timeout: {}", app.error);
        std::thread::sleep(Duration::from_millis(15));
        paint(ctx, app, vec![]);
    }
}

#[test]
fn edit_quality_with_pointer() {
    let ctx = Context::default();
    let mut quality = crate::video::Quality::default();
    let mut frame = |events: Vec<E>| {
        let input = RawInput {
            screen_rect: Some(rect(0., 0., 600., 600.)),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                BitWave::dialog_style(ui);
                BitWave::quality_ui(
                    ui,
                    &mut quality,
                    &display_survey::Profile::basic(Some((3840, 2160)), false),
                );
            });
        })
    };
    // Locate rows from their current labels, including optional codec hints.
    for (label, slider_x) in [
        ("H.265", None),
        ("D3D12VA", None),
        ("Rozlišení", Some(260.)),
        ("24", None),
        ("Datový tok", Some(337.)),
        ("HDR 10 bitů", None),
    ] {
        let out = frame(vec![]);
        let pos = out
            .shapes
            .into_iter()
            .find_map(|s| {
                if let Shape::Text(t) = s.shape
                    && t.galley.text() == label
                {
                    let center = t.pos + t.galley.size() * 0.5;
                    return Some(pos2(slider_x.unwrap_or(center.x), center.y));
                }
                None
            })
            .unwrap_or_else(|| panic!("Missing control {label}"));
        for pressed in [true, false] {
            let _ = frame(vec![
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
    assert_eq!(quality.codec, crate::video::VideoCodec::Hevc);
    assert_eq!(quality.encoder, crate::video::EncoderChoice::D3d12);
    assert!((1082..2160).contains(&quality.height) && quality.height.is_multiple_of(2));
    assert_eq!(quality.fps, 24);
    assert_eq!(quality.color, crate::video::Color::Hdr10);
    assert!(quality.kbps > 60_000 && quality.kbps <= 100_000);
    assert!(quality.kbps.is_multiple_of(500));
}

#[test]
fn shared_files_dialog_stops_an_offer_outside_the_visible_chat() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("Rozpočet.txt");
    let contents = vec![42; 2 * crate::files::CHUNK];
    std::fs::write(&source, &contents).unwrap();
    let ctx = Context::default();
    let mut app = BitWave::default();
    paint(&ctx, &mut app, vec![]);
    app.find.history = Some(Default::default());
    click_label(&ctx, &mut app, "Vytvořit místnost");
    paint(&ctx, &mut app, vec![]);
    click(&ctx, &mut app, 671., 234.);
    paint(&ctx, &mut app, vec![E::Text("Michal".into())]);
    click(&ctx, &mut app, 672., 311.);
    paint(&ctx, &mut app, vec![E::Text("Přehled".into())]);
    click(&ctx, &mut app, 740., 572.);
    until(&ctx, &mut app, |a| !a.room.members.is_empty());
    let job = crate::files::Job::upload(
        app.session.as_ref().unwrap(),
        source.clone(),
        "Dokument".into(),
        None,
    )
    .unwrap();
    until(&ctx, &mut app, |a| {
        !job.active() && a.chat.iter().any(|m| m.body == "Dokument")
    });
    assert!(job.result().unwrap().is_ok());
    // Simulate paging past the offer. Listing, downloading and stopping must be
    // independent of whether the original message is still in the viewport.
    let id = app
        .chat
        .iter()
        .find(|line| line.body == "Dokument")
        .unwrap()
        .meta
        .as_ref()
        .unwrap()
        .details
        .id;
    app.chat.clear();
    app.draft = "Rozepsaná zpráva".into();
    paint(&ctx, &mut app, vec![]);
    click_control(&ctx, &mut app, header().files);
    assert!(app.media.files.open);
    let visible = |app: &mut BitWave, label: &str| {
        let start = Instant::now();
        loop {
            let frame = render(&ctx, app, vec![]);
            if has_label(&frame, label) {
                return frame;
            }
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "Missing '{label}', {}",
                app.error
            );
            std::thread::sleep(Duration::from_millis(12));
        }
    };
    let out = visible(&mut app, "Včetně tebe");
    for label in [
        "Sdílené soubory",
        "Rozpočet.txt",
        "2,0 MiB",
        "Zbývá",
        "Zdroje",
        "Stáhnout",
        "Ukončit sdílení",
    ] {
        assert!(has_label(&out, label), "Missing {label}");
    }
    // Dismiss the chooser once, then download without reloading chat history.
    click_label(&ctx, &mut app, "Stáhnout");
    assert!(app.media.files.open);
    let target = dir.path().join("ulozeno.txt");
    app.media.test_destination = Some((target.clone(), 1));
    click_label(&ctx, &mut app, "Stáhnout");
    visible(&mut app, "50 %");
    paint(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Fronta · 1");
    visible(&mut app, "Fronta stahování");
    paint(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Pozastavit");
    let download = app.media.downloads.job(id).unwrap();
    assert!(download.pausing());
    download.hold_after(0);
    visible(&mut app, "Pokračovat");
    assert!(app.media.downloads.job(id).unwrap().paused());
    assert!(!target.exists());
    // Close via the backdrop. The chat bar must retain the same job.
    click(&ctx, &mut app, 20., 20.);
    assert!(!app.media.files.open);
    paint(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Pokračovat");
    until(&ctx, &mut app, |a| {
        a.media.downloads.job(id).is_some_and(|job| !job.active())
    });
    click_control(&ctx, &mut app, header().files);
    visible(&mut app, "100 %");
    assert_eq!(std::fs::read(&target).unwrap(), contents);
    assert!(app.media.files.open);
    paint(&ctx, &mut app, vec![]);
    paint(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Moje");
    visible(&mut app, "Stáhnout");
    click_label(&ctx, &mut app, "Ukončit sdílení");
    visible(&mut app, "Ukončit sdílení souboru?");
    paint(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Zrušit");
    visible(&mut app, "Stáhnout");
    paint(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Ukončit sdílení");
    visible(&mut app, "Ukončit sdílení souboru?");
    paint(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Ukončit sdílení");
    visible(&mut app, "Sdílení bylo ukončeno.");
    assert_eq!(app.draft, "Rozepsaná zpráva");
    assert_eq!(std::fs::read(&source).unwrap(), contents);
    click_label(&ctx, &mut app, "Obnovit");
    visible(&mut app, "Žádné soubory neodpovídají výběru.");
}

#[test]
fn create_join_chat_and_leave_by_clicking() {
    let (a, b) = (Context::default(), Context::default());
    let (mut host, mut guest) = (BitWave::default(), BitWave::default());
    paint(&a, &mut host, vec![]);
    host.find.history = Some(Default::default());
    click_label(&a, &mut host, "Vytvořit místnost");
    paint(&a, &mut host, vec![]);
    click(&a, &mut host, 671., 234.);
    paint(&a, &mut host, vec![E::Text("Michal".into())]);
    assert_eq!(host.name, "Michal");
    click(&a, &mut host, 672., 311.);
    paint(&a, &mut host, vec![E::Text("Herní večery".into())]);
    assert_eq!(host.find.title, "Herní večery");
    click_label(&a, &mut host, "128");
    paint(&a, &mut host, vec![E::Text("21".into())]);
    assert_eq!(host.find.home.capacity.0, 21);
    click(&a, &mut host, 740., 572.);
    until(&a, &mut host, |h| h.in_room() && !h.ticket.is_empty());
    assert_eq!(host.room.capacity.0, 21);
    assert_eq!(host.room.hybrid_links(host.me.unwrap()), (0, 0));
    assert_eq!(host.find.title, "Herní večery");
    let out = render(&a, &mut host, vec![]);
    assert!(has_label(&out, "Kopírovat"));
    assert!(!has_label(&out, "Kopírovat pozvánku"));
    room_action(&a, &mut host, "Nastavení místnosti");
    assert_eq!(host.preferences.tab, Some(Tab::Room));
    host.close_tabs();
    paint(&a, &mut host, vec![]);
    click_control(&a, &mut host, header().security);
    assert!(matches!(host.preferences.tab, Some(Tab::Room)));
    host.close_tabs();
    paint(&a, &mut host, vec![]);
    click_control(&a, &mut host, header().invite);
    assert!(host.copied.is_some());

    paint(&b, &mut guest, vec![]);
    guest.find.history = Some(Default::default());
    click_label(&b, &mut guest, "Mám pozvánku");
    paint(&b, &mut guest, vec![]);
    assert!(guest.join);
    click(&b, &mut guest, 671., 234.);
    paint(&b, &mut guest, vec![E::Text("Eliška".into())]);
    click(&b, &mut guest, 670., 310.);
    let copied = host.endpoint.clipboard.take().unwrap();
    paint(&b, &mut guest, vec![E::Paste(copied.to_string())]);
    assert_eq!(guest.invite, *copied);
    click(&b, &mut guest, 740., 470.);
    until(&b, &mut guest, |g| g.room.members.len() == 2 && g.room.capacity.0 == 21);
    assert_eq!(guest.room.hybrid_links(guest.me.unwrap()), (1, 1));
    click(&b, &mut guest, 450., 580.);
    paint(&b, &mut guest, vec![E::Text("Zkouška spojení".into())]);
    click(&b, &mut guest, 988., 580.);
    until(&a, &mut host, |h| {
        h.chat.iter().any(|m| m.body == "Zkouška spojení")
    });
    let message = host
        .chat
        .iter()
        .find(|l| l.body == "Zkouška spojení")
        .unwrap()
        .meta
        .as_ref()
        .unwrap()
        .details
        .id;
    click_control(&a, &mut host, header().search);
    assert!(host.media.search.open);
    paint(&a, &mut host, vec![]);
    paint(&a, &mut host, vec![E::Text("SPOJENÍ".into())]);
    until(&a, &mut host, |h| h.media.search.result_count() == 1);
    for _ in 0..4 {
        paint(&a, &mut host, vec![]);
    }
    click(&a, &mut host, 398., 339.);
    until(&a, &mut host, |h| {
        !h.media.search.open && h.media.highlight.is_some_and(|(id, _)| id == message)
    });
    let id = guest.me.unwrap();
    guest.prepare_room();
    guest.preferences.editor.section = personal::Section::Badge;
    guest.find.rooms.nickname = "Ela".into();
    let portrait = crate::picture::avatar(&crate::picture::fixture(false)).unwrap();
    guest.find.rooms.portrait.change = Some(portrait.clone());
    guest.save_room_options();
    until(&b, &mut guest, |g| g.name == "Ela");
    until(&a, &mut host, |h| h.room.members[&id].name == "Ela");
    for (ctx, app) in [(&a, &mut host), (&b, &mut guest)] {
        until(ctx, app, |g| {
            g.chat
                .iter()
                .any(|m| m.body == "Zkouška spojení" && m.display_name(&g.media.names) == "Ela")
        });
        until(ctx, app, |g| {
            g.room.members[&id]
                .profile
                .and_then(|key| g.media.names.avatar(&key))
                .is_some_and(|r| r.pixels() == portrait)
        });
        let line = app
            .chat
            .iter()
            .find(|m| m.body == "Zkouška spojení")
            .unwrap();
        let author = line.meta.as_ref().unwrap().key;
        assert_eq!(app.room.members[&id].profile, Some(author));
        assert_eq!(app.media.names.avatar(&author).unwrap().pixels(), portrait);
        assert_eq!(
            message_actions::quote(
                &app.chat,
                line.meta.as_ref().unwrap().details.id,
                &app.media.names
            ),
            "Ela  ·  Zkouška spojení"
        );
    }
    assert_eq!(guest.me, Some(id));
    assert_eq!(
        guest.find.saved().entries[0].nickname.as_deref(),
        Some("Ela")
    );
    assert!(
        host.chat.iter().any(|m| m.body == "Zkouška spojení"
            && m.author.as_ref().is_some_and(|(_, n)| n == "Eliška"))
    );
    click(&b, &mut guest, 933., 580.);
    paint(&b, &mut guest, vec![]);
    // The Windows picker owns its UI. Simulate the resulting Unicode input
    // and verify that the smile button left focus in this room's composer.
    assert!(guest.draft.is_empty());
    paint(&b, &mut guest, vec![E::Text("😀".into())]);
    assert_eq!(guest.draft, "😀");
    paint(&b, &mut guest, vec![]);
    paint(&b, &mut guest, vec![]);
    click(&b, &mut guest, 988., 580.);
    assert!(guest.draft.is_empty());
    until(&a, &mut host, |h| h.chat.iter().any(|m| m.body == "😀"));
    click(&b, &mut guest, 284., 654.);
    assert!(guest.confirm && guest.sharing.is_none() && guest.gallery.is_some());
    assert!(host.room.sharing.is_none());
    paint(
        &b,
        &mut guest,
        vec![E::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(!guest.confirm && guest.gallery.is_none());
    paint(&b, &mut guest, vec![]);
    assert_eq!(host.ticket, guest.ticket);
    click_control(&b, &mut guest, header().invite);
    assert!(guest.copied.is_some());
    assert!(guest.endpoint.clipboard.is_some());
    room_action(&a, &mut host, "Opustit místnost");
    assert!(host.session.is_none());
    until(&b, &mut guest, |g| {
        g.room.members.len() == 1 && g.room.members.contains_key(&g.me.unwrap())
    });
    assert!(guest.chat.iter().any(|m| m.body == "Zkouška spojení"));
    paint(&a, &mut host, vec![]);
    assert!(!host.find.active && host.find.browser.is_none());
    click_label(&a, &mut host, "Najít místnost");
    assert!(host.find.active);
    paint(&a, &mut host, vec![]);
    click_label(&a, &mut host, "Otevřít");
    until(&a, &mut host, |h| h.room.members.len() == 2);
    assert_eq!(host.ticket, guest.ticket);
    room_action(&a, &mut host, "Smazat z tohoto zařízení…");
    paint(&a, &mut host, vec![]);
    assert!(host.in_room() && host.room_dialog_open());
    click_label(&a, &mut host, "Zrušit");
    assert!(host.in_room() && !host.room_dialog_open());
    assert_eq!(host.find.saved().entries.len(), 1);
    room_action(&a, &mut host, "Smazat z tohoto zařízení…");
    paint(&a, &mut host, vec![]);
    click_label(&a, &mut host, "Smazat místní kopii");
    assert!(host.session.is_none());
    assert!(host.find.saved().entries.is_empty());
    assert!(guest.in_room() && !guest.find.saved().entries.is_empty());
    room_action(&b, &mut guest, "Opustit místnost");
    assert!(guest.session.is_none());
}
#[test]
fn room_exit_preserves_the_active_tab_when_closing_parked_rooms() {
    let ctx = Context::default();
    let mut app = BitWave::default();
    app.find.history = Some(Default::default());
    for title in ["První", "Druhá", "Aktivní"] {
        app.add_room();
        app.name = "Michal".into();
        app.find.title = title.into();
        app.session = Some(Session::start(app.name.clone(), None));
        until(&ctx, &mut app, |a| a.in_room() && !a.ticket.is_empty());
    }
    let current = app.tab_id;
    let parked: Vec<_> = app.hub.parked().map(|r| (r.id, r.tag.unwrap())).collect();
    let (first, keep) = parked[0];
    let (second, remove) = parked[1];
    app.draft = "Rozepsaná zpráva".into();
    app.requesting = true;
    app.find.rooms.exit = Some(rooms::Exit::Leave {
        tab: first,
        confirm: false,
    });
    paint(&ctx, &mut app, vec![]);
    assert!(app.hub.by_tag(keep).is_none());
    assert!(app.find.saved().entries.iter().any(|e| e.tag() == Some(keep)));
    app.find.rooms.exit = Some(rooms::Exit::Forget(remove, Some(second)));
    paint(&ctx, &mut app, vec![]);
    paint(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Smazat místní kopii");
    assert!(!app.hub.connected());
    assert_eq!(app.find.saved().entries.len(), 2);
    assert!(app.find.saved().entries.iter().all(|e| e.tag() != Some(remove)));
    assert!(app.in_room() && app.requesting);
    assert_eq!(app.tab_id, current);
    assert_eq!(app.draft, "Rozepsaná zpráva");
    room_action(&ctx, &mut app, "Opustit místnost");
    paint(&ctx, &mut app, vec![]);
    assert!(app.room_dialog_open());
    app.requesting = false;
    paint(&ctx, &mut app, vec![]);
    assert!(app.room_dialog_open() && app.in_room());
    click_label(&ctx, &mut app, "Zrušit");
    assert!(app.in_room() && !app.room_dialog_open());
}

#[test]
fn roster_tracks_members_and_keeps_composer_focus() {
    let ctx = Context::default();
    let mut app = BitWave {
        me: Some(1),
        ..Default::default()
    };
    app.find.ephemeral = true;
    app.room.join(1, "Eva".into()).unwrap();
    app.room.join(2, "Ilona".into()).unwrap();
    app.room.members.get_mut(&2).unwrap().listening = true;
    let out = render(&ctx, &mut app, vec![]);
    assert!(!has_label(&out, "Členové"));
    click_control(&ctx, &mut app, header().toggle);
    assert!(app.hub.members_shown && !app.hub.members_hidden);
    let out = render(&ctx, &mut app, vec![]);
    for label in ["Členové", "2 / 128", "Eva  ·  Ty", "Ilona", "Ztlumeno"] {
        assert!(has_label(&out, label), "Missing {label}");
    }
    click(&ctx, &mut app, 350., 580.);
    paint(&ctx, &mut app, vec![E::Text("Rozepsáno".into())]);
    let docked = room_layout::RoomLayout::new(rect(0., 0., 1040., 628.), false, false);
    click_control(
        &ctx,
        &mut app,
        room_layout::Header::new(docked.main, false).toggle,
    );
    assert!(app.hub.members_hidden && !app.hub.members_shown);
    // Resizing to a wide desktop keeps the user's explicit choice.
    assert!(app.room_layout(rect(0., 0., 1440., 848.)).members.is_none());
    let out = render(&ctx, &mut app, vec![E::Text("!".into())]);
    assert_eq!(app.draft, "Rozepsáno!");
    assert!(!has_label(&out, "Členové") && !has_label(&out, "Ilona"));
    app.room.leave(2);
    click_control(&ctx, &mut app, header().toggle);
    let out = render(&ctx, &mut app, vec![]);
    assert!(has_label(&out, "1 / 128") && !has_label(&out, "Ilona"));
    click(&ctx, &mut app, 1012., 36.);
    assert!(app.hub.members_hidden);
    assert_eq!(app.draft, "Rozepsáno!");
    assert!(app.room.members.contains_key(&1));
}

#[test]
fn roster_contact_click_requires_a_verified_profile() {
    let ctx = Context::default();
    let mut app = BitWave {
        me: Some(1),
        draft: "Rozepsaná zpráva".into(),
        ..Default::default()
    };
    app.hub.members_shown = true;
    app.find.ephemeral = true;
    app.room.join(1, "Eva".into()).unwrap();
    app.room.join(2, "Ilona".into()).unwrap();
    app.room.members.get_mut(&1).unwrap().profile = Some([1; 32]);
    app.refresh_contacts();
    click_label(&ctx, &mut app, "Ilona");
    assert!(!app.social.open);
    app.room.members.get_mut(&2).unwrap().profile = Some([2; 32]);
    click_label(&ctx, &mut app, "Ilona");
    assert!(!app.social.open);
    click_label(&ctx, &mut app, "Zobrazit profil");
    assert!(app.social.open);
    assert_eq!(app.draft, "Rozepsaná zpráva");
}

#[test]
fn drawer_keeps_keyboard_out_of_chat_until_dismissed() {
    let ctx = Context::default();
    let mut app = BitWave {
        me: Some(1),
        draft: "Koncept".into(),
        ..Default::default()
    };
    app.find.ephemeral = true;
    app.find.title = "Výpravy".into();
    app.room.join(1, "Eva".into()).unwrap();
    let frame = |app: &mut BitWave, events, modifiers| {
        let area = rect(0., 0., 860., 538.);
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(area),
                events,
                modifiers,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let draft = ui.make_persistent_id("Napiš zprávu…");
                    app.room_ui(ui, area, 1);
                    if app.hub.sidebar.drawer {
                        assert!(!ui.memory(|m| m.has_focus(draft)));
                    }
                });
            },
        );
    };
    let press = |app: &mut BitWave, key, modifiers| {
        let events = [true, false]
            .into_iter()
            .map(|pressed| E::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            })
            .collect();
        frame(app, events, modifiers);
        frame(app, vec![], Modifiers::NONE);
    };
    for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
        frame(&mut app, vec![E::Text("/".into())], Modifiers::NONE);
        frame(&mut app, vec![], Modifiers::NONE);
        press(&mut app, Key::F, Modifiers::CTRL);
        assert!(!app.media.search.open);
        for _ in 0..35 {
            press(&mut app, Key::Tab, modifiers);
            assert!(app.hub.sidebar.drawer);
        }
        press(&mut app, Key::Escape, Modifiers::NONE);
        assert!(!app.hub.sidebar.drawer);
    }
    frame(&mut app, vec![E::Text("/".into())], Modifiers::NONE);
    frame(&mut app, vec![], Modifiers::NONE);
    frame(&mut app, vec![E::Text("vypravy".into())], Modifiers::NONE);
    press(&mut app, Key::Enter, Modifiers::NONE);
    assert!(!app.hub.sidebar.drawer);
    assert_eq!(app.draft, "Koncept");
}

#[test]
fn full_roster_fits_beside_shared_video_with_audio() {
    let ctx = Context::default();
    let mut app = BitWave {
        me: Some(1),
        ..Default::default()
    };
    app.find.ephemeral = true;
    app.find.title = "Dlouhý název pro zkoušku".into();
    for id in 1..=10 {
        app.room.join(id, format!("Člen číslo {id}")).unwrap();
    }
    app.room.sharing = Some(2);
    app.room.sound = true;
    app.alerts.unread = 1234;
    for (width, height) in [(860., 590.), (1040., 680.), (1440., 900.)] {
        let screen = rect(0., 0., width, height);
        let area = screen.with_max_y(height - 52.);
        let narrow = width < 1000.;
        // Explicitly dock on a medium display, let the wide display dock automatically.
        app.hub.members_shown = width == 1040.;
        app.members_drawer = narrow;
        let layout = app.room_layout(area);
        assert_eq!(layout.members.is_none(), narrow);
        let frame = |app: &mut BitWave| {
            ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        app.room_ui(ui, area, 1);
                    });
                },
            )
        };
        // A floating roster has an initial sizing pass before displaying its children.
        if narrow {
            frame(&mut app);
        }
        let out = frame(&mut app);
        let fits = |label: &str, area: Rect| {
            out.shapes.iter().any(|entry| {
                if let Shape::Text(t) = &entry.shape
                    && t.galley.text() == label
                {
                    let bounds = Rect::from_min_size(t.pos, t.galley.size());
                    return area
                        .intersect(entry.clip_rect)
                        .expand(1.)
                        .contains_rect(bounds);
                }
                false
            })
        };
        let panel = layout
            .members
            .unwrap_or_else(|| area.with_min_x(area.right() - 264.));
        let header = room_layout::Header::new(layout.main, true);
        assert!(fits("999+", header.unread), "{width} · unread badge");
        for label in ["Členové", "10 / 128", "Sdílí obrazovku", "Člen číslo 10"] {
            assert!(fits(label, panel), "{width} · {label}");
        }
        for label in ["Celá obrazovka", "Zapnout zvuk"] {
            assert!(fits(label, layout.main), "{width} · {label}");
        }
    }
}

pub(super) fn studio_fixture(slot: crate::net::custom::Slot) -> BitWave {
    use crate::net::custom::{Profile, Style, Value, Welcome, fixture};
    let mut a = BitWave {
        me: Some(1),
        name: "Tomáš".into(),
        ticket: crate::net::test_home_room(),
        ..Default::default()
    };
    a.find.title = "Herní večery".into();
    a.find.ephemeral = true;
    a.find.history = Some(Default::default());
    a.room.join(1, a.name.clone()).unwrap();
    let b = fixture(vec![
        Value::Style(Style {
            title: "Herní večery".into(),
            tag: "PLAY".into(),
            ..Default::default()
        }),
        Value::Welcome(Welcome {
            description: "Pro fanoušky deskových her".into(),
            greeting: "Vítej u našeho stolu!".into(),
            rules: "Dej každému prostor.".into(),
            ..Default::default()
        }),
        Value::Profile(Profile {
            about: "Organizuji páteční hraní.".into(),
            ..Default::default()
        }),
    ]);
    a.room.members.get_mut(&1).unwrap().profile = b.owner();
    a.media.board = std::sync::Arc::new(b);
    a.open_tab(Tab::Room);
    a.preferences.editor.section = personal::Section::Shared;
    a.preferences.editor.studio.select(&a.media.board, slot);
    a
}

#[test]
fn room_settings_personal_save_never_submits_member_identity_and_vice_versa() {
    use personal::Section;
    let mut app = BitWave {
        name: "Test".into(),
        me: Some(1),
        ..Default::default()
    };
    app.room.join(1, app.name.clone()).unwrap();
    app.find.ephemeral = true;
    app.find.title = "Klub".into();
    app.open_tab(Tab::Room);
    app.preferences.editor.draft.fps = Some(30);
    app.find.rooms.nickname = "Stará přezdívka".into();
    // In the absence of a session any attempted profile send would fail.
    app.save_room_options();
    assert_eq!(app.local.fps, Some(30));
    assert!(app.preferences.tab.is_none());
    app.open_tab(Tab::Room);
    app.preferences.editor.section = Section::Badge;
    app.preferences.editor.draft.fps = Some(60);
    app.save_room_options();
    assert_eq!(app.local.fps, Some(30));
    assert!(app.preferences.tab.is_none());
}

#[test]
fn room_settings_escape_preserves_local_drafts_until_discard_confirmed() {
    use personal::Section;
    let mut a = studio_fixture(crate::net::custom::Slot::Style);
    let ctx = Context::default();
    a.request_room_action(room_settings::Action::Page(Section::Video));
    a.preferences.editor.draft.fps = Some(30);
    a.request_room_action(room_settings::Action::Page(Section::Audio));
    assert!(a.preferences.editor.confirm.is_none());
    assert_eq!(a.preferences.editor.draft.fps, Some(30));
    for _ in 0..3 {
        paint(&ctx, &mut a, vec![]);
    }
    paint(
        &ctx,
        &mut a,
        vec![E::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(matches!(
        a.preferences.editor.confirm,
        Some(room_settings::Action::Close)
    ));
    for _ in 0..2 {
        paint(&ctx, &mut a, vec![]);
    }
    click_label(&ctx, &mut a, "Pokračovat v úpravách");
    assert!(a.preferences.editor.confirm.is_none());
    assert_eq!(a.preferences.editor.draft.fps, Some(30));
    a.request_room_action(room_settings::Action::Card(
        crate::net::custom::Slot::Policy,
    ));
    assert!(a.preferences.editor.confirm.is_some());
    for _ in 0..2 {
        paint(&ctx, &mut a, vec![]);
    }
    click_label(&ctx, &mut a, "Ano, zahodit");
    assert_eq!(a.preferences.editor.section, Section::Shared);
    assert_eq!(
        a.preferences.editor.studio.active(a.my_room_key().unwrap()),
        Some(crate::net::custom::Slot::Policy)
    );
    a.request_room_action(room_settings::Action::Page(Section::Video));
    assert_eq!(a.preferences.editor.draft, a.local);
}

#[test]
fn room_settings_small_window_keeps_navigation_and_role_rights_visible() {
    let ctx = Context::default();
    let mut a = studio_fixture(crate::net::custom::Slot::Policy);
    a.preferences.editor.studio.preview_only = true;
    let mut frame = || {
        ctx.run(
            RawInput {
                screen_rect: Some(rect(0., 0., 860., 590.)),
                ..Default::default()
            },
            |ctx| a.settings_window(ctx),
        )
    };
    for _ in 0..3 {
        frame();
    }
    let out = frame();
    for label in [
        "Seznam a připojení",
        "Zvukové pozadí",
        "Vzhled místnosti",
        "Kapacita místnosti",
        "Role a práva",
        "Moderování",
        "Přístup",
        "Bez zvláštních práv",
        "Zveřejnit",
    ] {
        assert!(out.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(t) if t.galley.text()==label && s.clip_rect.intersect(ctx.content_rect()).expand(1.).contains_rect(Rect::from_min_size(t.pos,t.galley.size())))),"Clipped {label}");
    }
}

#[test]
fn fluent_home_from_chat_keeps_draft_and_room() {
    activate(Appearance {
        scheme: Scheme::Fluent,
        ..Default::default()
    });
    let ctx = Context::default();
    let mut a = BitWave {
        name: "Člen".into(),
        session: Some(Session::start("Člen".into(), None)),
        ..Default::default()
    };
    a.find.ephemeral = true;
    until(&ctx, &mut a, |a| a.in_room() && !a.ticket.is_empty());
    let id = a.tab_id;
    a.draft = "Napíšu později".into();
    // The native title bar places the Home icon below the navigation menu.
    paint(&ctx, &mut a, vec![]);
    click(&ctx, &mut a, 30., 76.);
    assert!(a.hub.parked().any(|s| s.id == id));
    assert!(!a.in_room());
    a.activate(id);
    assert!(a.in_room());
    assert_eq!(a.draft, "Napíšu později");
    activate(Appearance {
        scheme: Scheme::Emerald,
        ..Default::default()
    });
}

#[test]
fn studio_preview_and_publish_controls_are_visible() {
    use crate::net::custom::Slot;
    let ctx = Context::default();
    let mut a = studio_fixture(Slot::Style);
    let me = a.my_room_key().unwrap();
    for k in [
        Slot::Style,
        Slot::Capacity,
        Slot::Policy,
        Slot::Welcome,
        Slot::Profile(me),
        Slot::Wall,
        Slot::Pack,
    ] {
        a.preferences.editor.studio.select(&a.media.board, k);
        for _ in 0..3 {
            paint(&ctx, &mut a, vec![]);
        }
        let out = render(&ctx, &mut a, vec![]);
        for label in [
            "Jen pro mě",
            "Pro členy místnosti",
            "Živý náhled",
            "Zveřejnit",
            "Zahodit změny",
        ] {
            assert!(has_label(&out, label), "Missing {label}");
        }
        assert!(!a.preferences.editor.studio.busy(me));
    }
}
#[test]
fn studio_draft_waits_for_publish_and_signed_confirmation() {
    let ctx = Context::default();
    let mut a = BitWave {
        name: "Tomáš".into(),
        session: Some(Session::start("Tomáš".into(), None)),
        ..Default::default()
    };
    a.find.ephemeral = true;
    until(&ctx, &mut a, |a| {
        a.in_room() && a.media.board.owner().is_some() && a.my_room_key().is_some()
    });
    a.open_tab(Tab::Room);
    a.preferences.editor.section = personal::Section::Shared;
    for _ in 0..4 {
        paint(&ctx, &mut a, vec![]);
    }
    let type_title = |a: &mut BitWave, title: &str| {
        let out = render(&ctx, a, vec![]);
        let pos = out
            .shapes
            .into_iter()
            .find_map(|s| match s.shape {
                Shape::Text(t) if t.galley.text() == "Název v záhlaví" => {
                    Some(t.pos + vec2(38., 32.))
                }
                _ => None,
            })
            .unwrap();
        paint(&ctx, a, vec![E::PointerMoved(pos)]);
        click(&ctx, a, pos.x, pos.y);
        paint(&ctx, a, vec![E::Text(title.into())]);
        assert!(a.preferences.editor.studio.busy(a.my_room_key().unwrap()));
        assert!(a.media.board.style().is_none());
    };
    type_title(&mut a, "Zahodit");
    click_label(&ctx, &mut a, "Role a práva");
    assert!(a.preferences.editor.confirm.is_some());
    paint(&ctx, &mut a, vec![]);
    click_label(&ctx, &mut a, "Pokračovat v úpravách");
    assert!(a.preferences.editor.studio.busy(a.my_room_key().unwrap()));
    assert!(a.preferences.editor.confirm.is_none());
    click_label(&ctx, &mut a, "Zahodit změny");
    paint(&ctx, &mut a, vec![]);
    click_label(&ctx, &mut a, "Ano, zahodit");
    assert!(!a.preferences.editor.studio.busy(a.my_room_key().unwrap()));
    type_title(&mut a, "Klub");
    click_label(&ctx, &mut a, "Zveřejnit");
    until(&ctx, &mut a, |a| a.preferences.editor.studio.done);
    assert_eq!(a.media.board.style().unwrap().title, "Klub");

    click_label(&ctx, &mut a, "Kapacita místnosti");
    paint(&ctx, &mut a, vec![]);
    click_label(&ctx, &mut a, "128");
    paint(&ctx, &mut a, vec![E::Text("23".into())]);
    assert_eq!(a.room.capacity.0, 128);
    click_label(&ctx, &mut a, "Zveřejnit");
    until(&ctx, &mut a, |a| a.room.capacity.0 == 23 && a.preferences.editor.studio.done);
}

#[test]
fn studio_legacy_migration_keeps_original_connected() {
    let ctx = Context::default();
    let mut a = BitWave {
        name: "Tomáš".into(),
        session: Some(Session::start("Tomáš".into(), None)),
        ..Default::default()
    };
    a.find.title = "Večery".into();
    a.find.ephemeral = true;
    until(&ctx, &mut a, |a| {
        a.in_room() && !a.ticket.is_empty() && a.media.board.owner().is_some()
    });
    let first = a.tab_id;
    // A temporary room has no saved entry, but its privacy overrides still apply.
    a.local.notices.previews = Some(true);
    a.open_tab(Tab::Notifications);
    for _ in 0..3 {
        paint(&ctx, &mut a, vec![]);
    }
    let rows = a.preferences.nav.notices.as_deref().unwrap();
    assert!(
        rows.iter()
            .any(|(title, n)| title == "Večery" && n.previews == Some(true))
    );
    a.close_tabs();
    a.local.notices = Default::default();
    a.media.board = Default::default();
    a.find.live_only = true;
    a.open_tab(Tab::Room);
    a.preferences.editor.section = personal::Section::Shared;
    for _ in 0..4 {
        paint(&ctx, &mut a, vec![]);
    }
    a.find.rooms.nickname = "Rozpracovaná změna".into();
    for _ in 0..3 {
        paint(&ctx, &mut a, vec![]);
    }
    click_label(&ctx, &mut a, "Připravit novou spravovanou místnost…");
    assert_eq!(a.preferences.tab, Some(Tab::Room));
    assert_eq!(a.find.rooms.nickname, "Rozpracovaná změna");
    a.find.rooms.nickname = a.name.clone();
    for _ in 0..3 {
        paint(&ctx, &mut a, vec![]);
    }
    click_label(&ctx, &mut a, "Připravit novou spravovanou místnost…");
    assert!(a.hub.parked().any(|room| room.id == first));
    assert!(a.ticket.is_empty() && a.session.is_none());
    assert_eq!(a.find.title, "Večery");
    assert!(a.find.ephemeral && a.find.live_only && !a.find.public);
}

#[test]
fn compact_profile_opens_above_the_footer_and_can_edit_the_room_profile() {
    let ctx = Context::default();
    let mut app = BitWave {
        me: Some(1),
        name: "Eva".into(),
        ..Default::default()
    };
    app.room.join(1, app.name.clone()).unwrap();
    app.hub.members_hidden = true;
    paint(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Online");
    paint(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Upravit profil");
    assert_eq!(app.preferences.tab, Some(Tab::Room));
    assert!(matches!(
        app.preferences.editor.section,
        personal::Section::Badge
    ));
}

#[test]
fn fluent_voice_panel_and_compact_bar_alternate_without_losing_the_draft() {
    let ctx = Context::default();
    let mut a = BitWave {
        me: Some(1),
        name: "Tomáš".into(),
        draft: "potom".into(),
        ..Default::default()
    };
    a.room.join(1, "Tomáš".into()).unwrap();
    a.find.title = "Výpravy".into();
    a.find.ephemeral = true;
    activate(Appearance {
        scheme: Scheme::Fluent,
        ..Default::default()
    });
    let screen = rect(0., 0., 1040., 680.);
    assert!(a.room_layout(screen).members.is_none());
    assert!(a.room_layout(rect(0., 0., 1200., 680.)).members.is_some());
    a.hub.members_shown = true;
    assert!(a.room_layout(rect(0., 0., 999., 680.)).members.is_none());
    let out = render(&ctx, &mut a, vec![]);
    assert!(has_label(&out, "Hlasový chat"));
    let profile_x = |out: &FullOutput| {
        out.shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == "Online" => Some(t.pos.x),
            _ => None,
        }).expect("visible profile status")
    };
    let docked_x = profile_x(&out);
    let members = a.room_layout(screen).members.unwrap();
    click(&ctx, &mut a, members.right() - 22., members.top() + 28.);
    assert!(a.hub.members_hidden);
    let out = render(&ctx, &mut a, vec![]);
    assert!(!has_label(&out, "Hlasový chat"));
    assert!(profile_x(&out) < docked_x);
    let toggle = room_layout::Header::fluent(a.room_layout(screen).main, false, false).toggle;
    click_control(&ctx, &mut a, toggle);
    assert!(a.hub.members_shown && !a.hub.members_hidden);
    let out = render(&ctx, &mut a, vec![]);
    assert!(has_label(&out, "Hlasový chat"));
    let menu = room_layout::Header::fluent(a.room_layout(screen).main, false, true).chevron;
    click_control(&ctx, &mut a, menu);
    paint(&ctx, &mut a, vec![]);
    click_label(&ctx, &mut a, "Nastavení místnosti");
    assert_eq!(a.preferences.tab, Some(Tab::Room));
    assert_eq!(a.draft, "potom");
    activate(Appearance {
        scheme: Scheme::Emerald,
        ..Default::default()
    });
}

#[test]
#[ignore = "Uses a silent Windows output device, no microphone"]
fn fluent_voice_panel_ends_a_parked_muted_call() {
    let ctx = Context::default();
    let mut a = BitWave::default();
    activate(Appearance {
        scheme: Scheme::Fluent,
        ..Default::default()
    });
    a.hub.members_shown = true;
    a.voice_settings.set_silent(true);
    a.alerts.prefs.volume = 0;
    let create = |app: &mut BitWave, name: &str| {
        app.name = name.into();
        app.find.title = name.into();
        app.session = Some(Session::start(name.into(), None));
        until(&ctx, app, |app| app.in_room() && !app.ticket.is_empty());
        paint(&ctx, app, vec![]);
    };
    create(&mut a, "První");
    let first = a.tab_id;
    click(&ctx, &mut a, 880., 636.);
    assert!(a.call.is_some(), "{}", a.error);
    assert!(!a.active_mic());
    a.add_room();
    create(&mut a, "Druhá");
    let second = a.tab_id;
    assert_ne!(first, second);
    assert!(a.hub.owner_has_call());
    assert!(!a.active_mic());
    // Expanded navigation must not intercept the first click in the docked
    // roster. The parked call can be ended without switching rooms.
    a.hub.sidebar.sections_expanded = true;
    paint(&ctx, &mut a, vec![]);
    let out = render(&ctx, &mut a, vec![]);
    assert!(has_label(&out, "Navigace"));
    click(&ctx, &mut a, 996., 636.);
    assert!(!a.hub.sidebar.sections_expanded);
    assert!(!a.remote_media());
    assert_eq!(a.tab_id, second);
    assert!(a.in_room());
    assert!(a.hub.parked().any(|room| room.id == first && !room.calling));
    assert!(a.voice_settings.silent());
    activate(Appearance {
        scheme: Scheme::Emerald,
        ..Default::default()
    });
}

#[test]
fn aurora_wave_joins_the_caption_and_list_and_skips_hidden_surfaces() {
    let ctx = Context::default();
    let mut a = BitWave {
        me: Some(1),
        ..Default::default()
    };
    a.room.join(1, "Eva".into()).unwrap();
    let draw = |a: &mut BitWave, width: f32| {
        let out = ctx.run(
            RawInput {
                screen_rect: Some(rect(0., 0., width, 666.)),
                ..Default::default()
            },
            |ctx| {
                a.apply_appearance(ctx);
                a.test_caption(ctx);
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| desktop(ui, a));
            },
        );
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Mesh(mesh) if mesh.vertices.len() > 6000 => Some((s.clip_rect, mesh)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    for (width, edge) in [(1040., 264.), (1200., 296.), (1440., 316.)] {
        let parts = draw(&mut a, width);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].0, rect(60., 0., edge - 60., 36.));
        assert_eq!(parts[1].0, rect(60., 36., edge - 60., 54.));
        assert!(std::sync::Arc::ptr_eq(&parts[0].1, &parts[1].1));
        let next = draw(&mut a, width);
        assert!(std::sync::Arc::ptr_eq(&parts[0].1, &next[0].1));
    }
    a.preferences.appearance.custom_title = false;
    let native = draw(&mut a, 1040.);
    assert_eq!(native.len(), 1);
    assert_eq!(native[0].0, rect(60., 0., 204., 54.));
    a.preferences.appearance.custom_title = true;
    a.hub.sidebar.collapsed = true;
    assert!(draw(&mut a, 1040.).is_empty());
    a.hub.sidebar.drawer = true;
    let _ = draw(&mut a, 860.);
    let drawer = draw(&mut a, 860.);
    assert_eq!(drawer.len(), 1);
    assert_eq!(drawer[0].0, rect(60., 36., 204., 54.));
    a.hub.sidebar.drawer = false;
    a.open_friends(true);
    for (width, edge) in [(860., 338.), (1040., 395.), (1280., 408.)] {
        let people = draw(&mut a, width);
        assert_eq!(people.len(), 2);
        assert_eq!(people[0].0, rect(60., 0., edge - 60., 36.));
        assert_eq!(people[1].0, rect(60., 36., edge - 60., 58.));
        assert!(std::sync::Arc::ptr_eq(&people[0].1, &people[1].1));
    }
    a.preferences.appearance.custom_title = false;
    let people = draw(&mut a, 860.);
    assert_eq!(people.len(), 1);
    assert_eq!(people[0].0, rect(60., 0., 278., 58.));
    a.preferences.appearance.custom_title = true;
    a.leave_people();
    a.me = None;
    let home = draw(&mut a, 860.);
    assert_eq!(home.len(), 2);
    assert_eq!(home[1].0, rect(60., 36., 278., 62.));
    assert!(std::sync::Arc::ptr_eq(&home[0].1, &home[1].1));
    a.preferences.appearance.acrylic = 0;
    assert!(draw(&mut a, 860.).is_empty());
    activate(Default::default());
}

#[test]
fn fluent_logo_opens_sections_without_dragging_or_removing_the_draft() {
    let ctx = Context::default();
    let mut a = BitWave {
        me: Some(1),
        draft: "Neodesláno".into(),
        ..Default::default()
    };
    a.room.join(1, "Tomáš".into()).unwrap();
    let frame = |a: &mut BitWave, events| {
        ctx.run(
            RawInput {
                screen_rect: Some(rect(0., 0., 860., 626.)),
                events,
                ..Default::default()
            },
            |ctx| {
                a.apply_appearance(ctx);
                a.test_caption(ctx);
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| desktop(ui, a));
            },
        )
    };
    let _ = frame(&mut a, vec![]);
    let at = pos2(30., 22.);
    for pressed in [true, false] {
        let out = frame(
            &mut a,
            vec![
                E::PointerMoved(at),
                E::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        assert!(!out.viewport_output.values().any(|v| {
            v.commands
                .iter()
                .any(|c| matches!(c, ViewportCommand::StartDrag))
        }));
    }
    assert!(a.hub.sidebar.sections_expanded && !a.room_shortcuts_enabled(&ctx));
    let _ = frame(&mut a, vec![]);
    let out = frame(&mut a, vec![]);
    assert!(has_label(&out, "Přátelé a zprávy"));
    assert!(!has_label(&out, "Soukromé zprávy"));
    let _ = frame(
        &mut a,
        vec![E::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(!a.hub.sidebar.sections_expanded);
    assert_eq!(a.draft, "Neodesláno");
    activate(Appearance {
        scheme: Scheme::Emerald,
        ..Default::default()
    });
}

#[test]
fn fluent_controls_stay_in_their_column_at_window_breakpoints() {
    for w in 860..=1920 {
        let area = rect(0., 36., w as f32, 590.);
        for collapsed in [false, true] {
            for hidden in [false, true] {
                let l = room_layout::RoomLayout::fluent(area, hidden, collapsed, false);
                assert_eq!(l.members.is_some(), w >= 1000 && !hidden);
                assert_eq!(
                    l.rail.width(),
                    if collapsed || w < 1000 {
                        60.
                    } else if w < 1200 {
                        264.
                    } else if w < 1440 {
                        296.
                    } else {
                        316.
                    }
                );
                assert_eq!(l.rail.right(), l.main.left());
                assert!(l.main.width() >= 516.);
                assert!(l.rail.height() >= 416.);
                for unread in [false, true] {
                    let h = room_layout::Header::fluent(l.main, unread, l.members.is_some());
                    let mut controls =
                        vec![h.title, h.security, h.search, h.pins, h.files, h.chevron];
                    if unread {
                        controls.push(h.unread);
                    }
                    if l.members.is_none() {
                        controls.push(h.toggle);
                    }
                    for (i, r) in controls.iter().enumerate() {
                        assert!(l.main.contains_rect(*r));
                        assert!(!controls[..i].iter().any(|o| o.intersects(*r)));
                    }
                }
            }
        }
    }
}

#[test]
fn other_pages_and_dialogs_block_room_keys_during_remote_video() {
    let ctx = Context::default();
    let mut app = BitWave {
        me: Some(1),
        ..Default::default()
    };
    app.find.ephemeral = true;
    app.room.join(1, "Eva".into()).unwrap();
    app.room.join(2, "Jan".into()).unwrap();
    app.room.sharing = Some(2);
    app.texture = Some(crate::av1::Texture::stub());
    for (friends, settings) in [(true, None), (false, Some(Tab::Voice)), (false, None)] {
        app.social.open = friends;
        app.preferences.tab = settings;
        for (key, modifiers) in [(Key::F11, Modifiers::NONE), (Key::F, Modifiers::CTRL)] {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 1040., 680.)),
                    modifiers,
                    events: [true, false]
                        .into_iter()
                        .map(|pressed| E::Key {
                            key,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers,
                        })
                        .collect(),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        desktop(ui, &mut app);
                    });
                },
            );
        }
        let allowed = !friends && settings.is_none();
        assert_eq!(app.view.fullscreen, allowed);
        assert_eq!(app.media.search.open, allowed);
    }
}

#[test]
fn failed_rename_keeps_error_and_draft_in_room_settings() {
    let mut app = BitWave {
        name: "Eva".into(),
        ..Default::default()
    };
    app.find.ephemeral = true;
    app.find.title = "Klub".into();
    app.preferences.tab = Some(Tab::Room);
    app.prepare_room();
    app.preferences.editor.section = personal::Section::Badge;
    app.find.rooms.nickname = "Ema".into();
    // With no session the rename cannot be queued.
    app.save_room_options();
    assert_eq!(app.preferences.tab, Some(Tab::Room));
    assert_eq!(app.find.rooms.nickname, "Ema");
    assert!(
        app.preferences
            .editor
            .error
            .as_deref()
            .unwrap()
            .contains("přezdívky")
    );
    assert!(app.error.is_empty());
    app.prepare_room();
    assert!(app.preferences.editor.error.is_none());
}

#[test]
fn viewer_drag_tabs_unread_and_return_keep_draft_and_texture() {
    let ctx = Context::default();
    let mut app = BitWave {
        me: Some(1),
        draft: "Rozepsaná odpověď".into(),
        ..Default::default()
    };
    app.find.ephemeral = true;
    app.room.join(1, "Eva".into()).unwrap();
    app.room.join(2, "Jan".into()).unwrap();
    app.room.sharing = Some(2);
    app.texture = Some(crate::av1::Texture::stub());
    app.hub.sidebar.collapsed = true;
    app.add(Some((2, "Jan".into())), "Příchozí zpráva".into());
    app.add(Some((1, "Eva".into())), "Moje zpráva".into());
    let out = render(&ctx, &mut app, vec![]);
    let position = |label: &str| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == label => Some(t.pos.x),
                _ => None,
            })
            .unwrap_or_else(|| panic!("Chybí {label}"))
    };
    assert!(position("Příchozí zpráva") > 740.);
    assert!(position("Moje zpráva") > position("Příchozí zpráva"));
    let start = pos2(740., 300.);
    let end = pos2(666., 300.);
    let pointer = |pos, pressed| E::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    paint(&ctx, &mut app, vec![E::PointerMoved(start)]);
    paint(&ctx, &mut app, vec![pointer(start, true)]);
    paint(&ctx, &mut app, vec![E::PointerMoved(end)]);
    assert_eq!(app.local.viewer_width, None);
    paint(&ctx, &mut app, vec![pointer(end, false)]);
    assert_eq!(app.local.viewer_width, Some(370));
    click_label(&ctx, &mut app, "Členové");
    assert!(app.view.viewer.members && !app.chat_visible());
    click_label(&ctx, &mut app, "Chat");
    assert!(!app.view.viewer.members);
    click(&ctx, &mut app, 1018., 24.);
    assert!(app.expanded && !app.chat_visible());
    app.alerts.set_unread(3);
    click_label(&ctx, &mut app, "Chat · 3");
    assert!(!app.expanded);
    click_label(&ctx, &mut app, "Místnost");
    assert!(!app.watching() && app.hub.sidebar.collapsed);
    assert!(app.texture.is_some());
    assert_eq!(app.draft, "Rozepsaná odpověď");
    assert_eq!(app.local.viewer_width, Some(370));
}

#[test]
fn viewer_fullscreen_and_share_end() {
    let ctx = Context::default();
    let mut app = BitWave {
        me: Some(1),
        ..Default::default()
    };
    app.room.join(1, "Tomáš".into()).unwrap();
    app.room.join(2, "Klára".into()).unwrap();
    app.room.sharing = Some(2);
    app.texture = Some(crate::av1::Texture::stub());
    paint(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Celá obrazovka");
    assert!(app.view.fullscreen);
    let mut next = app.room.clone();
    next.sharing = None;
    app.state(next);
    assert!(!app.view.fullscreen && app.texture.is_none());
}
fn click_fader(ctx: &Context, app: &mut BitWave, title: &str, x: f32) {
    let y = render(ctx, app, vec![])
        .shapes
        .into_iter()
        .find_map(|s| match s.shape {
            Shape::Text(t) if t.galley.text() == title => Some(t.pos.y + t.galley.size().y * 0.5),
            _ => None,
        })
        .expect("visible audio fader");
    click(ctx, app, x, y);
}
#[test]
fn sound_dialog_changes_filters_without_opening_a_mic() {
    use crate::audio::{Noise, Settings};
    let ctx = Context::default();
    let mut app = BitWave {
        me: Some(1),
        ..Default::default()
    };
    app.room.join(1, "Eva".into()).unwrap();
    paint(&ctx, &mut app, vec![]);
    click(&ctx, &mut app, 188., 654.);
    assert_eq!(app.preferences.tab, Some(Tab::General));
    for _ in 0..4 {
        paint(&ctx, &mut app, vec![]);
    }
    click_label(&ctx, &mut app, "Zvuk");
    click_label(&ctx, &mut app, "AI · RNNoise");
    assert_eq!(app.voice_settings.get().noise, Noise::Neural);
    click_label(&ctx, &mut app, "Silné");
    click_label(&ctx, &mut app, "Potlačit ozvěnu");
    click_label(&ctx, &mut app, "Omezit hlasité špičky a lupnutí");
    click_fader(&ctx, &mut app, "Citlivost", 490.);
    click_fader(&ctx, &mut app, "Hlasitost", 767.);
    assert!(
        app.voice_settings
            .microphone
            .load(std::sync::atomic::Ordering::Relaxed)
            > 100
    );
    assert!(app.voice_settings.output_gain() < 0.6);
    let prefs = app.voice_settings.get();
    assert!(!prefs.echo && !prefs.peaks && prefs.noise == Noise::Strong);
    paint(
        &ctx,
        &mut app,
        vec![
            E::PointerMoved(pos2(552., 420.)),
            E::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0., -610.),
                modifiers: Modifiers::NONE,
            },
        ],
    );
    for _ in 0..14 {
        paint(&ctx, &mut app, vec![]);
    }
    click_label(&ctx, &mut app, "Automaticky vyrovnávat hlasitost");
    click_label(&ctx, &mut app, "Prostorový zvuk");
    {
        let mix = app.voice_settings.mix.lock().unwrap();
        assert!(!mix.automatic && mix.spatial);
    }
    click_label(&ctx, &mut app, "Obnovit výchozí");
    assert_eq!(
        *app.voice_settings.mix.lock().unwrap(),
        crate::audio::MixSettings::default()
    );
    assert!(app.voice_settings.get() == Settings::default());
    assert_eq!(app.voice_settings.output_gain(), 1.);
    assert_eq!(
        app.voice_settings
            .microphone
            .load(std::sync::atomic::Ordering::Relaxed),
        100
    );
    click(&ctx, &mut app, 912., 630.);
    assert!(app.preferences.tab.is_none() && app.call.is_none());
}

#[test]
fn switch_tabs_and_restart() -> anyhow::Result<()> {
    let ctx = Context::default();
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("media.json");
    let mut app = BitWave {
        me: Some(1),
        ..Default::default()
    };
    app.read_media(path.clone());
    app.room.join(1, "Eva".into()).unwrap();
    paint(&ctx, &mut app, vec![]);
    click(&ctx, &mut app, 188., 654.);
    assert_eq!(app.preferences.tab, Some(Tab::General));
    for _ in 0..4 {
        paint(&ctx, &mut app, vec![]);
    }
    click_label(&ctx, &mut app, "Zvuk");
    click_fader(&ctx, &mut app, "Hlasitost", 767.);
    paint(&ctx, &mut app, vec![]);
    let volume = app.voice_settings.output_gain();
    assert!(volume < 0.6);
    click_label(&ctx, &mut app, "Sdílení obrazovky");
    assert_eq!(app.preferences.tab, Some(Tab::Sharing));
    paint(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "24");
    assert_eq!(app.quality.fps, 24);
    click_label(&ctx, &mut app, "Profil a GPU");
    click_label(&ctx, &mut app, "Hry");
    assert_eq!(app.quality.fps, 60);
    click_label(&ctx, &mut app, "Auto");
    assert_eq!(app.quality.fps, 24);
    for (label, tab) in [
        ("Chat a zprávy", Tab::Chat),
        ("Oznámení", Tab::Notifications),
        ("Klávesové zkratky", Tab::Shortcuts),
        ("Identita", Tab::Identity),
        ("Obecné", Tab::General),
        ("Síť a připojení", Tab::Network),
        ("Úložiště", Tab::Storage),
        ("Zabezpečení", Tab::Security),
        ("Aktualizace", Tab::Updates),
        ("Vzhled", Tab::Look),
        ("Logování", Tab::Logging),
        ("Výkon videa", Tab::Performance),
    ] {
        click_label(&ctx, &mut app, label);
        assert_eq!(app.preferences.tab, Some(tab));
        if tab == Tab::Logging {
            click_label(&ctx, &mut app, "Spuštění");
            paint(&ctx, &mut app, vec![]);
            click_label(&ctx, &mut app, "Chat a soubory");
            assert!(has_label(&render(&ctx, &mut app, vec![]), "Chat a soubory"));
            click_label(&ctx, &mut app, "Chat a soubory");
            paint(&ctx, &mut app, vec![]);
            click_label(&ctx, &mut app, "Spuštění");
            assert!(has_label(&render(&ctx, &mut app, vec![]), "Spuštění"));
        }
        paint(&ctx, &mut app, vec![]);
    }
    assert!(has_label(&render(&ctx, &mut app, vec![]), "Fronta GPU"));
    click_label(&ctx, &mut app, "Nízká latence");
    assert_eq!(app.preferences.queue, crate::metrics::QueueMode::Latency);
    click(&ctx, &mut app, 912., 630.);
    assert!(app.preferences.tab.is_none());
    drop(app);
    let mut next = BitWave::default();
    next.read_media(path);
    assert_eq!(next.quality.fps, 24);
    assert_eq!(next.preferences.queue, crate::metrics::QueueMode::Latency);
    assert_eq!(next.voice_settings.output_gain(), volume);
    Ok(())
}

fn has_label(out: &FullOutput, label: &str) -> bool {
    out.shapes
        .iter()
        .any(|entry| matches!(&entry.shape,Shape::Text(t) if t.galley.text()==label))
}

#[test]
fn room_settings_have_their_own_window_and_actions() {
    let ctx = Context::default();
    let mut app = BitWave {
        me: Some(1),
        name: "Eva".into(),
        ..Default::default()
    };
    app.room.join(1, app.name.clone()).unwrap();
    app.find.title = "Deskové hry".into();
    app.find.ephemeral = true;
    paint(&ctx, &mut app, vec![]);
    room_action(&ctx, &mut app, "Nastavení místnosti");
    assert_eq!(app.preferences.tab, Some(Tab::Room));
    for _ in 0..3 {
        paint(&ctx, &mut app, vec![]);
    }
    let out = render(&ctx, &mut app, vec![]);
    for label in [
        "Nastavení místnosti",
        "Deskové hry",
        "Místnost v mém seznamu",
        "Uložit",
        "Zahodit změny",
    ] {
        assert!(has_label(&out, label), "Missing {label}");
    }
    for label in [
        "KOMUNIKACE",
        "APLIKACE",
        "Oznámení a pohyb",
        "Klávesové zkratky",
    ] {
        assert!(!has_label(&out, label), "Unexpected {label}");
    }
    click_label(&ctx, &mut app, "Jméno a avatar");
    assert!(has_label(
        &render(&ctx, &mut app, vec![]),
        "Moje jméno a avatar"
    ));
    app.find.rooms.nickname = "Jiná přezdívka".into();
    click_label(&ctx, &mut app, "Zahodit změny");
    assert_eq!(app.find.rooms.nickname, "Jiná přezdívka");
    paint(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Ano, zahodit");
    assert_eq!(app.find.rooms.nickname, "Eva");
    click_label(&ctx, &mut app, "Zveřejnit");
    assert_eq!(app.preferences.tab, Some(Tab::Room));
    click_label(&ctx, &mut app, "Seznam a připojení");
    click_label(&ctx, &mut app, "Uložit");
    assert_eq!(app.preferences.tab, Some(Tab::Room));
    app.request_room_action(room_settings::Action::Close);
    assert!(app.preferences.tab.is_none());
    paint(&ctx, &mut app, vec![]);
    click(&ctx, &mut app, 188., 654.);
    for _ in 0..3 {
        paint(&ctx, &mut app, vec![]);
    }
    let out = render(&ctx, &mut app, vec![]);
    assert!(has_label(&out, "KOMUNIKACE"));
    assert!(!has_label(&out, "Místnost") && !has_label(&out, "Nastavení místnosti"));
}

#[test]
fn room_settings_fit_minimum_window_and_close_on_leave() {
    let ctx = Context::default();
    let mut app = BitWave {
        me: Some(1),
        name: "Eva".into(),
        ..Default::default()
    };
    app.room.join(1, app.name.clone()).unwrap();
    app.find.title = "Páteční večery".into();
    app.open_tab(Tab::Room);
    let frame = |app: &mut BitWave| {
        ctx.run(
            RawInput {
                screen_rect: Some(rect(0., 0., 860., 590.)),
                ..Default::default()
            },
            |ctx| app.settings_window(ctx),
        )
    };
    for _ in 0..3 {
        frame(&mut app);
    }
    let output = frame(&mut app);
    for label in [
        "Nastavení místnosti",
        "Páteční večery",
        "Zahodit změny",
        "Uložit",
    ] {
        let visible = output.shapes.iter().any(|s| {
            if let Shape::Text(t) = &s.shape
                && t.galley.text() == label
            {
                return s
                    .clip_rect
                    .intersect(ctx.content_rect())
                    .expand(1.)
                    .contains_rect(Rect::from_min_size(t.pos, t.galley.size()));
            }
            false
        });
        assert!(visible, "Clipped {label}");
    }
    app.room.leave(1);
    frame(&mut app);
    assert!(app.preferences.tab.is_none());
}

#[test]
fn settings_lobby_has_no_room_and_closes_from_header() {
    let ctx = Context::default();
    let mut app = BitWave::default();
    app.open_tab(Tab::Shortcuts);
    for _ in 0..5 {
        paint(&ctx, &mut app, vec![]);
    }
    let output = render(&ctx, &mut app, vec![]);
    assert!(!has_label(&output, "Místnost"));
    click_label(&ctx, &mut app, "Zabezpečení");
    assert_eq!(app.preferences.tab, Some(Tab::Security));
    click_label(&ctx, &mut app, "Úložiště");
    assert_eq!(app.preferences.tab, Some(Tab::Storage));
    click(&ctx, &mut app, 968., 56.);
    assert!(app.preferences.tab.is_none());
}

#[test]
fn home_saved_room_context_and_more_share_actions_without_joining() {
    use crate::net::history::{History, Saved};

    activate(Appearance {
        scheme: Scheme::Fluent,
        ..Default::default()
    });
    let ctx = Context::default();
    let mut app = BitWave::default();
    app.find.history = Some(History::default());
    app.find.saved().entries.push(Saved {
        title: "Klub".into(),
        code: crate::net::test_home_room(),
        ..Default::default()
    });
    let split = rooms::lobby_width(1040.);
    paint(&ctx, &mut app, vec![]);
    let point = render(&ctx, &mut app, vec![])
        .shapes
        .into_iter()
        .find_map(|s| match s.shape {
            Shape::Text(t) if t.galley.text() == "Klub" && t.pos.x < split => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            _ => None,
        })
        .expect("saved room in the Home sidebar");
    let check_menu = |app: &mut BitWave| {
        paint(&ctx, app, vec![E::PointerGone]);
        let out = render(&ctx, app, vec![]);
        for label in [
            "Nastavení místnosti",
            "Přidat k oblíbeným",
            "Spravovat složky…",
            "Zálohovat místnost",
            "Smazat z tohoto zařízení…",
        ] {
            assert!(has_label(&out, label), "missing {label}");
        }
        assert!(app.session.is_none() && app.preferences.tab.is_none());
        assert!(!has_label(&out, "Opustit místnost"));
    };
    paint(&ctx, &mut app, vec![E::PointerMoved(point)]);
    for pressed in [true, false] {
        paint(
            &ctx,
            &mut app,
            vec![E::PointerButton {
                pos: point,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }],
        );
    }
    check_menu(&mut app);
    paint(
        &ctx,
        &mut app,
        vec![E::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    let home = render(&ctx, &mut app, vec![]);
    assert!(!has_label(&home, "Zálohovat místnost"));
    assert!(has_label(&home, "Pokračovat") && app.session.is_none());
    // Fluent row ends 14pt inside the panel, plus a 7pt scrollbar gutter.
    click(&ctx, &mut app, split - 14. - 7. - 17., point.y);
    check_menu(&mut app);
    click_label(&ctx, &mut app, "Nastavení místnosti");
    assert_eq!(app.preferences.tab, Some(Tab::Room));
    assert_eq!(app.preferences.editor.detached.as_ref().unwrap().1, "Klub");
    assert!(app.session.is_none() && !app.find.saved().entries[0].pinned);
    app.close_tabs();
    paint(&ctx, &mut app, vec![]);
    click(&ctx, &mut app, split - 14. - 7. - 17., point.y);
    check_menu(&mut app);
    click_label(&ctx, &mut app, "Smazat z tohoto zařízení…");
    paint(&ctx, &mut app, vec![]);
    let dialog = render(&ctx, &mut app, vec![]);
    assert!(has_label(&dialog, "Smazat „Klub“ z tohoto zařízení?"));
    assert!(!has_label(&dialog, "Místnost se odpojí."));
    click_label(&ctx, &mut app, "Smazat místní kopii");
    assert!(app.session.is_none() && app.find.saved().entries.is_empty());
    activate(Appearance {
        scheme: Scheme::Emerald,
        ..Default::default()
    });
}

#[test]
fn home_return_with_saved_room_offers_nickname_before_connecting() {
    let ctx = Context::default();
    let mut app = BitWave::default();
    app.find.history = Some(Default::default());
    app.find.saved().entries.push(crate::net::history::Saved {
        title: "Uložená zkouška".into(),
        code: crate::net::test_home_room(),
        ..Default::default()
    });
    let home = render(&ctx, &mut app, vec![]);
    assert!(has_label(&home, "Pokračovat") && !has_label(&home, "Vítej v BitWave"));
    click_label(&ctx, &mut app, "Uložená zkouška");
    assert!(has_label(
        &render(&ctx, &mut app, vec![]),
        "Zadej přezdívku (1 až 24 znaků)."
    ));
    assert!(app.find.browser.is_none() && app.session.is_none());
    click_label(&ctx, &mut app, "Domů");
    assert!(has_label(&render(&ctx, &mut app, vec![]), "Pokračovat"));
}

#[test]
fn home_preserves_private_drafts_and_rejects_bad_codes() {
    let ctx = Context::default();
    let mut app = BitWave::default();
    app.find.history = Some(Default::default());
    assert!(has_label(
        &render(&ctx, &mut app, vec![]),
        "Vítej v BitWave"
    ));
    click_label(&ctx, &mut app, "Vytvořit místnost");
    paint(&ctx, &mut app, vec![]);
    app.find.title = "Deskové hry".into();
    app.name = "Jan".into();
    app.find.live_only = true;
    app.access.enabled = true;
    click_label(&ctx, &mut app, "Mám pozvánku");
    paint(&ctx, &mut app, vec![]);
    assert!(!app.access.enabled && app.join);
    app.name = "Janek".into();
    app.invite = "abc".into();
    assert!(has_label(
        &render(&ctx, &mut app, vec![]),
        "Neplatný formát pozvánky. Vlož celý kód."
    ));
    click(&ctx, &mut app, 740., 470.);
    assert!(app.session.is_none() && app.find.browser.is_none());
    click_label(&ctx, &mut app, "Vytvořit");
    assert_eq!(app.name, "Jan");
    assert_eq!(app.find.title, "Deskové hry");
    assert!(app.access.enabled && app.find.live_only && !app.join);
    click_label(&ctx, &mut app, "Domů");
    click_label(&ctx, &mut app, "Mám pozvánku");
    paint(&ctx, &mut app, vec![]);
    assert_eq!(app.name, "Janek");
    assert_eq!(app.invite, "abc");
}

#[test]
fn lobby_privacy_options_and_settings() {
    let ctx = Context::default();
    let mut app = BitWave::default();
    app.find.history = Some(Default::default());
    click_label(&ctx, &mut app, "Vytvořit místnost");
    paint(&ctx, &mut app, vec![]);
    assert!(!app.find.public);
    click(&ctx, &mut app, 921., 362.);
    app.name = "Eva".into();
    app.find.title = "Veřejná zkouška".into();
    click(&ctx, &mut app, 680., 572.);
    assert!(app.session.is_none() && app.find.live_only);
    click_label(&ctx, &mut app, "Celá historie");
    assert!(!app.find.live_only);
    app.find.title.clear();
    click(&ctx, &mut app, 680., 572.);
    assert!(
        has_label(
            &render(&ctx, &mut app, vec![]),
            "Zadej veřejný název (1 až 24 znaků)."
        ) && app.session.is_none()
    );
    click(&ctx, &mut app, 605., 362.);
    assert!(!app.find.public);
    click(&ctx, &mut app, 921., 362.);
    click_label(&ctx, &mut app, "Jen nové zprávy");
    click(&ctx, &mut app, 921., 464.);
    assert!(app.find.public && app.find.live_only && app.find.ephemeral);
    click(&ctx, &mut app, 573., 139.);
    assert!(app.find.public);
    click(&ctx, &mut app, 510., 572.);
    assert!(
        has_label(
            &render(&ctx, &mut app, vec![]),
            "Zadej veřejný název (1 až 24 znaků)."
        ) && app.session.is_none()
    );
    click(&ctx, &mut app, 188., 636.);
    assert_eq!(app.preferences.tab, Some(Tab::General));
    app.close_tabs();
    assert!(app.find.public && app.find.live_only && app.find.ephemeral);
}
#[test]
fn compact_lobby_and_chat_keep_controls_accessible() {
    let ctx = Context::default();
    let mut app = BitWave::default();
    let frame = |app: &mut BitWave, events| {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(rect(0., 0., 860., 590.)),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let r = ui.max_rect();
                    desktop(ui, app);
                    assert!(
                        ui.min_rect().right() <= r.right() + 1.
                            && ui.min_rect().bottom() <= r.bottom() + 1.
                    );
                });
                app.settings_window(ctx);
            },
        );
    };
    let activate = |app: &mut BitWave, pos| {
        frame(app, vec![]);
        for pressed in [true, false] {
            frame(
                app,
                vec![
                    E::PointerMoved(pos),
                    E::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
    };
    app.find.history = Some(Default::default());
    activate(&mut app, pos2(600., 292.));
    activate(&mut app, pos2(793., 317.));
    assert!(app.find.public);
    activate(&mut app, pos2(595., 94.));
    assert!(app.join);
    app.me = Some(1);
    app.find.title = "Dlouhý název pro zkoušku".into();
    for n in 1..=10 {
        app.room.join(n, format!("Člen číslo {n}")).unwrap();
    }
    let layout = room_layout::RoomLayout::new(rect(0., 0., 860., 538.), true, false);
    let controls = room_layout::Header::new(layout.main, false);
    activate(&mut app, controls.toggle.center());
    assert!(app.members_drawer && !app.hub.members_shown);
    frame(&mut app, vec![]);
    activate(&mut app, pos2(832., 36.));
    assert!(!app.members_drawer && !app.hub.members_hidden);
    activate(&mut app, pos2(188., 564.));
    assert_eq!(app.preferences.tab, Some(Tab::General));
    app.close_tabs();
}

#[test]
fn password_room_create_and_unlock_using_dialog() {
    let a = Context::default();
    let b = Context::default();
    let mut host = BitWave {
        name: "Matěj".into(),
        ..Default::default()
    };
    let mut guest = BitWave {
        name: "Klára".into(),
        ..Default::default()
    };
    host.find.history = Some(Default::default());
    host.find.ephemeral = true;
    let pass = "Dlouhá věta pro test 53";
    paint(&a, &mut host, vec![]);
    click_label(&a, &mut host, "Vytvořit místnost");
    paint(&a, &mut host, vec![]);
    click_label(&a, &mut host, "Vyžadovat heslo");
    assert!(host.access.enabled);
    click(&a, &mut host, 850., 362.);
    assert!(host.find.public && !host.access.enabled);
    click(&a, &mut host, 640., 362.);
    assert!(!host.find.public && host.access.enabled);
    click(&a, &mut host, 740., 572.);
    for _ in 0..4 {
        paint(&a, &mut host, vec![]);
    }
    assert!(host.session.is_none());
    click(&a, &mut host, 400., 303.);
    paint(&a, &mut host, vec![E::Text(pass.into())]);
    click(&a, &mut host, 620., 489.);
    assert!(host.session.is_none());
    click(&a, &mut host, 430., 365.);
    paint(&a, &mut host, vec![E::Text(pass.into())]);
    click(&a, &mut host, 620., 489.);
    until(&a, &mut host, |app| app.me.is_some());
    assert!(crate::net::protected(&host.ticket));
    let code = host
        .session
        .as_ref()
        .unwrap()
        .invitation(&host.ticket)
        .unwrap();
    assert!(crate::net::needs_password(&code));
    assert_ne!(code, host.ticket);
    assert!(host.find.saved().entries.is_empty());
    paint(&b, &mut guest, vec![]);
    guest.find.history = Some(Default::default());
    click_label(&b, &mut guest, "Mám pozvánku");
    paint(&b, &mut guest, vec![]);
    click(&b, &mut guest, 670., 310.);
    paint(&b, &mut guest, vec![E::Paste(code.clone())]);
    click(&b, &mut guest, 740., 470.);
    for _ in 0..4 {
        paint(&b, &mut guest, vec![]);
    }
    assert!(guest.session.is_none());
    click(&b, &mut guest, 430., 346.);
    paint(
        &b,
        &mut guest,
        vec![E::Text("Nesprávné heslo pro test".into())],
    );
    click(&b, &mut guest, 620., 445.);
    until(&b, &mut guest, |app| {
        app.session.is_none() && !app.error.is_empty()
    });
    assert!(guest.error.contains("Nesprávné heslo"));
    assert!(guest.find.saved().entries.is_empty());
    assert_eq!(guest.invite, code);
    click(&b, &mut guest, 740., 470.);
    for _ in 0..4 {
        paint(&b, &mut guest, vec![]);
    }
    click(&b, &mut guest, 430., 346.);
    paint(&b, &mut guest, vec![E::Text(pass.into())]);
    click(&b, &mut guest, 620., 445.);
    until(&b, &mut guest, |app| app.room.members.len() == 2);
    assert_eq!(host.ticket, guest.ticket);
    assert!(!guest.find.public);
    assert!(crate::net::remembered(&code, &guest.find.saved().entries).is_some());
    guest.reset(String::new());
    guest.submit_room();
    assert!(guest.session.is_some());
    until(&b, &mut guest, |app| app.me.is_some());
    assert_eq!(host.ticket, guest.ticket);
}

#[test]
fn preview_does_not_enable_drift_or_survive_leaving_its_tab() {
    let ctx = Context::default();
    let mut app = BitWave::default();
    app.open_tab(Tab::Voice);
    app.preferences.nav.section = 1;
    for _ in 0..6 {
        paint(&ctx, &mut app, vec![]);
    }
    let previewing = app.effects.preview;
    click_label(
        &ctx,
        &mut app,
        if previewing {
            "Zastavit"
        } else {
            "Poslechnout"
        },
    );
    assert!(app.effects.preview && !app.alerts.prefs.drift);
    let previewing = app.effects.preview;
    click_label(
        &ctx,
        &mut app,
        if previewing {
            "Zastavit"
        } else {
            "Poslechnout"
        },
    );
    assert!(!app.effects.preview);
    let previewing = app.effects.preview;
    click_label(
        &ctx,
        &mut app,
        if previewing {
            "Zastavit"
        } else {
            "Poslechnout"
        },
    );
    assert!(app.effects.preview);
    app.open_tab(Tab::Shortcuts);
    assert!(!app.effects.preview && !app.alerts.prefs.drift);
    app.alerts.prefs.drift = true;
    app.sync_drift(&ctx);
    assert!(!app.drift_audible());
}

#[test]
fn shared_ambient_track_survives_room_volume_edit() {
    use crate::{
        audio::Soundscape,
        net::{
            custom::{Style, Value, fixture},
            history::ambience::Mode,
        },
    };
    let ctx = Context::default();
    let mut a = BitWave {
        name: "Eva".into(),
        session: Some(Session::start("Eva".into(), None)),
        ..Default::default()
    };
    until(&ctx, &mut a, |a| {
        a.in_room() && !a.ticket.is_empty() && a.media.board.owner().is_some()
    });
    a.media.board = std::sync::Arc::new(fixture(vec![Value::Style(Style {
        ambience: Some(Soundscape::Rainfall as u8),
        ..Default::default()
    })]));
    a.alerts.prefs.drift = true;
    a.alerts.prefs.soundscape = Soundscape::Drift;
    a.effects.choice.mode = Mode::Inherit;
    a.open_tab(Tab::Voice);
    a.preferences.nav.section = 1;
    for _ in 0..5 {
        paint(&ctx, &mut a, vec![]);
    }
    assert_eq!(a.playing_choice().track, Soundscape::Rainfall);
    let at = pos2(650., 432.);
    paint(&ctx, &mut a, vec![E::PointerMoved(at)]);
    click(&ctx, &mut a, at.x, at.y);
    assert_eq!(a.effects.choice.mode, Mode::Custom);
    assert!(a.playing_choice().volume > 50);
    assert_eq!(a.playing_choice().track, Soundscape::Rainfall);
    assert_eq!(a.global_choice().track, Soundscape::Drift);
    a.effects.choice.mode = Mode::Inherit;
    a.local.ignore_style = true;
    assert_eq!(a.playing_choice(), a.global_choice());
}

#[test]
fn ambient_picker_modes_volume_and_room_switch() {
    use crate::{audio::Soundscape, net::history::ambience::Mode};
    let ctx = Context::default();
    let mut app = BitWave {
        name: "Eva".into(),
        session: Some(Session::start("Eva".into(), None)),
        ..Default::default()
    };
    until(&ctx, &mut app, |a| a.in_room() && !a.ticket.is_empty());
    let saved = app.ticket.clone();
    app.open_tab(Tab::Voice);
    app.preferences.nav.section = 1;
    for _ in 0..5 {
        paint(&ctx, &mut app, vec![]);
    }
    assert_eq!(app.effects.choice.mode, Mode::Inherit);
    click_label(&ctx, &mut app, "Rainfall");
    assert_eq!(app.effects.choice.track, Soundscape::Rainfall);
    assert_eq!(app.effects.choice.mode, Mode::Custom);
    paint(&ctx, &mut app, vec![E::PointerMoved(pos2(650., 432.))]);
    click(&ctx, &mut app, 650., 432.);
    let chosen = app.playing_choice();
    assert!(chosen.volume > 50);
    assert_eq!(app.alerts.prefs.drift_volume, 28);
    click_label(&ctx, &mut app, "Ticho");
    assert_eq!(app.playing_choice().mode, Mode::Quiet);
    click_label(&ctx, &mut app, "Výchozí");
    assert_eq!(app.effects.choice.mode, Mode::Inherit);
    assert_eq!(app.playing_choice().track, Soundscape::Drift);
    click_label(&ctx, &mut app, "Vlastní");
    assert_eq!(app.playing_choice(), chosen);
    app.close_tabs();
    app.reset(String::new());
    app.load_ambience(&saved);
    assert_eq!(app.playing_choice(), chosen);
    app.find.ephemeral = true;
    app.load_ambience(&saved);
    assert_eq!(app.effects.choice.mode, Mode::Inherit);
    assert!(app.effects.room_key.is_none());
}

#[test]
fn personal_editor_menu_and_each_section_fit_and_reset() {
    use crate::net::history::ambience::Theme;
    let ctx = Context::default();
    let mut a = BitWave {
        me: Some(1),
        name: "Eva".into(),
        ..Default::default()
    };
    a.room.join(1, a.name.clone()).unwrap();
    a.find.ephemeral = true;
    a.find.title = "Deskové hry".into();
    paint(&ctx, &mut a, vec![]);
    room_action(&ctx, &mut a, "Nastavení místnosti");
    assert_eq!(a.preferences.tab, Some(Tab::Room));
    for _ in 0..3 {
        paint(&ctx, &mut a, vec![]);
    }
    for (tab, label) in [
        ("Hovor", "Hlas a poslech"),
        ("Video", "Sdílení obrazovky"),
        ("Zvukové pozadí", "Zvukové pozadí"),
        ("Oznámení", "Ztišit oznámení"),
        ("Můj vzhled", "Motiv chatu"),
    ] {
        click_label(&ctx, &mut a, tab);
        let output = render(&ctx, &mut a, vec![]);
        assert!(has_label(&output, label), "{label}");
    }
    click_label(&ctx, &mut a, "Změnit");
    click_label(&ctx, &mut a, "Oceán");
    assert_eq!(a.preferences.editor.draft.theme, Some(Theme::Ocean));
    assert_eq!(a.local.theme, None);
    click_label(&ctx, &mut a, "Obnovit výchozí na této kartě");
    assert_eq!(a.preferences.editor.draft.theme, None);
    click_label(&ctx, &mut a, "Změnit");
    click_label(&ctx, &mut a, "Grafit");
    click_label(&ctx, &mut a, "Uložit");
    assert_eq!(a.local.theme, Some(Theme::Graphite));
    assert_eq!(a.preferences.look.theme, Theme::Midnight);
}

#[test]
fn saved_room_gear_edits_without_joining_or_changing_global_values() {
    use crate::net::history::History;
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("rooms.dpapi");
    let ctx = Context::default();
    let mut a = BitWave {
        name: "Eva".into(),
        session: Some(Session::start("Eva".into(), None)),
        ..Default::default()
    };
    a.find.history = Some(History::open(path.clone()));
    until(&ctx, &mut a, |a| a.in_room() && !a.ticket.is_empty());
    let ticket = a.ticket.clone();
    a.find
        .saved()
        .remember(ticket.clone(), Some("Klub".into()), None);
    let mut b = BitWave::default();
    b.find.history = Some(History::open(path.clone()));
    for _ in 0..3 {
        paint(&ctx, &mut b, vec![]);
    }
    click(&ctx, &mut b, 261., 187.);
    assert!(b.preferences.editor.detached.is_some());
    assert!(b.session.is_none());
    b.preferences.editor.draft.fps = Some(30);
    b.preferences.editor.draft.audio.volume = Some(24);
    b.save_room_options();
    assert!(b.preferences.tab.is_none() && b.session.is_none());
    assert_eq!(b.local, Personal::default());
    b.find.history = Some(History::open(path));
    b.load_ambience(&ticket);
    assert_eq!(b.local.quality(b.quality).fps, 30);
    assert_eq!(b.quality.fps, 60);
    assert_eq!(b.local.audio.volume, Some(24));
    b.find.ephemeral = true;
    b.load_ambience(&ticket);
    assert_eq!(b.local, Personal::default());
}

#[test]
fn roster_breakpoints_and_video_focus_restore_the_user_choice() {
    let mut a = BitWave {
        me: Some(1),
        ..Default::default()
    };
    a.find.ephemeral = true;
    a.room.join(1, "Eva".into()).unwrap();
    let area = rect(0., 0., 1280., 678.);
    assert!(a.room_layout(area).members.is_none());
    a.room.join(2, "Klára".into()).unwrap();
    assert!(a.room_layout(area).members.is_some());
    assert!(a.room_layout(area.with_max_x(1279.)).members.is_none());
    a.hub.members_shown = true;
    a.hub.sidebar.collapsed = true;
    a.room.sharing = Some(2);
    a.expanded = true;
    let focused = a.room_layout(area);
    assert_eq!(focused.main, area);
    assert!(focused.members.is_none() && !focused.rail.is_positive());
    let ctx = Context::default();
    let _ = render(&ctx, &mut a, vec![]);
    let _ = render(
        &ctx,
        &mut a,
        vec![E::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(!a.expanded);
    let restored = a.room_layout(area.with_max_x(1040.));
    assert_eq!(restored.rail.width(), 64.);
    assert!(restored.members.is_some());
}

#[test]
fn quick_links_open_the_right_view_without_reading_the_room_behind_it() {
    for (label, expected) in [
        ("Přátelé a zprávy", "Zprávy"),
        ("Stahování", "Fronta je prázdná"),
    ] {
        let ctx = Context::default();
        let mut a = BitWave {
            me: Some(1),
            draft: "Koncept".into(),
            ..Default::default()
        };
        a.find.ephemeral = true;
        a.room.join(1, "Eva".into()).unwrap();
        a.alerts.focused = true;
        a.media.at_end = true;
        paint(&ctx, &mut a, vec![]);
        click_label(&ctx, &mut a, label);
        paint(&ctx, &mut a, vec![]);
        let out = render(&ctx, &mut a, vec![]);
        assert!(has_label(&out, expected), "{label}");
        assert!(!a.reading_chat());
        assert_eq!(a.draft, "Koncept");
    }
}

#[test]
fn appearance_changes_survive_restart_and_legacy_preferences() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("media.json");
    std::fs::write(&path, br#"{"volume":52,"rooms_collapsed":true}"#)?;
    let ctx = Context::default();
    let mut a = BitWave::default();
    a.read_media(path.clone());
    assert_eq!(a.preferences.appearance, Appearance::default());
    a.open_tab(Tab::Look);
    for _ in 0..4 {
        paint(&ctx, &mut a, vec![]);
    }
    assert!(a.preferences.appearance.animate_aurora);
    click_label(&ctx, &mut a, "Animovat záři");
    assert!(!a.preferences.appearance.animate_aurora);
    click_label(&ctx, &mut a, "Obnovit motiv");
    assert!(a.preferences.appearance.animate_aurora);
    assert!(!a.preferences.appearance.voice_wave);
    click_label(&ctx, &mut a, "Reagovat na hlas");
    assert!(a.preferences.appearance.voice_wave);
    click_label(&ctx, &mut a, "Animovat záři");
    click_label(&ctx, &mut a, "Ocean");
    assert_eq!(a.preferences.appearance.scheme, Scheme::Ocean);
    assert!(has_label(&render(&ctx, &mut a, vec![]), "Animovat záři"));
    assert!(!a.preferences.appearance.animate_aurora);
    click_label(&ctx, &mut a, "Vestavěné písmo");
    assert_eq!(a.preferences.appearance.typeface, Typeface::BuiltIn);
    click_label(&ctx, &mut a, "Vlastní barva zvýraznění");
    assert!(a.preferences.appearance.accent.is_some());
    click_label(&ctx, &mut a, "Navigace");
    click_label(&ctx, &mut a, "Titulková lišta BitWave");
    let expected = a.preferences.appearance;
    assert!(!expected.custom_title);
    assert!(!has_label(
        &render(&ctx, &mut a, vec![]),
        "Samostatný pruh oblíbených místností"
    ));
    click_label(&ctx, &mut a, "Chat");
    assert!(has_label(
        &render(&ctx, &mut a, vec![]),
        "Výchozí vzhled chatu"
    ));
    a.close_tabs();
    let mut b = BitWave::default();
    b.read_media(path);
    assert_eq!(b.preferences.appearance, expected);
    assert!(!b.preferences.appearance.animate_aurora);
    assert!(b.hub.sidebar.collapsed);
    assert_eq!(
        b.voice_settings
            .volume
            .load(std::sync::atomic::Ordering::Relaxed),
        52
    );
    Ok(())
}

#[test]
fn ctrl_k_works_on_home_and_in_chat_but_not_over_settings_or_during_lock() {
    let ctx = Context::default();
    let mut a = BitWave {
        draft: "Práce".to_owned(),
        ..Default::default()
    };
    let press = |a: &mut BitWave| {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(rect(0., 0., 860., 626.)),
                events: [true, false]
                    .into_iter()
                    .map(|pressed| E::Key {
                        key: Key::K,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::CTRL,
                    })
                    .collect(),
                modifiers: Modifiers::CTRL,
                ..Default::default()
            },
            |ctx| {
                a.test_caption(ctx);
                a.quick_shortcut(ctx);
            },
        );
    };
    a.preferences.tab = Some(Tab::Look);
    press(&mut a);
    assert!(!a.quick.open);
    a.preferences.tab = None;
    a.alerts.private = true;
    press(&mut a);
    assert!(!a.quick.open);
    a.alerts.private = false;
    press(&mut a);
    assert!(a.quick.open);
    a.quick.open = false;
    a.me = Some(1);
    a.room.join(1, "Eva".into()).unwrap();
    for custom in [true, false] {
        a.preferences.appearance.custom_title = custom;
        a.quick.open = false;
        press(&mut a);
        assert!(a.quick.open);
    }
    assert_eq!(a.draft, "Práce");
    a.lock_media();
    assert!(!a.quick.open);
}

#[test]
fn minimum_appearance_window_can_reveal_and_return_from_the_font_preview() {
    let ctx = Context::default();
    let mut a = BitWave::default();
    a.open_tab(Tab::Look);
    a.preferences.appearance.accent = Some([244, 91, 155]);
    a.preferences.appearance.message_size = 19;
    let frame = |a: &mut BitWave, events| {
        ctx.run(
            RawInput {
                screen_rect: Some(rect(0., 0., 860., 626.)),
                events,
                ..Default::default()
            },
            |ctx| {
                a.apply_appearance(ctx);
                a.test_caption(ctx);
                a.settings_window(ctx);
            },
        )
    };
    for _ in 0..4 {
        let _ = frame(&mut a, vec![]);
    }
    for (label, next) in [
        ("Ukázka písma ↓", "Nahoru ↑"),
        ("Nahoru ↑", "Ukázka písma ↓"),
    ] {
        let out = frame(&mut a, vec![]);
        let pos = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
                _ => None,
            })
            .expect("overflow navigation");
        let _ = frame(&mut a, vec![E::PointerMoved(pos)]);
        for pressed in [true, false] {
            let _ = frame(
                &mut a,
                vec![
                    E::PointerMoved(pos),
                    E::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        let out = frame(&mut a, vec![]);
        assert!(has_label(&out, next), "after {label}");
        assert_eq!(a.preferences.appearance.message_size, 19);
    }
    activate(Appearance {
        scheme: Scheme::Emerald,
        ..Default::default()
    });
}

#[test]
fn theme_and_font_can_change_with_a_live_caption_at_minimum_size() {
    let ctx = Context::default();
    let mut a = BitWave::default();
    a.open_tab(Tab::Look);
    for scheme in Scheme::ALL {
        let font = if scheme == Scheme::Ocean {
            Typeface::BuiltIn
        } else {
            Typeface::Windows
        };
        a.preferences.appearance = Appearance {
            scheme,
            typeface: font,
            message_size: 21,
            ..Default::default()
        };
        for _ in 0..4 {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 860., 626.)),
                    ..Default::default()
                },
                |ctx| {
                    a.apply_appearance(ctx);
                    a.test_caption(ctx);
                    a.settings_window(ctx);
                },
            );
        }
        assert_eq!(swatch(), a.preferences.appearance.paint());
        assert_eq!(ctx.style().visuals.panel_fill, swatch().bg);
        assert!(swatch().fluent);
        for width in [860., 1040., 1200., 1440.] {
            let area = rect(0., 36., width, 590.);
            let expected = room_layout::RoomLayout::fluent(area, width < 1200., false, false);
            let actual = a.room_layout(area);
            assert_eq!(actual.rail, expected.rail, "{scheme:?}");
            assert_eq!(actual.main, expected.main, "{scheme:?}");
            assert_eq!(actual.members, expected.members, "{scheme:?}");
        }
        let heading = ctx.style().text_styles[&TextStyle::Heading].family.clone();
        assert!(ctx.fonts(|f| f.definitions().families.contains_key(&heading)));
    }
    activate(Default::default());
}

#[test]
fn favorites_are_optional_and_keep_the_center_clear() {
    let mut a = BitWave::default();
    a.hub.members_shown = true;
    for width in [860., 1000., 1159., 1160., 1280., 1600., 2560.] {
        let area = rect(0., 36., width, 590.);
        for show in [true, false] {
            a.preferences.appearance.rail = show;
            let l = a.room_layout(area);
            assert_eq!(l.rail.width() >= 310., show && width >= 1160.);
            assert!(l.main.width() >= 596.);
            assert_eq!(l.rail.top(), 36.);
        }
    }
}

#[test]
fn settings_search_routes_and_security_guard_keep_or_discard_draft() {
    use settings_nav::Destination::*;
    let ctx = Context::default();
    let mut a = BitWave::default();
    a.open_tab(Tab::Security);
    for _ in 0..4 {
        paint(&ctx, &mut a, vec![]);
    }
    a.preferences.protection.pending.absence_minutes = 15;
    click_label(&ctx, &mut a, "Identita");
    for _ in 0..3 {
        paint(&ctx, &mut a, vec![]);
    }
    assert!(a.preferences.nav.pending.is_some());
    click_label(&ctx, &mut a, "Zůstat");
    assert!(a.preferences.protection.changed());
    assert_eq!(a.preferences.tab, Some(Tab::Security));
    a.guard_settings(Page(Tab::Identity, 2, ""));
    for _ in 0..3 {
        paint(&ctx, &mut a, vec![]);
    }
    click_label(&ctx, &mut a, "Zahodit");
    assert_eq!(a.preferences.tab, Some(Tab::Identity));
    assert!(has_label(
        &render(&ctx, &mut a, vec![]),
        "Připoj se k místnosti pro zobrazení jejích údajů."
    ));
    a.preferences.nav.query = "DIakritika".into();
    for _ in 0..3 {
        paint(&ctx, &mut a, vec![]);
    }
    click_label(&ctx, &mut a, "Chat a zprávy   ›   Pravopis a našeptávač");
    assert_eq!(a.preferences.tab, Some(Tab::Chat));
    assert_eq!(a.preferences.nav.section, 2);
    assert!(a.preferences.nav.query.is_empty());
    a.open_tab(Tab::Security);
    assert!(!a.preferences.protection.changed());
}
#[test]
fn settings_quality_draft_survives_loss_of_stream_without_applying() {
    let ctx = Context::default();
    let mut a = BitWave::default();
    a.open_tab(Tab::Sharing);
    a.preferences.nav.confirm_quality = true;
    let baseline = a.quality;
    a.draft_quality.fps = 24;
    for _ in 0..4 {
        paint(&ctx, &mut a, vec![]);
    }
    assert_eq!(a.quality, baseline);
    a.guard_settings(settings_nav::Destination::Close);
    assert!(a.preferences.nav.pending.is_some());
    assert_eq!(a.preferences.tab, Some(Tab::Sharing));
    assert_eq!(a.quality, baseline);
}
#[test]
fn room_settings_save_before_switch_never_publishes() {
    let ctx = Context::default();
    let mut a = studio_fixture(crate::net::custom::Slot::Style);
    use room_settings::Action::Page;
    a.request_room_action(Page(personal::Section::Video));
    a.preferences.editor.draft.fps = Some(24);
    a.request_room_action(Page(personal::Section::Access));
    for _ in 0..5 {
        paint(&ctx, &mut a, vec![]);
    }
    click_label(&ctx, &mut a, "Uložit a pokračovat");
    assert_eq!(a.preferences.tab, Some(Tab::Room));
    assert_eq!(a.preferences.editor.section, personal::Section::Access);
    assert_eq!(a.local.fps, Some(24));
    assert_eq!(a.name, "Tomáš");
}
