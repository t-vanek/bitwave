use super::*;
use eframe::egui::Event as E;

const CENTER: Pos2 = pos2(150., 120.);
fn picture_rect() -> Rect {
    Rect::from_center_size(CENTER, vec2(160., 100.))
}
fn draw(ctx: &Context, panel: &mut Panel, bytes: &Bytes, clip: Rect, events: Vec<E>) {
    let input = RawInput {
        screen_rect: Some(rect(0., 0., 320., 250.)),
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            ui.set_clip_rect(clip);
            panel.thumbnail(ui, Id::new("one-message"), picture_rect(), bytes, false);
        });
    });
}

fn click(ctx: &Context, panel: &mut Panel, bytes: &Bytes, at: Pos2) {
    let clip = rect(0., 0., 320., 250.);
    draw(ctx, panel, bytes, clip, vec![E::PointerMoved(at)]);
    for pressed in [true, false] {
        draw(
            ctx,
            panel,
            bytes,
            clip,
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

fn seed(media: &mut Panel, gif: bool) -> Bytes {
    let bytes = Arc::new(picture::fixture(gif));
    let decoded = picture::decode(&bytes).unwrap();
    media
        .images
        .cache
        .push_back(Rendered::new(bytes.clone(), Some(decoded)));
    bytes
}

#[test]
fn scroll_out_stops_gif_until_clicked_and_play_does_not_open_zoom() {
    let ctx = Context::default();
    let mut panel = Panel::default();
    let bytes = seed(&mut panel, true);
    let clip = rect(0., 0., 320., 250.);
    draw(&ctx, &mut panel, &bytes, clip, vec![]);
    assert!(!panel.images.cache[0].manual);
    panel.images.cache[0].next = Instant::now();
    draw(&ctx, &mut panel, &bytes, clip, vec![]);
    assert_eq!(panel.images.cache[0].frame, 1);
    panel.images.cache[0].next = Instant::now();
    let deadline = panel.images.cache[0].next;
    for _ in 0..4 {
        draw(&ctx, &mut panel, &bytes, rect(0., 178., 320., 60.), vec![]);
    }
    for _ in 0..3 {
        draw(&ctx, &mut panel, &bytes, clip, vec![]);
    }
    assert!(panel.images.cache[0].manual);
    assert_eq!(panel.images.cache[0].next, deadline);
    assert_eq!(panel.images.cache[0].frame, 1);
    click(&ctx, &mut panel, &bytes, CENTER);
    assert!(panel.zoom.is_none());
    assert!(!panel.images.cache[0].manual);
    draw(&ctx, &mut panel, &bytes, clip, vec![]);
    assert_eq!(panel.images.cache[0].frame, 0);
    panel.pause_chat = true;
    draw(&ctx, &mut panel, &bytes, clip, vec![]);
    panel.pause_chat = false;
    draw(&ctx, &mut panel, &bytes, clip, vec![]);
    assert!(panel.images.cache[0].manual);
    click(&ctx, &mut panel, &bytes, CENTER + vec2(55., 0.));
    assert!(panel.zoom.is_some());
}

#[test]
fn changing_chat_releases_pixels_and_keeps_stopped_frame_after_reloading_history() {
    let ctx = Context::default();
    let mut panel = Panel::default();
    let gif = seed(&mut panel, true);
    let clip = rect(0., 0., 320., 250.);
    draw(&ctx, &mut panel, &gif, clip, vec![]);
    panel.images.cache[0].next = Instant::now();
    draw(&ctx, &mut panel, &gif, clip, vec![]);
    panel.pause_visuals();
    assert!(panel.images.cache.is_empty());
    assert_eq!(Arc::strong_count(&gif), 1);
    let reloaded = seed(&mut panel, true);
    assert!(!Arc::ptr_eq(&gif, &reloaded));
    draw(&ctx, &mut panel, &reloaded, clip, vec![]);
    assert!(panel.images.cache[0].manual);
    assert_eq!(panel.images.cache[0].frame, 1);
}

#[test]
fn offscreen_images_never_start_decoding_and_still_images_do_not_gain_play_controls() {
    let ctx = Context::default();
    let mut panel = Panel::default();
    let off = rect(0., 188., 320., 60.);
    let clip = rect(0., 0., 320., 250.);
    let data = Arc::new(picture::fixture(true));
    draw(&ctx, &mut panel, &data, off, vec![]);
    assert!(panel.images.decoding.is_none());
    let bytes = seed(&mut panel, false);
    for area in [clip, off, clip] {
        draw(&ctx, &mut panel, &bytes, area, vec![]);
    }
    assert!(!panel.images.cache[0].manual);
    assert!(panel.images.positions.is_empty());
    click(&ctx, &mut panel, &bytes, CENTER);
    assert!(panel.zoom.is_some());
}

#[test]
fn private_gif_pauses_when_minimized_or_only_the_letterbox_is_visible() {
    let ctx = Context::default();
    let mut panel = Panel::default();
    let bytes = seed(&mut panel, true);
    let draw_private = |panel: &mut Panel, minimized: bool, letterbox: bool| {
        let mut input = RawInput {
            screen_rect: Some(rect(0., 0., 320., 250.)),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .minimized = Some(minimized);
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                if letterbox {
                    ui.set_clip_rect(rect(0., 0., 320., 42.));
                }
                panel.images.paint(
                    ui,
                    rect(70., 0., 160., 240.),
                    &bytes,
                    true,
                    Some(Id::new("dm")),
                    true,
                );
            });
        });
    };
    draw_private(&mut panel, false, false);
    for minimized in [false, true] {
        panel.images.cache[0].next = Instant::now();
        draw_private(&mut panel, minimized, !minimized);
        draw_private(&mut panel, false, false);
        assert!(panel.images.cache[0].manual);
        assert_eq!(panel.images.cache[0].frame, 0);
        panel.images.cache[0].manual = false;
    }
}
