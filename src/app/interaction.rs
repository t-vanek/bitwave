use super::*;
use eframe::egui::Event as E;

fn paint(ctx: &Context, app: &mut BitWave, events: Vec<E>) {
    render(ctx, app, events);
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
            let r = app.room_bar(ui, ui.max_rect());
            if let Some(me) = app.me
                && app.room.members.contains_key(&me)
            {
                app.room_ui(ui, r, me);
            } else {
                app.lobby(ui, r);
            }
        });
        app.room_dialogs(ctx);
        app.settings_window(ctx);
    })
}

fn header() -> room_layout::Header {
    let layout = room_layout::RoomLayout::new(rect(0., 0., 1040., 628.), false, false);
    room_layout::Header::new(layout.main, false)
}
fn click_control(ctx: &Context, app: &mut BitWave, area: Rect) {
    click(ctx, app, area.center().x, area.center().y);
}

fn click_label(ctx: &Context, app: &mut BitWave, label: &str) {
    let out = render(ctx, app, vec![]);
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
            screen_rect: Some(rect(0., 0., 600., 300.)),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                BitWave::dialog_style(ui);
                BitWave::quality_ui(ui, &mut quality, Some((3840, 2160)));
            });
        });
    };
    frame(vec![]);
    for pos in [
        pos2(260., 16.),
        pos2(229., 55.),
        pos2(337., 95.),
        pos2(322., 134.),
    ] {
        for pressed in [true, false] {
            frame(vec![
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
    assert!((1082..2160).contains(&quality.height) && quality.height.is_multiple_of(2));
    assert_eq!(quality.fps, 24);
    assert_eq!(quality.color, crate::video::Color::Hdr10);
    assert!(quality.kbps > 60_000 && quality.kbps <= 100_000);
    assert!(quality.kbps.is_multiple_of(500));
}

#[test]
fn create_join_chat_and_leave_by_clicking() {
    let (a, b) = (Context::default(), Context::default());
    let (mut host, mut guest) = (BitWave::default(), BitWave::default());
    paint(&a, &mut host, vec![]);
    click(&a, &mut host, 671., 293.);
    paint(&a, &mut host, vec![E::Text("Michal".into())]);
    assert_eq!(host.name, "Michal");
    click(&a, &mut host, 672., 383.);
    paint(&a, &mut host, vec![E::Text("Herní večery".into())]);
    assert_eq!(host.find.title, "Herní večery");
    click(&a, &mut host, 740., 565.);
    until(&a, &mut host, |h| !h.room.members.is_empty());
    assert_eq!(host.room.hybrid_links(host.me.unwrap()), (0, 0));
    assert_eq!(host.find.title, "Herní večery");
    let out = render(&a, &mut host, vec![]);
    assert!(has_label(&out, "Soukromá"));
    click_label(&a, &mut host, "Soukromá");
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
    click(&b, &mut guest, 728., 188.);
    assert!(guest.join);
    click(&b, &mut guest, 671., 293.);
    paint(&b, &mut guest, vec![E::Text("Eliška".into())]);
    click(&b, &mut guest, 670., 380.);
    let copied = host.endpoint.clipboard.take().unwrap();
    paint(&b, &mut guest, vec![E::Paste(copied.to_string())]);
    assert_eq!(guest.invite, *copied);
    click(&b, &mut guest, 740., 504.);
    until(&b, &mut guest, |g| g.room.members.len() == 2);
    assert_eq!(guest.room.hybrid_links(guest.me.unwrap()), (1, 1));
    click(&b, &mut guest, 450., 580.);
    paint(&b, &mut guest, vec![E::Text("Zkouška spojení".into())]);
    click(&b, &mut guest, 776., 580.);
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
    click(&b, &mut guest, 721., 580.);
    paint(&b, &mut guest, vec![]);
    click(&b, &mut guest, 351., 269.);
    assert_eq!(guest.draft, "😀");
    paint(&b, &mut guest, vec![]);
    paint(&b, &mut guest, vec![]);
    click(&b, &mut guest, 776., 580.);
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
    click(&a, &mut host, 1008., 654.);
    assert!(host.session.is_none());
    until(&b, &mut guest, |g| {
        g.room.members.len() == 1 && g.room.members.contains_key(&g.me.unwrap())
    });
    assert!(guest.chat.iter().any(|m| m.body == "Zkouška spojení"));
    paint(&a, &mut host, vec![]);
    click(&a, &mut host, 879., 188.);
    assert!(host.find.active);
    paint(&a, &mut host, vec![]);
    click(&a, &mut host, 810., 397.);
    until(&a, &mut host, |h| h.room.members.len() == 2);
    assert_eq!(host.ticket, guest.ticket);
    click(&a, &mut host, 1008., 654.);
    paint(&a, &mut host, vec![]);
    click(&a, &mut host, 911., 397.);
    assert_eq!(host.find.saved().entries.len(), 1);
    paint(&a, &mut host, vec![]);
    click(&a, &mut host, 350., 377.);
    assert_eq!(host.find.saved().entries.len(), 1);
    paint(&a, &mut host, vec![]);
    click(&a, &mut host, 911., 397.);
    paint(&a, &mut host, vec![]);
    click(&a, &mut host, 448., 377.);
    assert!(host.find.saved().entries.is_empty());
    click(&b, &mut guest, 1008., 654.);
    assert!(guest.session.is_none());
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
    for label in ["Členové", "2 / 10", "Eva  ·  Ty", "Ilona", "Ztlumeno"] {
        assert!(has_label(&out, label), "Missing {label}");
    }
    click(&ctx, &mut app, 350., 632.);
    paint(&ctx, &mut app, vec![E::Text("Rozepsáno".into())]);
    click_control(&ctx, &mut app, header().toggle);
    assert!(app.hub.members_hidden);
    let out = render(&ctx, &mut app, vec![E::Text("!".into())]);
    assert_eq!(app.draft, "Rozepsáno!");
    assert!(!has_label(&out, "Členové") && !has_label(&out, "Ilona"));
    app.room.leave(2);
    let wide = room_layout::RoomLayout::new(rect(0., 0., 1040., 680.), true, false);
    click_control(
        &ctx,
        &mut app,
        room_layout::Header::new(wide.main, false).toggle,
    );
    let out = render(&ctx, &mut app, vec![]);
    assert!(has_label(&out, "1 / 10") && !has_label(&out, "Ilona"));
    click(&ctx, &mut app, 1012., 36.);
    assert!(app.hub.members_hidden);
    assert_eq!(app.draft, "Rozepsáno!");
    assert!(app.room.members.contains_key(&1));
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
        let layout = room_layout::RoomLayout::new(area, false, false);
        let out = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    app.room_ui(ui, area, 1);
                });
            },
        );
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
        let panel = layout.members.unwrap();
        let header = room_layout::Header::new(layout.main, true);
        assert!(fits("999+", header.unread), "{width} · unread badge");
        for label in ["Členové", "10 / 10", "Sdílí obrazovku", "Člen číslo 10"] {
            assert!(fits(label, panel), "{width} · {label}");
        }
        for label in ["Celá obrazovka", "Zapnout zvuk"] {
            assert!(fits(label, layout.main), "{width} · {label}");
        }
    }
}

