use super::*;
use crate::klipy::fixture;
use eframe::egui::Event as E;

fn synthetic_image() -> Rendered {
    let bytes = picture::fixture(true);
    Rendered::new(Arc::default(), Some(picture::klipy(&bytes, false).unwrap()))
}

fn chosen() -> Selection {
    let item = fixture(Kind::Gif, "hello--kfromsearch");
    Selection {
        id: item.id.clone(),
        player: Load::Done(Player {
            item,
            image: synthetic_image(),
            playback: None,
        }),
        reply: Some([10; 32]),
    }
}

fn frame(ctx: &Context, app: &mut BitWave, events: Vec<E>) -> FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(rect(0., 0., 860., 540.)),
            focused: true,
            events,
            ..Default::default()
        },
        |ctx| app.media_dialogs(ctx),
    )
}

fn click(ctx: &Context, app: &mut BitWave, label: &str) {
    for _ in 0..12 {
        frame(ctx, app, vec![]);
    }
    let out = frame(ctx, app, vec![]);
    let at = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing {label}"));
    assert!(at.y < 540. && at.x < 860.);
    frame(ctx, app, vec![E::PointerMoved(at)]);
    for pressed in [true, false] {
        frame(
            ctx,
            app,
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
    }
}

#[test]
fn keyboard_emoji_selection_only_edits_the_draft() {
    let ctx = Context::default();
    let mut app = BitWave {
        draft: "První\n\n".into(),
        ..Default::default()
    };
    app.media.emoji = true;
    app.preferences.chat.enter_sends = true;
    for _ in 0..4 {
        frame(&ctx, &mut app, vec![]);
    }
    for key in [Key::ArrowRight, Key::ArrowDown, Key::Enter] {
        let events = [true, false]
            .into_iter()
            .map(|pressed| E::Key {
                key,
                pressed,
                physical_key: None,
                repeat: false,
                modifiers: Modifiers::NONE,
            })
            .collect();
        frame(&ctx, &mut app, events);
    }
    assert_eq!(app.draft, "První\n\n😉");
    assert!(!app.media.emoji && app.chat.is_empty());
}

#[test]
fn klipy_selection_favorites_escape_and_room_switch_preserve_draft() {
    let ctx = Context::default();
    let mut app = BitWave {
        draft: "Moje odpověď".into(),
        ..Default::default()
    };
    app.media.reply = Some([10; 32]);
    app.media.emoji = true;
    let mut picker = Picker::new(Tab::Browse(Kind::Gif), false);
    picker.selected = Some(chosen());
    app.media.online.picker = Some(Box::new(picker));
    click(&ctx, &mut app, "Přidat do oblíbených");
    assert_eq!(
        app.media
            .online
            .picker
            .as_ref()
            .unwrap()
            .store
            .as_ref()
            .unwrap()
            .favorites
            .len(),
        1
    );
    frame(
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
    assert!(app.media.emoji && app.media.online.picker.as_ref().unwrap().selected.is_none());
    click(&ctx, &mut app, "Oblíbené");
    click(&ctx, &mut app, "Odebrat");
    assert!(
        app.media
            .online
            .picker
            .as_ref()
            .unwrap()
            .store
            .as_ref()
            .unwrap()
            .favorites
            .is_empty()
    );
    app.media.pause_visuals();
    assert!(app.media.online.picker.is_none() && !app.media.preview_open());
    assert_eq!(app.draft, "Moje odpověď");
    assert_eq!(app.media.reply, Some([10; 32]));
}

#[test]
fn klipy_fresh_profiles_use_the_same_app_configuration_without_a_prompt() {
    let ctx = Context::default();
    let mut app = BitWave::default();
    app.media.emoji = true;
    let picker = Picker::new(Tab::Settings, false);
    let temporary = Picker::new(Tab::Emoji, true);
    for candidate in [&picker, &temporary] {
        assert!(candidate.enabled);
        assert!(candidate.key() == crate::klipy::app_key());
        assert_eq!(candidate.key().is_ok(), cfg!(klipy_configured));
        assert!(candidate.results.is_none());
    }
    app.media.online.picker = Some(Box::new(picker));
    for _ in 0..5 {
        frame(&ctx, &mut app, vec![]);
    }
    let out = frame(&ctx, &mut app, vec![]);
    for shape in out.shapes {
        if let Shape::Text(t) = shape.shape {
            let text = t.galley.text();
            assert!(!text.contains("klíč") && !text.contains("API"));
            if let Ok(key) = crate::klipy::app_key() {
                assert!(!text.contains(key));
            }
        }
    }
    click(&ctx, &mut app, "Uložit nastavení");
    let picker = app.media.online.picker.as_ref().unwrap();
    assert!(picker.store.as_ref().unwrap().enabled);
    assert!(!picker.notice.is_empty() && picker.results.is_none());
}

#[test]
fn klipy_disabled_tab_does_not_make_a_request() {
    let ctx = Context::default();
    let mut app = BitWave::default();
    app.media.emoji = true;
    let mut p = Picker::new(Tab::Emoji, false);
    p.store.as_mut().unwrap().enabled = false;
    app.media.online.picker = Some(Box::new(p));
    for label in ["GIFy", "Memy", "Samolepky"] {
        click(&ctx, &mut app, label);
        assert!(matches!(
            app.media.online.picker.as_ref().unwrap().results,
            Some(Load::Error(_))
        ));
    }
    click(&ctx, &mut app, "Nastavení KLIPY");
    assert!(app.media.emoji && app.media.online.picker.as_ref().unwrap().tab == Tab::Settings);
    click(&ctx, &mut app, "Zavřít");
    assert!(!app.media.emoji);
}

#[test]
fn klipy_grid_with_eight_stills_fits_in_a_compact_room() {
    let client = Client::new("test-key").unwrap();
    let mut gallery = Gallery::new(
        client,
        Results {
            items: (0..8)
                .map(|i| fixture(Kind::Gif, &format!("test-{i}")))
                .collect(),
            more: true,
        },
    );
    for tile in &mut gallery.tiles {
        tile.image = Some(Load::Done(synthetic_image()));
    }
    let mut app = BitWave::default();
    let ctx = Context::default();
    app.media.emoji = true;
    let mut p = Picker::new(Tab::Browse(Kind::Gif), false);
    p.results = Some(Load::Done(gallery));
    app.media.online.picker = Some(Box::new(p));
    for _ in 0..4 {
        frame(&ctx, &mut app, vec![]);
    }
    let out = frame(&ctx, &mut app, vec![]);
    let mut hits = 0;
    for s in out.shapes {
        if let Shape::Text(t) = s.shape
            && t.galley.text().starts_with("test-")
        {
            assert!(s.clip_rect.contains(t.pos + t.galley.size() * 0.5));
            hits += 1;
        }
    }
    assert_eq!(hits, 8);
}

#[test]
fn klipy_parse_only_exact_refs_and_release_on_delete() {
    for kind in [Kind::Gif, Kind::Meme, Kind::Sticker] {
        let id = MediaId::new(kind, "hello-World_7--k123").unwrap();
        let msg = id.message("  čau 🦀\nřádek 2  ");
        assert_eq!(
            MediaId::parse(&msg),
            Some((id.clone(), "  čau 🦀\nřádek 2  "))
        );
        assert_eq!(MediaId::parse(&id.message("")), Some((id, "")));
    }
    for bad in [
        "KLIPY · GIF · https://example.com",
        "KLIPY · GIF · ../x",
        "KLIPY · GIF · a?x",
        "KLIPY · GIF · a,b",
        "text KLIPY · GIF · abc",
        "KLIPY · Video · test",
    ] {
        assert!(MediaId::parse(bad).is_none());
    }
    let mut app = BitWave::default();
    let selection = chosen();
    let make = |body| Post {
        details: crate::net::archive::Details {
            id: [6; 32],
            ..Default::default()
        },
        key: [0; 32],
        stamp: 123,
        name: "Jan".into(),
        mine: false,
        historical: true,
        body,
        image: None,
    };
    app.receive_post(make(selection.id.message("test")));
    let mut post = make(String::new());
    assert!(app.media.online.card.is_none());
    assert_eq!(app.chat[0].klipy().unwrap().1, "test");
    app.media.online.card = Some(Box::new(OpenCard {
        post: post.details.id,
        id: selection.id,
        player: selection.player,
    }));
    post.details.deleted = true;
    app.receive_post(post);
    assert!(app.media.online.card.is_none() && app.chat[0].klipy().is_none());
}