#[test]
fn dialogs_block_room_keys_during_remote_video() {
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
                        app.room_ui(ui, ui.max_rect(), 1);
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
    let mut app = BitWave::default();
    app.name = "Eva".into();
    app.find.ephemeral = true;
    app.find.title = "Klub".into();
    app.preferences.tab = Some(Tab::Room);
    app.prepare_room();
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
    click(&ctx, &mut app, 654., 105.);
    assert!(app.view.fullscreen);
    let mut next = app.room.clone();
    next.sharing = None;
    app.state(next);
    assert!(!app.view.fullscreen && app.texture.is_none());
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
    click_control(&ctx, &mut app, header().settings);
    assert_eq!(app.preferences.tab, Some(Tab::Voice));
    for _ in 0..4 {
        paint(&ctx, &mut app, vec![]);
    }
    click_label(&ctx, &mut app, "AI · RNNoise");
    assert_eq!(app.voice_settings.get().noise, Noise::Neural);
    click_label(&ctx, &mut app, "Silné");
    click_label(&ctx, &mut app, "Potlačit ozvěnu");
    click_label(&ctx, &mut app, "Omezit hlasité špičky a lupnutí");
    click(&ctx, &mut app, 490., 186.);
    click(&ctx, &mut app, 767., 186.);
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
    click_control(&ctx, &mut app, header().settings);
    assert_eq!(app.preferences.tab, Some(Tab::Voice));
    for _ in 0..4 {
        paint(&ctx, &mut app, vec![]);
    }
    click(&ctx, &mut app, 767., 186.);
    paint(&ctx, &mut app, vec![]);
    let volume = app.voice_settings.output_gain();
    assert!(volume < 0.6);
    click(&ctx, &mut app, 116., 179.);
    assert_eq!(app.preferences.tab, Some(Tab::Sharing));
    paint(&ctx, &mut app, vec![]);
    click(&ctx, &mut app, 519., 189.);
    assert_eq!(app.quality.fps, 24);
    for (y, tab) in [
        (224., Tab::Notifications),
        (269., Tab::Shortcuts),
        (347., Tab::Identity),
        (471., Tab::Network),
        (516., Tab::Storage),
        (392., Tab::Security),
        (561., Tab::Updates),
        (606., Tab::Look),
    ] {
        click(&ctx, &mut app, 114., y);
        assert_eq!(app.preferences.tab, Some(tab));
        paint(&ctx, &mut app, vec![]);
    }
    click(&ctx, &mut app, 912., 630.);
    assert!(app.preferences.tab.is_none());
    drop(app);
    let mut next = BitWave::default();
    next.read_media(path);
    assert_eq!(next.quality.fps, 24);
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
    click_control(&ctx, &mut app, header().gear);
    assert_eq!(app.preferences.tab, Some(Tab::Room));
    for _ in 0..3 {
        paint(&ctx, &mut app, vec![]);
    }
    let out = render(&ctx, &mut app, vec![]);
    for label in [
        "Nastavení místnosti",
        "Deskové hry",
        "Můj profil a místnost",
        "Uložit",
        "Zrušit změny",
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
    app.find.rooms.nickname = "Jiná přezdívka".into();
    click_label(&ctx, &mut app, "Zrušit změny");
    assert_eq!(app.find.rooms.nickname, "Eva");
    click_label(&ctx, &mut app, "Uložit");
    assert!(app.preferences.tab.is_none());
    paint(&ctx, &mut app, vec![]);
    click_control(&ctx, &mut app, header().settings);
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
        "Zrušit změny",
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
    click(&ctx, &mut app, 118., 392.);
    assert_eq!(app.preferences.tab, Some(Tab::Security));
    click(&ctx, &mut app, 118., 516.);
    assert_eq!(app.preferences.tab, Some(Tab::Storage));
    click(&ctx, &mut app, 968., 56.);
    assert!(app.preferences.tab.is_none());
}

#[test]
fn lobby_privacy_options_and_settings() {
    let ctx = Context::default();
    let mut app = BitWave::default();
    paint(&ctx, &mut app, vec![]);
    assert!(!app.find.public);
    click(&ctx, &mut app, 921., 429.);
    app.name = "Eva".into();
    click(&ctx, &mut app, 680., 562.);
    assert!(app.error.contains("veřejný název") && app.session.is_none());
    click(&ctx, &mut app, 605., 429.);
    assert!(!app.find.public);
    click(&ctx, &mut app, 921., 429.);
    click(&ctx, &mut app, 921., 462.);
    click(&ctx, &mut app, 921., 496.);
    assert!(app.find.public && app.find.live_only && app.find.ephemeral);
    click(&ctx, &mut app, 573., 186.);
    assert!(app.find.public);
    click(&ctx, &mut app, 510., 562.);
    assert!(!app.error.is_empty() && app.session.is_none());
    click(&ctx, &mut app, 188., 636.);
    assert_eq!(app.preferences.tab, Some(Tab::Voice));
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
                    if let Some(me) = app.me {
                        app.room_ui(ui, r.with_max_y(r.bottom() - 52.), me);
                    } else {
                        app.lobby(ui, r);
                    }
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
    activate(&mut app, pos2(793., 382.));
    assert!(app.find.public);
    activate(&mut app, pos2(595., 142.));
    assert!(app.join);
    app.me = Some(1);
    app.find.title = "Dlouhý název pro zkoušku".into();
    for n in 1..=10 {
        app.room.join(n, format!("Člen číslo {n}")).unwrap();
    }
    let layout = room_layout::RoomLayout::new(rect(0., 0., 860., 538.), false, false);
    let controls = room_layout::Header::new(layout.main, false);
    activate(&mut app, controls.settings.center());
    assert_eq!(app.preferences.tab, Some(Tab::Voice));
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
    host.find.ephemeral = true;
    let pass = "Dlouhá věta pro test 53";
    paint(&a, &mut host, vec![]);
    click(&a, &mut host, 921., 462.);
    assert!(host.access.enabled);
    click(&a, &mut host, 850., 427.);
    assert!(host.find.public && !host.access.enabled);
    click(&a, &mut host, 640., 427.);
    click(&a, &mut host, 921., 462.);
    assert!(!host.find.public && host.access.enabled);
    click(&a, &mut host, 740., 565.);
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
    click(&b, &mut guest, 728., 188.);
    click(&b, &mut guest, 670., 380.);
    paint(&b, &mut guest, vec![E::Paste(code.clone())]);
    click(&b, &mut guest, 740., 504.);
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
    click(&b, &mut guest, 740., 504.);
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
    app.open_tab(Tab::Notifications);
    for _ in 0..6 {
        paint(&ctx, &mut app, vec![]);
    }
    click(&ctx, &mut app, 866., 388.);
    assert!(app.effects.preview && !app.alerts.prefs.drift);
    click(&ctx, &mut app, 866., 388.);
    assert!(!app.effects.preview);
    click(&ctx, &mut app, 866., 388.);
    assert!(app.effects.preview);
    app.open_tab(Tab::Shortcuts);
    assert!(!app.effects.preview && !app.alerts.prefs.drift);
    app.alerts.prefs.drift = true;
    app.sync_drift(&ctx);
    assert!(!app.drift_audible());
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
    app.open_tab(Tab::Notifications);
    for _ in 0..5 {
        paint(&ctx, &mut app, vec![]);
    }
    assert_eq!(app.effects.choice.mode, Mode::Inherit);
    click_label(&ctx, &mut app, "Rainfall");
    assert_eq!(app.effects.choice.track, Soundscape::Rainfall);
    assert_eq!(app.effects.choice.mode, Mode::Custom);
    paint(&ctx, &mut app, vec![E::PointerMoved(pos2(650., 390.))]);
    click(&ctx, &mut app, 650., 390.);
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
fn personal_editor_gear_and_each_section_fit_and_reset() {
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
    click_control(&ctx, &mut a, header().gear);
    assert_eq!(a.preferences.tab, Some(Tab::Room));
    for _ in 0..3 {
        paint(&ctx, &mut a, vec![]);
    }
    for (tab, label) in [
        ("Hovor", "Hlas a poslech"),
        ("Video", "Sdílení obrazovky · AV1"),
        ("Pozadí", "Zvukové pozadí"),
        ("Oznámení", "Ztišit oznámení"),
        ("Vzhled", "Motiv chatu"),
    ] {
        click_label(&ctx, &mut a, tab);
        let output = render(&ctx, &mut a, vec![]);
        assert!(has_label(&output, label), "{label}");
    }
    click_label(&ctx, &mut a, "Výchozí");
    click_label(&ctx, &mut a, "Oceán");
    assert_eq!(a.preferences.editor.draft.theme, Some(Theme::Ocean));
    assert_eq!(a.local.theme, None);
    click_label(&ctx, &mut a, "Obnovit výchozí na této kartě");
    assert_eq!(a.preferences.editor.draft.theme, None);
    click_label(&ctx, &mut a, "Výchozí");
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
    click(&ctx, &mut b, 282., 187.);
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
