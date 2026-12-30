//! Render actual egui meshes with a test-only rasterizer. No desktop capture,
//! user profile, clipboard, connection or graphics device required.
use super::*;
use crate::net::archive::{Details, Post};
use eframe::egui::{Event as E, epaint::Primitive};
use std::collections::HashMap;

#[derive(Default)]
struct Scene {
    pause: Option<(bool, bool)>,
    pause_answer: Option<bool>,
    app: BitWave,
    ctx: Context,
    tex: HashMap<TextureId, ColorImage>,
    shapes: Vec<epaint::ClippedShape>,
    accessible: Vec<String>,
    tick: u32,
    size: Vec2,
}
impl Scene {
    fn new(w: f32, h: f32) -> Self {
        let mut scene = Self {
            size: vec2(w, h),
            ..Default::default()
        };
        let app = &mut scene.app;
        app.me = Some(1);
        app.name = "Tomáš".into();
        app.find.title = "AI SLOP".into();
        app.find.ephemeral = true;
        app.room.join(1, app.name.clone()).unwrap();
        app.hub.members_shown = true;
        app.preferences.appearance.scheme = Scheme::Fluent;
        app.apply_appearance(&scene.ctx);
        let stamp = crate::net::archive::now();
        for (i, (name, body, time)) in [
            ("Tomáš", "Ahoj", "20:27"),
            ("Pavel", "Test", "20:28"),
            ("Tomáš", SAMPLE, "22:09"),
        ]
        .into_iter()
        .enumerate()
        {
            let mut line = Line::from(Post {
                details: Details {
                    id: [i as u8 + 1; 32],
                    sender: Some(if i == 1 { 2 } else { 1 }),
                    markdown: true,
                    editable: i != 1,
                    ..Default::default()
                },
                key: [if i == 1 { 2 } else { 1 }; 32],
                name: name.into(),
                stamp: stamp - 800000 + 300000 * i as u64,
                body: body.into(),
                image: None,
                mine: i != 1,
                historical: i < 2,
            });
            line.time = time.into();
            app.chat.push_back(line);
        }
        scene.settle();
        scene
    }
    fn frame(&mut self, events: Vec<E>) {
        self.tick += 1;
        let size = self.size;
        let out = self.ctx.run(
            RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                time: Some(self.tick as f64 / 15.),
                focused: true,
                ..Default::default()
            },
            |ctx| {
                self.app.apply_appearance(ctx);
                if self.app.preferences.tab.is_some() || self.app.social.open {
                    self.app.test_caption(ctx);
                }
                if self.app.preferences.tab.is_some() {
                    self.app.settings_window(ctx);
                }
                CentralPanel::default()
                    .frame(Frame::NONE.fill(swatch().bg))
                    .show(ctx, |ui| {
                        if self.app.social.open {
                            self.app.people_page(ui);
                        } else {
                            self.app.room_ui(ui, ui.max_rect(), 1);
                        }
                    });
                if self.app.find.rooms.adding {
                    self.app.add_room_dialog(ctx);
                }
                self.app.confirm_share_action(ctx);
                if let Some((recording, mic)) = self.pause {
                    self.pause_answer = BitWave::pause_dialog(ctx, recording, mic);
                    if self.pause_answer.is_some() {
                        self.pause = None;
                    }
                }
            },
        );
        if let Some(tree) = out.platform_output.accesskit_update {
            self.accessible = tree
                .nodes
                .iter()
                .filter_map(|(_, n)| n.label().map(str::to_owned))
                .collect();
        }
        self.shapes = out.shapes;
        for (id, delta) in out.textures_delta.set {
            let ImageData::Color(im) = delta.image;
            if let Some([x, y]) = delta.pos {
                let base = self.tex.get_mut(&id).unwrap();
                for j in 0..im.height() {
                    for i in 0..im.width() {
                        base[(x + i, y + j)] = im[(i, j)]
                    }
                }
            } else {
                self.tex.insert(id, (*im).clone());
            }
        }
        for id in out.textures_delta.free {
            self.tex.remove(&id);
        }
    }
    fn settle(&mut self) {
        for _ in 0..7 {
            self.frame(vec![])
        }
    }
    fn label(&self, s: &str) -> Option<Rect> {
        self.shapes.iter().find_map(|e| match &e.shape {
            Shape::Text(t) if t.galley.text().contains(s) => {
                let r = Rect::from_min_size(t.pos, t.galley.size()).intersect(e.clip_rect);
                r.is_positive().then_some(r)
            }
            _ => None,
        })
    }
    fn click(&mut self, pos: Pos2, button: PointerButton) {
        self.frame(vec![E::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![E::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.frame(vec![E::PointerGone]);
        self.settle()
    }
    fn save(&self, name: &str) {
        let Some(dir) = std::env::var_os("BITWAVE_FLUENT_REVIEW") else {
            return;
        };
        let [w, h] = [self.size.x as u32, self.size.y as u32];
        let mut screen = image::RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 255]));
        for item in self.ctx.tessellate(self.shapes.clone(), 1.) {
            let Primitive::Mesh(m) = item.primitive else {
                continue;
            };
            let Some(tex) = self.tex.get(&m.texture_id) else {
                continue;
            };
            for tri in m.indices.as_chunks::<3>().0 {
                let [a, b, c] = tri.map(|index| m.vertices[index as usize]);
                let cross = |v: Vec2, u: Vec2| v.x * u.y - v.y * u.x;
                let area = cross(b.pos - a.pos, c.pos - a.pos);
                if area.abs() < 0.0001 {
                    continue;
                }
                let r = Rect::from_points(&[a.pos, b.pos, c.pos]).intersect(item.clip_rect);
                if !r.is_positive() {
                    continue;
                }
                for y in r.top().round() as u32..(r.bottom().round() as u32).min(h) {
                    for x in r.left().round() as u32..(r.right().round() as u32).min(w) {
                        let p = pos2(x as f32 + 0.5, y as f32 + 0.5);
                        let u = cross(b.pos - p, c.pos - p) / area;
                        let v = cross(c.pos - p, a.pos - p) / area;
                        let z = 1. - u - v;
                        if u.min(v).min(z) < -0.00001 {
                            continue;
                        }
                        let uv = a.uv.to_vec2() * u + b.uv.to_vec2() * v + c.uv.to_vec2() * z;
                        let texel = tex[(
                            ((uv.x * tex.width() as f32) as usize).min(tex.width() - 1),
                            ((uv.y * tex.height() as f32) as usize).min(tex.height() - 1),
                        )];
                        let col = |i: usize| {
                            (u * a.color[i] as f32 + v * b.color[i] as f32 + z * c.color[i] as f32)
                                * texel[i] as f32
                                / 255.
                        };
                        let pixel = screen.get_pixel_mut(x, y);
                        let alpha = col(3) / 255.;
                        for k in 0..3 {
                            pixel[k] = (col(k) + (1. - alpha) * pixel[k] as f32).round() as u8
                        }
                    }
                }
            }
        }
        screen
            .save(std::path::Path::new(&dir).join(format!("{name}.png")))
            .unwrap();
    }
}

const SAMPLE: &str = "## What is Lorem Ipsum?\n\n**Lorem Ipsum** is simply dummy text of the printing and typesetting industry. Lorem Ipsum has been the industry's standard dummy text ever since 1966, when designers at Letraset and James Mosley, the British librarian at the St Bride Library in London, took a 1914 Cicero translation and scrambled it to make a type specimen book. It has survived not only five centuries, but also the leap into electronic typesetting, remaining essentially unchanged. It was popularised in the 1960s with the release of Letraset sheets containing Lorem Ipsum passages, and more recently with desktop publishing software like Aldus PageMaker including versions of Lorem Ipsum.\n\n## Why do we use it?\n\nIt is a long established fact that a reader will be distracted by the readable content of a page when looking at its layout. The point of using Lorem Ipsum is that it has a more-or-less normal distribution of letters, as opposed to using 'Content here, content here', making it look like readable English. Many desktop publishing packages and web page editors now use Lorem Ipsum as their default model text, and a search for 'lorem ipsum' will uncover many web sites still in their infancy. Various versions have evolved over the years, sometimes by accident, sometimes on purpose.\n\n## Where does it come from?\n\nContrary to popular belief, Lorem Ipsum is not simply random text. It has roots in a piece of classical Latin literature from 45 BC, making it over 2000 years old. Richard McClintock, a Latin professor at Hampden-Sydney College in Virginia, looked up one of the more obscure Latin words, consectetur, from a Lorem Ipsum passage, and going through the cites of the word in classical literature, discovered the undoubtable source. Lorem Ipsum comes from sections 1.10.32 and 1.10.33 of de Finibus Bonorum et Malorum by Cicero, written in 45 BC. This book is a treatise on the theory of ethics, very popular during the Renaissance. The first line of Lorem Ipsum, Lorem ipsum dolor sit amet, comes from a line in section 1.10.32.\n\nThe standard chunk of Lorem Ipsum used since the 1500s is reproduced below for those interested. Sections 1.10.32 and 1.10.33 are also reproduced in their exact original form, accompanied by English versions from the 1914 translation by H. Rackham.";

#[test]
fn square_gif_hugs_each_room_bubble_before_and_after_decode() {
    let mut scene = Scene::new(1490., 890.);
    scene.app.chat.truncate(2);
    for line in &mut scene.app.chat {
        line.body.clear();
        let meta = line.meta.as_mut().unwrap();
        meta.image = Some(std::sync::Arc::new(crate::picture::square_gif()));
    }
    let mut before = Vec::new();
    let end = Instant::now() + Duration::from_secs(5);
    for frame in 0.. {
        scene.frame(vec![]);
        let s = swatch();
        let rects: Vec<_> = scene
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Rect(r) => Some(r),
                _ => None,
            })
            .collect();
        let mut tiles = Vec::new();
        for tint in [
            s.bg.lerp_to_gamma(s.accent, 0.092),
            s.bg.lerp_to_gamma(s.text, 0.046),
        ] {
            let tile = rects
                .iter()
                .find(|r| r.fill == tint && r.rect.height() > 130.)
                .expect("message tile")
                .rect;
            let image = rects
                .iter()
                .find(|r| r.fill == s.bg && tile.contains_rect(r.rect) && r.rect.height() > 120.)
                .expect("photo area")
                .rect;
            assert!((image.width() - image.height()).abs() < 1.);
            assert!(
                (tile.width() - image.width() - 18.).abs() < 1.,
                "{tile:?} {image:?}"
            );
            tiles.push(tile);
        }
        assert!(tiles[0].left() > tiles[1].left());
        if frame == 0 {
            before = tiles;
        } else {
            assert_eq!(before, tiles);
        }
        let loaded = scene
            .shapes
            .iter()
            .filter(|s| {
                let Shape::Mesh(m) = &s.shape else {
                    return false;
                };
                let r = m.calc_bounds();
                r.height() > 120. && (r.width() - r.height()).abs() < 1.
            })
            .count();
        if loaded >= 2 {
            break;
        }
        assert!(Instant::now() < end, "thumbnail decoding timed out");
        std::thread::sleep(Duration::from_millis(3));
    }
    scene.save("square-gif-bubbles");
    activate(Default::default());
}

#[test]
fn idle_text_geometry_simulation() {
    for (width, h, dpi) in [
        (1040., 710., 1.),
        (1490., 760., 1.),
        (1344., 810., 1.25),
        (1690., 900., 1.5),
        (1920., 1080., 1.),
        (980., 620., 1.75),
    ] {
        for (n, moving, rich) in [(3, false, false), (48, true, false), (72, true, true)] {
            let mut s = Scene::new(width, h);
            s.app.chat.clear();
            s.app.room.join(2, "Pavel".into()).unwrap();
            let stamp = crate::net::archive::now() - 1200000;
            s.app.effects.moving = moving;
            s.app.media.moving = moving;
            s.app.media.history.older = n > 3;
            for k in 0..n {
                let mine = k % 4 < 2;
                let id = if mine { 1 } else { 2 };
                let mut body = format!("Zpráva {k} na zkoušku");
                if k % 4 == 0 {
                    body.push_str(" Takto se testuje delší text, který se může na menším displeji zalomit do více řádků a na větším displeji je kratší.");
                }
                if rich {
                    body = format!("**{body}**\n\n{body} [Odkaz](https://example.org)");
                }
                s.app.chat.push_back(Line::from(Post {
                    details: Details {
                        id: [k + 1; 32],
                        sender: Some(id),
                        markdown: rich,
                        editable: mine,
                        ..Default::default()
                    },
                    key: [id as u8; 32],
                    name: if mine {
                        "Tomáš".into()
                    } else {
                        "Pavel".into()
                    },
                    stamp: stamp + u64::from(k) * 5000,
                    body,
                    image: None,
                    mine,
                    historical: true,
                }));
            }

            let (mut hidden, mut changed) = (0, 0);
            let mut cost = vec![];
            let mut last_text = None;
            for i in 0..170 {
                let mut raw = RawInput {
                    screen_rect: Some(rect(0., 0., width, h)),
                    time: Some(2. + i as f64 / 10.),
                    focused: true,
                    ..Default::default()
                };
                raw.viewports
                    .get_mut(&ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(dpi);
                let before = Instant::now();
                let out = s.ctx.run(raw, |ctx| {
                    s.app.apply_appearance(ctx);
                    s.app.update_aurora(ctx, s.app.room_appearance(), false);
                    set_aurora_phase(ctx, s.app.effects.aurora_phase);
                    CentralPanel::default()
                        .frame(Frame::NONE.fill(swatch().bg))
                        .show(ctx, |ui| {
                            s.app.room_ui(ui, ui.max_rect(), 1);
                        });
                });
                let elapsed = before.elapsed().as_micros();

                if i < 10 {
                    continue;
                }
                cost.push(elapsed);
                let texts: Vec<_> = out
                    .shapes
                    .iter()
                    .filter_map(|s| {
                        if let Shape::Text(t) = &s.shape {
                            t.galley.text().contains("Zpráva ").then_some((
                                t.pos,
                                t.galley.size(),
                                t.override_text_color,
                            ))
                        } else {
                            None
                        }
                    })
                    .collect();
                if texts.is_empty() {
                    hidden += 1;
                }
                if last_text.as_ref().is_some_and(|last| last != &texts) {
                    changed += 1;
                }
                last_text = Some(texts);
            }
            cost.sort_unstable();
            let (hits, _, shifts, corrections) = chat_render::sample(&s.ctx);
            assert!(hits >= n as u64 * 150, "cache hits={hits} rows={n}");
            assert_eq!((hidden, changed, shifts, corrections), (0, 0, 0, 0));
            eprintln!(
                "STABLE width={width} scale={dpi} rows={n} cache_hits={hits} textchanges={changed} blank={hidden} shifts={shifts} corrections={corrections} median_us={} p99_us={}",
                cost[80], cost[158]
            );
        }
    }
}

#[test]
fn three_styles_and_adaptive_panels() {
    let mut scene = Scene::new(1040., 710.);
    scene.app.hub.members_shown = false;
    scene.settle();
    scene.save("09-auto-compact");
    assert!(
        scene
            .app
            .room_layout(Rect::from_min_size(Pos2::ZERO, scene.size))
            .members
            .is_none()
    );
    let scene = Scene::new(860., 590.);
    scene.save("10-small");
    assert_eq!(
        scene
            .app
            .room_layout(Rect::from_min_size(Pos2::ZERO, scene.size))
            .rail
            .width(),
        60.
    );
    let mut scene = Scene::new(1440., 920.);
    scene.app.preferences.appearance.rooms_width = 345;
    scene.app.preferences.appearance.members_width = 318;
    scene.app.preferences.appearance.scheme = Scheme::Ocean;
    scene.app.preferences.appearance.chat_style = ChatStyle::Minimal;
    scene.settle();
    scene.save("11-minimal");
    let l = scene
        .app
        .room_layout(Rect::from_min_size(Pos2::ZERO, scene.size));
    assert_eq!((l.rail.width(), l.members.unwrap().width()), (345., 318.));
    scene.app.preferences.appearance.scheme = Scheme::Midnight;
    scene.app.preferences.appearance.chat_style = ChatStyle::Compact;
    scene.app.preferences.appearance.density = 72;
    scene.app.preferences.appearance.avatar_size = 30;
    scene.app.preferences.chat.format.pin_tools = true;
    scene.app.draft = "## Nadpis\n\n**Zvýraznění** a odkaz".into();
    scene.settle();
    scene.save("12-compact-style");
    assert!(scene.label("H1").is_some());
}

#[test]
fn missing_attachment_offers_recovery_and_reply() {
    let mut scene = Scene::new(1280., 850.);
    let row = scene.app.chat.back_mut().unwrap();
    row.body.clear();
    row.meta.as_mut().unwrap().details.missing_image = true;
    scene.settle();
    let target = scene.label("Znovu stáhnout přílohu").unwrap();
    scene.click(target.center(), PointerButton::Secondary);
    let reply = scene.label("Odpovědět").expect("attachment reply");
    scene.click(reply.center(), PointerButton::Primary);
    assert_eq!(scene.app.media.reply, Some([3; 32]));
}
#[test]
fn receipts_group_and_inline() {
    use crate::net::receipts::{Event, Receipt, Revision};
    let mut scene = Scene::new(1330., 876.);
    scene.app.chat.clear();
    for (id, name) in [(2, "Pavel"), (3, "Klára"), (4, "Jan")] {
        scene.app.room.join(id, name.into()).unwrap();
        scene.app.room.members.get_mut(&id).unwrap().hybrid = true;
    }
    scene.app.room.reported_pairs = scene.app.room.other_pairs();
    let base = archive_time_for_review();
    // A signed test portrait exercises the same circular crop as a real profile.
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_fn(64, 64, |x, y| {
        image::Rgb(if (x as i32 - 39).pow(2) + (y as i32 - 24).pow(2) < 100 {
            [255, 226, 154]
        } else if y > 48 - x.abs_diff(32) / 2 {
            [28, 54, 78]
        } else if y > 26 + x.abs_diff(19) / 2 {
            [84, 87, 136]
        } else {
            [236, 122 + y as u8, 108]
        })
    })
    .write_to(&mut png, image::ImageFormat::Png)
    .unwrap();
    let (pavel, names) =
        crate::net::archive::receipt_profile(crate::picture::avatar(png.get_ref()).unwrap());
    assert!(names.avatar(&pavel).is_some());
    scene.app.media.names = names;
    for (i, (who, name, body)) in [
        (2, "Pavel", "Kdy dnes začneme?"),
        (1, "Tomáš", "Ahoj!"),
        (
            1,
            "Tomáš",
            "Sejdeme se v osm. Připravil jsem návrh pro celý tým.",
        ),
        (1, "Tomáš", "Pošlu vám ještě program."),
        (3, "Klára", "V osm dorazím."),
        (1, "Tomáš", "Skvělé, večer se slyšíme."),
        (1, "Tomáš", "Máte všichni odkaz?"),
        (1, "Tomáš", "Doplním ještě poznámky."),
    ]
    .into_iter()
    .enumerate()
    {
        let stamp = base + i as u64 * 60000;
        let post = Post {
            details: Details {
                id: [i as u8 + 1; 32],
                payload: [i as u8 + 1; 32],
                sender: Some(who),
                editable: who == 1,
                ..Default::default()
            },
            key: if who == 2 { pavel } else { [who as u8; 32] },
            name: name.into(),
            stamp,
            body: body.into(),
            image: None,
            mine: who == 1,
            historical: false,
        };
        let revision = Revision::of(&post);
        if who == 1 {
            let targets = vec![
                (pavel, "Pavel".into()),
                ([3; 32], "Klára".into()),
                ([4; 32], "Jan".into()),
            ];
            let d = &mut scene.app.media.delivery;
            d.event(Event::Dispatch {
                revision,
                targets: targets.clone(),
                queued: i < 6,
                failed: i == 7,
            });
            if i == 1 || i == 2 || i == 5 {
                for (k, target) in targets
                    .into_iter()
                    .enumerate()
                    .take(if i == 1 { 3 } else { 2 })
                {
                    let read = i == 1 || i == 2 && k == 0;
                    d.event(Event::Confirmed(
                        target,
                        vec![Receipt {
                            revision,
                            read,
                            at: read.then_some(stamp + 30000),
                        }],
                    ));
                }
            }
        }
        let mut line = Line::from(post);
        line.time = format!("19:{:02}", 10 + i);
        scene.app.chat.push_back(line);
    }
    if std::env::var_os("BITWAVE_FLUENT_REVIEW").is_some() {
        std::thread::sleep(Duration::from_millis(188));
    }
    scene.settle();
    scene.save("14-group");
    let direct = scene.label("19:12").unwrap();
    for counter in ["0/3", "1/3", "2/3", "3/3"] {
        assert!(!scene.shapes.iter().any(
            |e| matches!(&e.shape,Shape::Text(t) if t.pos.y>100.&&t.galley.text().contains(counter))
        ));
    }
    scene.click(
        direct.right_center() + vec2(16., 0.),
        PointerButton::Primary,
    );
    assert!(scene.label("Informace o zprávě").is_none());
    assert!(scene.ctx.memory(|m| m.top_modal_layer().is_none()));
    assert!(scene.label("Bez potvrzení").is_some());
    scene.save("15-inline");
    scene.app.media.delivery.close();
    scene.size = vec2(920., 690.);
    scene.settle();
    scene.save("16-small");
}
fn archive_time_for_review() -> u64 {
    use chrono::TimeZone;
    chrono::Local
        .with_ymd_and_hms(2026, 12, 19, 19, 10, 0)
        .single()
        .unwrap()
        .timestamp_millis() as u64
}
#[test]
fn navigation_picker_waits_for_a_choice_and_keeps_draft_on_cancel() {
    let mut scene = Scene::new(1040., 716.);
    scene.app.draft = "Ahoj".into();
    scene.click(
        scene.label("Přidat místnost").unwrap().center(),
        PointerButton::Primary,
    );
    for title in [
        "Mám pozvánku",
        "Vytvořit místnost",
        "Najít veřejnou místnost",
    ] {
        assert!(scene.label(title).is_some(), "{title}");
    }
    scene.save("navigation-add-room");
    scene.click(
        scene.label("Zrušit").unwrap().center(),
        PointerButton::Primary,
    );
    assert!(!scene.app.find.rooms.adding);
    assert_eq!(scene.app.draft, "Ahoj");
    assert!(scene.app.find.browser.is_none());
}

#[test]
#[ignore = "Uses a silent Windows output device, no microphone"]
fn room_phone_joins_muted_and_reveals_controls_at_minimum_width() {
    let mut scene = Scene::new(860., 590.);
    scene.app.voice_settings.set_silent(true);
    scene.app.alerts.prefs.volume = 0;
    scene.app.session = Some(Session::start("Hovor".into(), None));
    scene.settle();
    let area = scene.app.room_layout(Rect::from_min_size(Pos2::ZERO, scene.size));
    assert!(area.members.is_none());
    let phone = room_layout::Header::fluent(area.main, false, false).phone;
    scene.save("room-phone");
    scene.click(phone.center(), PointerButton::Primary);
    assert!(scene.app.call.is_some(), "{}", scene.app.error);
    assert!(!scene.app.active_mic());
    assert!(scene.app.members_drawer);
    scene.save("room-phone-controls");
    scene.app.end_call();
}

#[test]
fn member_card_and_actions_overlay_the_narrow_drawer_without_moving_rows() {
    let mut scene = Scene::new(860., 538.);
    scene.app.find.title = "Herní večery".into();
    scene.app.chat.clear();
    scene.app.room.join(2, "Eliška".into()).unwrap();
    scene.app.room.members.get_mut(&1).unwrap().profile = Some([1; 32]);
    scene.app.room.members.get_mut(&2).unwrap().profile = Some([2; 32]);
    scene.app.refresh_contacts();
    scene.app.room_signal([2; 32], crate::net::social::Signal::Offer([3; 24]));
    scene.app.accept_friendship([2; 32]);
    scene.app.members_drawer = true;
    scene.settle();
    let row = scene.label("Eliška").unwrap();
    for (button, action, image) in [
        (PointerButton::Primary, "Napsat", "member-card"),
        (PointerButton::Secondary, "Odebrat z přátel", "member-menu"),
    ] {
        scene.click(row.center(), button);
        assert!(scene.app.members_drawer);
        let item = scene.label(action).unwrap();
        assert!(item.right() < row.left() && item.bottom() < scene.size.y);
        assert!(scene.shapes.iter().any(|e| matches!(&e.shape, Shape::Text(t)
            if t.galley.text() == "Eliška" && Rect::from_min_size(t.pos, t.galley.size()).contains(row.center()))));
        scene.save(image);
    }
}

#[test]
fn profile_menu_fits_the_sidebar_and_changes_availability() {
    let mut scene = Scene::new(1200., 650.);
    scene.app.find.title = "Herní večery".into();
    scene.app.room.members.get_mut(&1).unwrap().profile = Some([1; 32]);
    scene.app.refresh_contacts();
    scene.app.draft = "Rozepsaná zpráva".into();
    let button = scene.label("Online").unwrap().center();
    scene.click(button, PointerButton::Primary);
    let last = scene.label("Informace o připojení").unwrap();
    assert!(last.bottom() < button.y);
    scene.save("profile-menu");
    scene.click(
        scene.label("Nerušit").unwrap().center(),
        PointerButton::Primary,
    );
    for label in [
        "15 minut",
        "1 hodina",
        "4 hodiny",
        "Do zítřka",
        "Dokud stav nezměním",
    ] {
        assert!(scene.label(label).is_some(), "{label}");
    }
    scene.save("profile-duration");
    scene.click(
        scene.label("15 minut").unwrap().center(),
        PointerButton::Primary,
    );
    assert!(scene.app.alerts.quiet);
    assert!(!Popup::is_any_open(&scene.ctx));
    scene.click(button, PointerButton::Primary);
    assert!(scene.label("Nerušit do").is_some());
    scene.click(
        scene.label("Nastavit vlastní zprávu").unwrap().center(),
        PointerButton::Primary,
    );
    scene.frame(vec![E::Text("Na schůzce".into())]);
    scene.save("profile-note");
    scene.click(
        scene.label("Uložit").unwrap().center(),
        PointerButton::Primary,
    );
    scene.click(button, PointerButton::Primary);
    assert!(scene.label("Na schůzce").is_some());
    assert!(scene.label("Nerušit do").is_some());
    scene.click(
        scene.label("Pryč").unwrap().center(),
        PointerButton::Primary,
    );
    assert!(!scene.app.alerts.quiet);
    assert!(scene.label("Pryč").is_some());
    assert_eq!(scene.app.draft, "Rozepsaná zpráva");
    scene.app.hub.sidebar.collapsed = true;
    scene.settle();
    let rail = scene
        .app
        .room_layout(Rect::from_min_size(Pos2::ZERO, scene.size))
        .rail;
    scene.click(
        pos2(rail.center().x, rail.bottom() + 21.),
        PointerButton::Primary,
    );
    assert!(scene.label("Upravit profil").is_some());
    scene.frame(vec![suggest_key(Key::Escape, Modifiers::NONE)]);
    scene.settle();
    assert!(!Popup::is_any_open(&scene.ctx));
    scene.click(
        pos2(rail.center().x, rail.bottom() + 21.),
        PointerButton::Primary,
    );
    assert!(scene.label("Upravit profil").is_some());
    scene.click(pos2(610., 450.), PointerButton::Primary);
    assert!(!Popup::is_any_open(&scene.ctx));
}

#[test]
fn room_header_menu_aligns_actions_and_dismisses_without_leaving() {
    for width in [860., 1200.] {
        let mut scene = Scene::new(width, 760.);
        scene.app.draft = "Rozepsaná zpráva".into();
        let layout = scene
            .app
            .room_layout(Rect::from_min_size(Pos2::ZERO, scene.size));
        let header = room_layout::Header::fluent(layout.main, false, layout.members.is_some());
        scene.click(header.chevron.center(), PointerButton::Primary);
        let first = scene.label("Nastavení místnosti").unwrap();
        let last = scene.label("Opustit místnost").unwrap();
        assert!((first.left() - last.left()).abs() < 1.);
        assert!(first.bottom() < last.top() && last.right() <= width);
        scene.save(&format!("header-menu-{width}"));
        scene.click(pos2(70., 480.), PointerButton::Primary);
        assert!(scene.label("Opustit místnost").is_none());
        assert_eq!(scene.app.me, Some(1));
        assert_eq!(scene.app.draft, "Rozepsaná zpráva");
    }
}

#[test]
fn room_context_menu_moves_a_saved_room_from_dock_and_drawer() {
    for width in [860., 1040.] {
        let mut scene = Scene::new(width, 716.);
        scene.app.draft = "Rozepsaný text".into();
        scene.app.find.ephemeral = false;
        scene.app.find.history = Some(Default::default());
        let code = crate::net::test_home_room();
        let h = scene.app.find.saved();
        h.entries.push(crate::net::history::Saved {
            code: code.clone(),
            title: "Výpravy".into(),
            ..Default::default()
        });
        for folder in ["Hry", "Kamarádi", "Pracovní skupina a tým"] {
            h.folders.save_name(None, folder).unwrap();
        }
        h.assign_folder(&code, Some("Kamarádi")).unwrap();
        scene.settle();
        if width < 1000. {
            scene.click(pos2(30., 128.), PointerButton::Primary);
        }
        let target = scene.label("Výpravy").unwrap();
        scene.click(target.center(), PointerButton::Secondary);
        assert!(scene.label("Nastavení místnosti").is_some());
        assert!(scene.label("Přidat k oblíbeným").is_some());
        assert!(scene.label("Zálohovat místnost").is_none());
        assert!(scene.label("Posunout nahoru").is_none());
        let move_to = scene.label("Přesunout do složky").expect("folder submenu");
        assert!(move_to.left() > target.right());
        scene.save(&format!("room-context-{width}"));
        scene.point(move_to.center());
        scene.save(&format!("room-folders-{width}"));
        let games = scene.label("Hry").expect("folder choice");
        assert!(scene.label("Bez složky").is_some());
        scene.click(games.center(), PointerButton::Primary);
        assert_eq!(scene.app.find.saved().folders.for_code(&code), Some("Hry"));
        assert!(!Popup::is_any_open(&scene.ctx));
        assert!(scene.app.find.rooms.next.is_none());
        assert!(scene.app.preferences.tab.is_none());
        assert_eq!(scene.app.draft, "Rozepsaný text");
    }
}

#[test]
fn room_context_menu_toggles_favorite_for_the_connected_room_without_switching() {
    let mut scene = Scene::new(1040., 716.);
    scene.app.find.ephemeral = false;
    scene.app.find.history = Some(Default::default());
    let room = crate::net::history::Saved {
        code: crate::net::test_home_room(),
        title: scene.app.find.title.clone(),
        ..Default::default()
    };
    scene.app.ticket_tag = room.tag();
    scene.app.find.saved().entries.push(room);
    scene.settle();
    let current = scene.app.tab_id;
    for (name, pinned) in [
        ("Přidat k oblíbeným", true),
        ("Odebrat z oblíbených", false),
    ] {
        // The row moves above the connected group once it is a favorite.
        let target = scene
            .label("1 / 128 členů")
            .expect("connected room row")
            .center();
        scene.click(target, PointerButton::Secondary);
        assert!(scene.label("Spravovat složky…").is_some());
        assert!(scene.label("Opustit místnost").is_some());
        assert!(scene.label("Smazat z tohoto zařízení…").is_some());
        assert!(scene.label("Přesunout do složky").is_none());
        let hit = scene.label(name).unwrap();
        scene.point(hit.center());
        if pinned {
            scene.save("room-context-connected");
        }
        scene.click(hit.center(), PointerButton::Primary);
        assert_eq!(scene.app.find.saved().entries[0].pinned, pinned);
        assert_eq!(scene.app.tab_id, current);
        assert!(scene.app.find.rooms.next.is_none());
        assert!(!Popup::is_any_open(&scene.ctx));
    }
}

#[test]
fn room_context_menu_allows_leaving_but_not_deleting_temporary_rooms() {
    let mut scene = Scene::new(1040., 716.);
    let row = scene.label("PŘIPOJENÉ").unwrap();
    scene.click(row.center() + vec2(0., 40.), PointerButton::Secondary);
    assert!(scene.label("Nastavení místnosti").is_some());
    assert!(scene.label("Opustit místnost").is_some());
    assert!(scene.label("Smazat z tohoto zařízení…").is_none());
    assert!(scene.label("Přidat k oblíbeným").is_none());
    assert!(scene.label("Spravovat složky").is_none());
    scene.click(pos2(630., 530.), PointerButton::Primary);
    assert!(!Popup::is_any_open(&scene.ctx));
    assert!(scene.app.preferences.tab.is_none());
}

#[test]
fn favorites_are_a_room_filter_in_the_drawer_and_docked_list() {
    for width in [860., 1040.] {
        let mut scene = Scene::new(width, 716.);
        scene.app.find.ephemeral = false;
        scene.app.find.history = Some(Default::default());
        scene
            .app
            .find
            .saved()
            .entries
            .push(crate::net::history::Saved {
                code: crate::net::test_home_room(),
                title: "Výpravy".into(),
                pinned: true,
                ..Default::default()
            });
        scene.app.hub.sidebar.collapsed = true;
        scene.settle();
        // The native title bar keeps the menu above Home, Rooms and People.
        scene.click(pos2(30., 128.), PointerButton::Primary);
        assert!(scene.label("PŘIPOJENÉ").is_some());
        assert!(scene.label("Výpravy").is_some());
        assert!(scene.label("OBLÍBENÉ").is_none());
        scene.save(&format!("rooms-all-{width}"));
        let tab = scene.label("Oblíbené").unwrap();
        scene.click(tab.center(), PointerButton::Primary);
        assert!(scene.label("Výpravy").is_some());
        assert!(scene.label("PŘIPOJENÉ").is_none());
        assert!(scene.label("OBLÍBENÉ").is_none());
        assert_eq!(scene.label("Oblíbené"), Some(tab));
        scene.save(&format!("rooms-favorites-{width}"));
        scene.click(scene.label("Vše").unwrap().center(), PointerButton::Primary);
        assert!(scene.label("PŘIPOJENÉ").is_some());
    }
}

#[test]
fn people_header_keeps_the_title_and_status_in_their_columns() {
    let mut scene = Scene::new(1040., 716.);
    scene.app.open_friends(true);
    for w in [860., 1040., 1280.] {
        scene.size.x = w;
        scene.settle();
        let split = rooms::lobby_width(w);
        let title = scene.label("Přátelé a zprávy").unwrap();
        let status = scene.label("Online").unwrap();
        assert!(title.right() < split && status.left() > split);
        assert!(scene.label("Soukromé zprávy").unwrap().left() > split);
        assert!(scene.label("Uložit").unwrap().right() < w);
        scene.save(&format!("people-header-{w}"));
    }
}

#[test]
fn inline_people_page_switches_from_profile_to_conversation() {
    for (width, height) in [(860., 590.), (1280., 850.)] {
        let mut scene = Scene::new(width, height);
        scene.app = BitWave::people_fixture();
        scene.app.preferences.appearance.scheme = Scheme::Fluent;
        scene.app.alerts.private = false;
        scene.app.alerts.prefs.previews = true;
        scene.app.alerts.focused = true;
        scene.settle();
        scene.save(&format!("people-contacts-{width}"));
        assert!(scene.label("Ahoj, pošleš").is_none());
        assert!(scene.label("Tereza").is_some());
        assert!(scene.label("Připojím se").is_none());
        assert!(scene.ctx.memory(|m| m.top_modal_layer().is_none()));
        scene.click(
            scene.label("Napsat").unwrap().center(),
            PointerButton::Primary,
        );
        scene.save(&format!("people-messages-{width}"));
        assert!(scene.app.social.conversations);
        assert_eq!(
            (scene.app.friend_requests(), scene.app.private_unread()),
            (1, 1)
        );
        assert!(scene.label("Připojím se").is_some());
        assert!(scene.label("Tereza").is_none());
        assert!(scene.label("Soukromá zpráva…").is_some());
        assert!(scene.label("Ahoj, pošleš").is_some());
    }
}

#[test]
fn receipts_private_inline() {
    let mut scene = Scene::new(1140., 812.);
    scene.app = BitWave::direct_fixture();
    if std::env::var_os("BITWAVE_FLUENT_REVIEW").is_some() {
        std::thread::sleep(Duration::from_millis(188));
    }
    scene.app.preferences.appearance.scheme = Scheme::Fluent;
    scene.settle();
    scene.save("17-direct");
    let at = scene.label("19:11").unwrap();
    scene.click(at.center(), PointerButton::Primary);
    assert!(scene.label("Informace o zprávě").is_none());
    assert!(scene.label("Přečteno").is_some());
    scene.save("18-direct-inline");
}

#[test]
fn link_card_and_quick_reactions() {
    let mut scene = Scene::new(1280., 850.);
    let row = scene.app.chat.back_mut().unwrap();
    row.body = "Podklady pro naši schůzku\nhttps://example.org/bitwave/navrh?tema=chat".into();
    row.meta.as_mut().unwrap().details.payload = [22; 32];
    let rev = crate::net::receipts::Revision::from_details(
        row.stamp,
        &row.meta.as_ref().unwrap().details,
    );
    scene
        .app
        .media
        .delivery
        .event(crate::net::receipts::Event::Confirmed(
            ([2; 32], "Pavel".into()),
            vec![crate::net::receipts::Receipt {
                revision: rev,
                read: false,
                at: None,
            }],
        ));
    scene.settle();
    scene.save("13-address");
    let target = scene.label("Podklady pro").unwrap();
    scene.click(target.center(), PointerButton::Secondary);
    let menu = scene.label("Kopírovat").expect("context menu");
    scene.click(
        menu.left_center() + vec2(-21., -43.),
        PointerButton::Primary,
    );
    // room_ui consumes the queued reaction within the same frame.
    assert_eq!(
        scene
            .ctx
            .data(|d| d.get_temp::<([u8; 32], String)>(Id::new("dispatched-reaction"))),
        Some(([3; 32], "👍".to_owned()))
    );
}

#[test]
fn panel_drag_and_double_click_reset() {
    let mut scene = Scene::new(1580., 960.);
    let layout = |s: &Scene| s.app.room_layout(Rect::from_min_size(Pos2::ZERO, s.size));
    for left in [true, false] {
        let edge = |s: &Scene| {
            if left {
                layout(s).main.left()
            } else {
                layout(s).main.right()
            }
        };
        let from = pos2(edge(&scene), 441.);
        let to = from + vec2(if left { 52. } else { -52. }, 0.);
        let press = |pos, pressed| E::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        scene.frame(vec![E::PointerMoved(from)]);
        scene.frame(vec![press(from, true)]);
        scene.frame(vec![E::PointerMoved(to)]);
        scene.frame(vec![press(to, false)]);
        scene.settle();
        assert_eq!(edge(&scene), to.x);
        scene.frame(vec![E::PointerMoved(to), press(to, true), press(to, false)]);
        scene.frame(vec![press(to, true), press(to, false)]);
        scene.settle();
        assert_eq!(edge(&scene), from.x);
    }
}

#[test]
fn quick_profiles_fit_small_picker_and_cancel_without_changing_defaults() {
    let mut scene = Scene::new(860., 626.);
    let before = scene.app.quality;
    let presets = scene.app.preferences.presets.clone();
    scene.app.gallery = Some(gallery::Gallery::new(vec![screen::Source {
        title: "Testovací obrazovka".into(),
        ..Default::default()
    }]));
    scene.app.confirm = true;
    scene.settle();
    scene.save("call-tools-picker");
    assert!(!scene.app.gallery.as_ref().unwrap().recording_allowed);
    for allowed in [true, false, true] {
        let toggle = scene.label("Povolit nahrávání všem").unwrap();
        scene.click(toggle.center(), PointerButton::Primary);
        assert_eq!(scene.app.gallery.as_ref().unwrap().recording_allowed, allowed);
        assert!(scene.app.room.recording.is_none());
    }
    scene.save("call-tools-picker-recording");
    let play = scene.label("Hry").unwrap();
    for label in ["Auto", "Práce", "Filmy", "Úsporný", "Spustit sdílení"] {
        let r = scene.label(label).unwrap();
        assert!(r.right() <= scene.size.x && r.bottom() <= scene.size.y);
    }
    let work = scene.label("Práce").unwrap();
    scene.click(work.center(), PointerButton::Primary);
    assert_eq!(scene.app.gallery.as_ref().unwrap().profile, Some(crate::metrics::Profile::Desktop));
    scene.click(play.center(), PointerButton::Primary);
    assert_eq!(scene.app.gallery.as_ref().unwrap().profile, Some(crate::metrics::Profile::Gaming));
    let cancel = scene.label("Zrušit").unwrap();
    scene.click(cancel.center(), PointerButton::Primary);
    assert!(scene.app.gallery.is_none());
    assert!(scene.app.room.recording.is_none());
    assert_eq!(scene.app.quality, before);
    assert_eq!(scene.app.preferences.presets, presets);
    assert_eq!(scene.app.preferences.profile, crate::metrics::Profile::Auto);
    assert!(scene.app.sharing.is_none() && !scene.app.requesting);
}

fn presenter_scene(width: f32, height: f32) -> Scene {
    let mut scene = Scene::new(width, height);
    scene.ctx.enable_accesskit();
    scene.app.find.title = "Šikulové".into();
    scene.app.chat.clear();
    scene.app.add(
        Some((2, "Pavel".into())),
        "Projdeme si společně návrh?".into(),
    );
    scene.app.add(
        Some((1, "Tomáš".into())),
        "Jasně, nasdílím obrazovku.".into(),
    );
    scene.app.chat[0].time = "10:31".into();
    scene.app.chat[1].time = "10:32".into();
    scene.app.room.sharing = scene.app.me;
    scene.app.source.title = "Hlavní monitor · 2560 × 1440".into();
    let (tx, _rx) = tokio::sync::mpsc::channel(2);
    scene.app.sharing = Some(Share::start(
        tx,
        screen::Source::default(),
        false,
        Default::default(),
        Default::default(),
        None,
    ));
    scene.settle();
    scene
}

#[test]
fn presenter_layout_and_local_preview() {
    for (w, h) in [(860., 590.), (1000., 590.), (1200., 680.), (1700., 940.)] {
        let mut scene = presenter_scene(w, h);
        assert!(scene.label("Celá obrazovka · Hlavní monitor").is_some());
        assert!(scene.label("Jsi tu sám").is_some());
        assert!(scene.label("Čekám na video").is_none());
        let time = scene.label("10:32").expect("own timestamp");
        assert!(time.width() > 25.);
        assert!(scene.shapes.iter().any(|entry| matches!(&entry.shape,
            Shape::Text(t) if t.galley.text() == "Tomáš" && t.pos.x > time.right()
                && (t.pos.y - time.top()).abs() < 5.
        )));
        assert!(scene.label("Bez měření").is_none());
        assert!(!scene.app.presenter_preview);
        let preview = scene
            .label(if w == 1700. {
                "Zobrazit náhled"
            } else {
                "Náhled"
            })
            .unwrap();
        let pause = scene.label("Pozastavit…").unwrap();
        let stop = scene.label("Ukončit sdílení").unwrap();
        assert!(preview.right() < pause.left() && pause.right() < stop.left());
        scene.save(&format!("presenter-{w}"));
        let video = scene.app.sharing.as_ref().unwrap().video.clone();
        scene.app.poll_preview();
        assert!(
            !video
                .preview_enabled
                .load(std::sync::atomic::Ordering::Relaxed)
        );
        scene.click(preview.center(), PointerButton::Primary);
        assert!(scene.app.presenter_preview);
        scene.app.poll_preview();
        assert_eq!(
            video
                .preview_enabled
                .load(std::sync::atomic::Ordering::Relaxed),
            scene.app.view.preview_fits
        );
        if w == 1700. {
            assert!(scene.app.view.preview_fits);
            scene.app.texture = Some(crate::av1::Texture::stub());
            scene.settle();
        }
        scene.click(preview.center(), PointerButton::Primary);
        assert!(!scene.app.presenter_preview && scene.app.texture.is_none());
        assert!(std::sync::Arc::ptr_eq(
            &video,
            &scene.app.sharing.as_ref().unwrap().video
        ));
        scene.app.room.reconnecting = true;
        scene.settle();
        assert!(scene.label("Obnovuji spojení").is_some() && scene.label("Jsi tu sám").is_none());
        if w == 1000. {
            scene.save("presenter-reconnecting");
        }
        scene.app.room.recording_pending.insert(2);
        scene.settle();
        assert!(scene.label("Zbývá potvrdit 1").is_some());
        assert!(scene.label("do 8 s").is_some() && scene.label("Nahrávání zakázáno").is_none());
        if w == 1000. {
            scene.save("presenter-revoking");
        }
        scene.click(stop.center(), PointerButton::Primary);
        assert!(scene.app.sharing.is_none());
    }
}

#[test]
fn presenter_stats_are_optional_but_video_errors_are_visible() {
    let mut scene = presenter_scene(1200., 720.);
    scene.app.room.join(2, "Pavel".into()).unwrap();
    scene.app.session = Some(Session::start("Tomáš".into(), None));
    let metrics = scene.app.session.as_ref().unwrap().metrics.clone();
    metrics.frame((1920, 1080), 8000, 1000, "test");
    scene.settle();
    assert!(scene.label("V místnosti je další účastník").is_some());
    assert!(scene.label("Mb/s").is_none());
    scene.app.preferences.appearance.presenter_stats = true;
    scene.settle();
    assert!(scene.label("Mb/s").is_some());
    assert!(scene.label("Bez měření").is_none());
    scene.app.preferences.appearance.presenter_stats = false;
    metrics.video_error();
    scene.settle();
    assert!(scene.label("Chyba videa").is_some());
    assert!(scene.label("Mb/s").is_none());
}

#[test]
fn presenter_dialog_does_not_follow_a_changed_recording_revision() {
    let mut scene = presenter_scene(1000., 590.);
    scene.click(
        scene.label("Nahrávání zakázáno").unwrap().center(),
        PointerButton::Primary,
    );
    assert!(scene.app.share_dialog.is_some());
    scene.app.room.recording_info.revision += 1;
    scene.settle();
    assert!(scene.app.share_dialog.is_none());
    assert!(!scene.app.room.recording_info.allowed);
    scene.click(
        scene.label("Pozastavit…").unwrap().center(),
        PointerButton::Primary,
    );
    assert!(scene.label("Pozastavit sdílení?").is_some());
    scene.click(
        scene.label("Zrušit").unwrap().center(),
        PointerButton::Primary,
    );
    assert!(scene.app.share_dialog.is_none() && scene.app.sharing.is_some());
}

#[test]
fn recording_presenter_can_change_permission_without_restarting_capture() {
    fn confirm(scene: &mut Scene, label: &str) {
        let action = scene
            .shapes
            .iter()
            .find_map(|e| match &e.shape {
                Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
                _ => None,
            })
            .expect("confirmation dialog");
        scene.click(action, PointerButton::Primary);
    }
    let mut scene = Scene::new(860., 626.);
    scene.ctx.enable_accesskit();
    scene.app.find.title = "Šikulové".into();
    let session = Session::start("Tomáš".into(), None);
    let read = |s: &Session, revision: u64| {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let event =
                s.rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .unwrap();
            if let Output::Report(Event::State(r)) = event
                && r.sharing.is_some()
                && r.recording_info.revision == revision
            {
                return r.recording_info;
            }
        }
    };
    assert!(session.request_share(false, false));
    scene.app.room.recording_info = read(&session, 0);
    scene.app.session = Some(session);
    scene.app.room.join(2, "Pavel".into()).unwrap();
    scene.app.room.join(3, "Eva".into()).unwrap();
    scene.app.room.sharing = scene.app.me;
    // An unavailable target cannot start a real desktop capture.
    let (tx, _rx) = tokio::sync::mpsc::channel(2);
    scene.app.sharing = Some(Share::start(
        tx,
        screen::Source::default(),
        false,
        Default::default(),
        Default::default(),
        None,
    ));
    let video = scene.app.sharing.as_ref().unwrap().video.clone();
    scene.settle();
    assert!(scene.label("Nahrávání zakázáno").is_some());
    assert!(scene.label("Nahrávat").is_none());
    assert!(
        scene
            .accessible
            .iter()
            .any(|label| label.contains("Povolit nahrávání všem"))
    );
    assert!(
        scene
            .accessible
            .iter()
            .any(|label| label == "Pozastavit sdílení")
    );
    scene.save("recording-presenter-disabled");
    scene.click(
        scene.label("Nahrávání zakázáno").unwrap().center(),
        PointerButton::Primary,
    );
    confirm(&mut scene, "Povolit nahrávání všem");
    let mut info = read(scene.app.session.as_ref().unwrap(), 1);
    assert!(info.allowed);
    info.recorder = Some(2);
    let mut room = scene.app.room.clone();
    room.update_recording(info, false);
    scene.app.state(room);
    let grant = video.recording().unwrap();
    grant.0.synchronize(0, Some(false));
    scene.settle();
    assert!(scene.label("Nahrávání povoleno všem").is_some());
    assert!(scene.label("Nahrává Pavel").is_some());
    assert!(scene.label("Nahrávat").is_none());
    assert!(scene.label("Obsazeno").is_none());
    assert!(
        scene
            .accessible
            .iter()
            .any(|label| label.contains("Zakázat nahrávání všem"))
    );
    assert!(recording::active(&scene.app.room, scene.app.me));
    scene.save("recording-presenter");
    scene.app.room.recording_info.recorder = None;
    grant.0.synchronize(1, None);
    scene.settle();
    scene.click(
        scene.label("Nahrávat").unwrap().center(),
        PointerButton::Primary,
    );
    assert!(grant.0.requesting() && !grant.0.active());
    grant.0.synchronize(1, None);
    grant.0.synchronize(1, Some(true));
    assert!(grant.0.active());
    scene.click(
        scene.label("Nahrávání povoleno všem").unwrap().center(),
        PointerButton::Primary,
    );
    assert!(scene.label("do 8 sekund").is_some());
    scene.save("presenter-confirm-revocation");
    confirm(&mut scene, "Zakázat nahrávání všem");
    let info = read(scene.app.session.as_ref().unwrap(), 2);
    assert!(!info.allowed && info.recorder.is_none());
    let mut room = scene.app.room.clone();
    room.update_recording(info, false);
    scene.app.state(room);
    scene.settle();
    assert!(video.recording().is_none() && !grant.0.active());
    assert!(std::sync::Arc::ptr_eq(
        &video,
        &scene.app.sharing.as_ref().unwrap().video
    ));
    assert!(scene.label("Nahrávání zakázáno").is_some());
}

#[test]
fn recording_controls_follow_the_current_broadcast() {
    let mut scene = Scene::new(860., 626.);
    scene.app.room.join(2, "Pavel".into()).unwrap();
    scene.app.room.sharing = Some(2);
    scene.settle();
    assert!(scene.label("Nahrávat").is_none());
    let grant = crate::av1::recording::Grant::new(false);
    scene.app.room.recording = Some(grant.clone());
    scene.app.room.recording_info.recorder = Some(2);
    scene.app.room.recording.as_ref().unwrap().0.synchronize(0, Some(false));
    scene.settle();
    assert!(scene.label("Nahrává Pavel").is_some());
    assert!(scene.label("Nahrávání povoleno všem").is_none());
    assert!(scene.label("Obsazeno").is_none() && scene.label("Nahrávat").is_none());
    scene.save("recording-room");
    assert!(!grant.0.requesting() && !grant.0.active());
    scene.app.room.recording_info.recorder = None;
    grant.0.synchronize(1, None);
    scene.settle();
    let start = scene.label("Nahrávat").unwrap();
    scene.click(start.center(), PointerButton::Primary);
    assert!(grant.0.requesting() && !grant.0.active());
    assert!(scene.label("Zrušit žádost").is_some());
    grant.0.synchronize(1, None);
    grant.0.synchronize(1, Some(true));
    assert!(grant.0.active());
    scene.settle();
    assert!(scene.label("Čekám na první snímek").is_some());
    scene.save("recording-room-active");
    let stop = scene.label("Zastavit záznam").unwrap();
    scene.click(stop.center(), PointerButton::Primary);
    assert!(!grant.0.active());
    grant.0.finish();
    grant.0.synchronize(2, Some(false));
    scene.app.room.recording_info.recorder = Some(2);
    scene.app.texture = Some(crate::av1::Texture::stub());
    scene.settle();
    scene.save("recording-viewer");
    assert!(scene.label("Nahrává Pavel").is_some());
    assert!(scene.label("Obsazeno").is_none() && scene.label("Nahrávat").is_none());
    scene.app.room.leave_share();
    scene.settle();
    assert!(scene.label("Nahrávat").is_none() && !grant.0.allowed());
}

#[test]
fn recording_settings_follow_the_selected_room_with_a_parked_owner() {
    let mut scene = Scene::new(1560., 1280.);
    scene.app.session = Some(Session::start("Tomáš".into(), None));
    scene.app.requesting = true;
    scene.app.find.title = "Původní".into();
    let other = crate::av1::recording::Grant::new(false);
    scene.app.room.recording = Some(other.clone());
    scene.app.room.sharing = Some(2);
    assert!(scene.app.park_active_room());
    scene.app.me = Some(1);
    scene.app.room.join(1, "Tomáš".into()).unwrap();
    scene.app.room.join(2, "Pavel".into()).unwrap();
    scene.app.find.title = "Sledovaná".into();
    scene.app.room.sharing = Some(2);
    let selected = crate::av1::recording::Grant::new(false);
    scene.app.room.recording = Some(selected.clone());
    assert!(scene.app.remote_media());
    scene.app.open_tab(Tab::Sharing);
    scene.settle();
    assert!(scene.label("Místnost · Sledovaná").is_some());
    let start = scene.label("Nahrávat MP4").unwrap();
    scene.click(start.center(), PointerButton::Primary);
    assert!(selected.0.requesting() && !selected.0.active());
    assert!(!other.0.requesting() && !other.0.active());
    selected.0.synchronize(0, Some(false));
    scene.settle();
    assert!(scene.label("Nahrávání je obsazené").is_none());
    assert!(scene.label("Nahrávat MKV").is_none());
    assert!(scene.label("Nahrávat MP4").is_none());
}

#[test]
fn recording_viewer_fits_with_telemetry_and_opens_roster() {
    let mut scene = Scene::new(963., 626.);
    scene.ctx.enable_accesskit();
    scene.app.session = Some(Session::start("Tomáš".into(), None));
    scene.app.room.join(2, "Pavel".into()).unwrap();
    scene.app.room.sharing = Some(2);
    scene.app.room.recording = Some(crate::av1::recording::Grant::new(false));
    scene.app.room.recording_info.recorder = Some(2);
    scene.app.room.recording.as_ref().unwrap().0.synchronize(0, Some(false));
    scene.app.texture = Some(crate::av1::Texture::stub());
    for w in [860., 963., 964., 1040., 1280.] {
        scene.size.x = w;
        scene.settle();
        let name = scene.label("Nahrává Pavel").unwrap();
        assert!(name.width() > 65. && name.right() < w, "{w}: {name:?}");
        assert!(scene.label("Obsazeno").is_none());
        assert!(scene.label("Nahrávat").is_none() && scene.label("REC").is_none());
        assert!(!scene.accessible.iter().any(|label| label.starts_with("Spustit nahrávání")));
        assert!(scene.accessible.iter().any(|label| label.contains("Celá obrazovka")));
        if w == 964. { scene.save("recording-964"); }
    }
    scene.size.x = 964.;
    scene.settle();
    let roster = scene.label("Nahrává Pavel").unwrap();
    scene.click(roster.center(), PointerButton::Primary);
    scene.settle();
    assert!(scene.label("V místnosti může nahrávat").is_some());
    scene.save("recording-roster");
}

#[test]
fn pause_warning_explains_recording_and_mic_before_confirming() {
    let mut scene = Scene::new(860., 590.);
    for (recording, mic, answer) in [(true, true, false), (false, false, true)] {
        scene.pause = Some((recording, mic));
        scene.settle();
        assert_eq!(scene.label("Nahrávání se ukončí").is_some(), recording);
        assert_eq!(scene.label("Mikrofon zůstane zapnutý").is_some(), mic);
        assert!(scene.pause_answer.is_none());
        if recording {
            scene.save("pause-recording");
        }
        let label = if answer { "Pozastavit sdílení" } else { "Zrušit" };
        let button = scene.shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
            _ => None,
        }).unwrap();
        scene.click(button, PointerButton::Primary);
        assert_eq!(scene.pause_answer, Some(answer));
    }
}

#[test]
fn logging_event_columns_and_filter_panel_align_in_all_themes() {
    for (index, scheme) in Scheme::ALL.into_iter().enumerate() {
        let mut scene = Scene::new(860., 590.);
        scene.app.preferences.appearance.scheme = scheme;
        scene.app.apply_appearance(&scene.ctx);
        scene.app.preferences.tab = Some(Tab::Logging);
        let row = "2026-12-30 14:05:58.836 +01:00\tINFO\tSpuštění\tv0.96.5\tpid=11632\tNačteno nastavení\n";
        scene.app.preferences.logs.fixture(row.repeat(30));
        scene.settle();
        let x = |scene: &Scene, name: &str| {
            scene.shapes.iter().find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == name => Some(t.pos.x),
                _ => None,
            }).unwrap_or_else(|| panic!("Chybí {name}"))
        };
        assert!((x(&scene,"Čas") - x(&scene,"14:05:58.836")).abs() < 1.);
        let level = x(&scene, "Úroveň");
        assert!(scene.shapes.iter().any(|s| matches!(&s.shape,
            Shape::Text(t) if t.galley.text() == "Info" && (t.pos.x - level).abs() < 1.
        )));
        assert!((x(&scene,"Událost") - x(&scene,"Načteno nastavení")).abs() < 1.);
        assert!(scene.label("Strana 1 z 2").unwrap().top() > scene.label("Událost").unwrap().bottom());
        let button = scene.label("Filtry").unwrap().center();
        scene.click(button, PointerButton::Primary);
        scene.settle();
        assert!(scene.label("Všechna spuštění").is_some());
        assert!((x(&scene,"Dnes") - x(&scene,"Spuštění")).abs() < 1.);
        scene.save(&format!("logging-filters-{index}"));
        scene.click(button, PointerButton::Primary);
        scene.settle();
        assert!(scene.label("Všechna spuštění").is_none());
    }
}

#[test]
fn logging_settings_and_storage_at_both_widths(){
    for (mode,w,h) in [("small",860.,590.),("desktop",1020.,716.)]{
        let mut scene=Scene::new(w,h);
        scene.app.preferences.tab=Some(Tab::Logging);
        scene.app.preferences.nav.section=1;
        scene.settle();
        scene.save(&format!("logging-settings-{mode}"));
        assert!(scene.label("Zapnout logování").is_some());
        assert!(scene.label("Počet uložených souborů").is_some());
        assert!(scene.label("Maximální počet souborů").is_some());
        let left = scene.label("Zapnout logování").unwrap().left();
        for name in ["Úroveň logování", "Počet uložených souborů", "Maximální počet souborů"] {
            assert!((scene.label(name).unwrap().left() - left).abs() <= 1., "{name}");
        }
        scene.app.preferences.nav.section=2;
        scene.app.preferences.logs.mock_storage();
        scene.settle();
        scene.save(&format!("logging-storage-{mode}"));
        assert!(scene.label("Otevřít složku").is_some());
        for name in ["Využité místo", "Počet souborů", "Období protokolů"] {
            assert!((scene.label(name).unwrap().left() - left).abs() <= 1., "{name}");
        }
        let pos = scene.label("Počet souborů").unwrap().center();
        scene.frame(vec![E::PointerMoved(pos), E::MouseWheel {
            unit: MouseWheelUnit::Point, delta: vec2(0., -600.), modifiers: Modifiers::NONE,
        }]);
        scene.settle();
        scene.settle();
        scene.frame(vec![E::PointerGone]);
        scene.save(&format!("logging-files-{mode}"));
        // Right-aligned text extends to the left of the galley origin.
        let edge = |name: &str| scene.shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == name => Some(t.pos.x + t.galley.rect.right()),
            _ => None,
        }).unwrap();
        let (a, b) = (edge("13,0 KiB"), edge("4,0 KiB"));
        assert!((a - b).abs() <= 1., "{mode}: {a} vs {b}");
    }
}

#[test]
fn log_list_keeps_search_and_actions_visible_at_minimum_size() {
    for (mode, w, h) in [("small", 860., 590.), ("desktop", 1020., 716.), ("wide", 1280., 850.)] {
        let mut scene = Scene::new(w, h);
        scene.app.find.title = "Herní večery".into();
        scene.app.preferences.tab = Some(Tab::Logging);
        if mode == "desktop" {
            let data = [
                ("58.615", "Spouštím BitWave"),
                ("58.722", "Načteno nastavení"),
                ("58.809", "Připraveno hlavní okno"),
                ("58.836", "První snímek okna (+257 ms)"),
            ].into_iter().map(|(time, message)| {
                format!("2026-12-30 14:05:{time} +01:00\tINFO\tSpuštění\tv0.96.5\tpid=11632\t{message}\n")
            }).collect();
            scene.app.preferences.logs.fixture(data);
            scene.settle();
            assert!(scene.label("Spouštím BitWave").is_some());
            assert!(scene.label("Starší").is_none());
            scene.save("logging-startup");
        }
        let events = [
            ("INFO", "Spouštím BitWave"),
            ("INFO", "Načteno nastavení"),
            ("WARN", "Spuštění trvalo déle než obvykle"),
            ("INFO", "Připraveno hlavní okno"),
            ("ERROR", "Nepodařilo se obnovit poslední otevřenou místnost po spuštění aplikace"),
            ("INFO", "První snímek okna (+257 ms)"),
        ];
        let data = (0..30).map(|i| {
            let (level, message) = events[i % events.len()];
            format!("2026-12-30 14:05:{i:02}.836 +01:00\t{level}\tSpuštění\tv0.96.5\tpid=11632\t{message}\n")
        }).collect();
        scene.app.preferences.logs.fixture(data);
        scene.settle();
        scene.save(&format!("logging-{mode}"));
        assert!(scene.label("Vše  30").is_some());
        assert!(scene.label("Chyby  5").is_some());
        let click = |scene: &mut Scene, name| {
            let pos = scene.label(name).unwrap_or_else(|| panic!("{mode}: {name}")).center();
            scene.click(pos, PointerButton::Primary);
        };
        assert!(scene.label("Načteno nastavení").is_some());
        click(&mut scene, "Starší");
        assert!(scene.label("Strana 2 z 2").is_some());
        click(&mut scene, "Chyby");
        assert!(scene.label("Strana 2 z 2").is_none());
        assert!(scene.label("První snímek").is_none());
        click(&mut scene, "Nepodařilo se");
        assert!(scene.label("pid=11632").is_some());
        scene.save(&format!("logging-detail-{mode}"));
        click(&mut scene, "Nepodařilo se");
        assert!(scene.label("pid=11632").is_none());
        click(&mut scene, "Hledat v událostech");
        scene.frame(vec![E::Text("nikde".into())]);
        scene.settle();
        assert!(scene.label("Nic nenalezeno").is_some());
        scene.save(&format!("logging-empty-{mode}"));
    }
}

#[test]
fn basic_and_advanced_sharing_keep_one_quality_setting() {
    let mut scene = Scene::new(860., 590.);
    scene.app.open_tab(Tab::Sharing);
    scene.settle();
    assert!(scene.label("Kodek").is_none());
    let work = scene.label("Práce").unwrap();
    scene.click(work.center(), PointerButton::Primary);
    assert_eq!(scene.app.quality.fps, 30);
    let advanced = scene.label("Pokročilé").unwrap();
    scene.click(advanced.center(), PointerButton::Primary);
    assert!(scene.label("Kodek").is_some());
    let basic = scene.label("Základní").unwrap();
    scene.click(basic.center(), PointerButton::Primary);
    assert_eq!(scene.app.quality.fps, 30);
    assert_eq!(scene.app.quality, scene.app.draft_quality);
}

#[test]
fn mixer_and_quality_popups_work_over_the_video_at_minimum_width() {
    let mut scene = Scene::new(860., 626.);
    scene.app.session = Some(Session::start("Náhled".into(), None));
    scene.app.room.join(2, "Pavel".into()).unwrap();
    scene.app.room.sharing = Some(2);
    scene.app.room.sound = true;
    scene.app.texture = Some(crate::av1::Texture::stub());
    scene.settle();
    let metric = scene.label("Výkon videa").unwrap();
    scene.click(metric.center(), PointerButton::Primary);
    assert!(scene.label("Na vyhodnocení").is_some());
    scene.save("call-tools-signal");
    scene.click(pos2(32., 200.), PointerButton::Primary);
    scene.click(pos2(860.-296.-8.-30., 30.), PointerButton::Primary);
    scene.save("call-tools-mixer");
    assert!(scene.label("Automaticky ztišeno").is_some());
    assert!(scene.label("Poslech přenosu je vypnutý").is_some());
    for name in ["Můj poslech", "Hovor", "Přenos", "Pozadí"] {
        assert!(scene.label(name).is_some(), "{name}");
    }
    let sound = scene.label("Poslech").unwrap();
    scene.click(sound.center(), PointerButton::Primary);
    assert!(scene.app.voice_settings.silent());
    assert!(scene.label("Poslech je vypnutý").is_some());
    assert!(scene.label("Můj poslech").is_some());
}

#[test]
fn theme_dpi_matrix_with_screen_share() {
    // Same native scales as Windows. Simulate the video texture, never start capture.
    let mut app = BitWave {
        me: Some(1),
        ..Default::default()
    };
    app.find.ephemeral = true;
    app.name = "Eva".into();
    app.room.join(1, app.name.clone()).unwrap();
    app.room.join(2, "Jan".into()).unwrap();
    app.add(Some((2, "Jan".into())), "Přijato".into());
    app.add(Some((1, "Eva".into())), "Odesláno".into());
    let mut cases = 0;
    for scheme in Scheme::ALL {
        let ctx = Context::default();
        app.preferences.appearance.scheme = scheme;
        for (physical_width, physical_height) in [
            (860., 590.),
            (1040., 710.),
            (1920., 1080.),
            (2560., 1440.),
            (3840., 2160.),
        ] {
            for scale in [1_f32, 1.25, 1.5, 1.75, 2.] {
                let size = vec2(physical_width / scale, physical_height / scale);
                if size.x < 860. || size.y < 590. {
                    continue;
                }
                let screen = Rect::from_min_size(Pos2::ZERO, size);
                for sharing in [false, true] {
                    app.room.sharing = sharing.then_some(2);
                    app.texture = sharing.then(crate::av1::Texture::stub);
                    let mut raw = RawInput {
                        screen_rect: Some(screen),
                        focused: true,
                        ..Default::default()
                    };
                    raw.viewports
                        .get_mut(&ViewportId::ROOT)
                        .unwrap()
                        .native_pixels_per_point = Some(scale);
                    let out = ctx.run(raw, |ctx| {
                        app.apply_appearance(ctx);
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            app.room_ui(ui, screen, 1);
                            assert!(
                                ui.min_rect().right() <= screen.right() + 1.,
                                "{scheme:?} {size:?} {sharing}"
                            );
                        });
                    });
                    assert!((out.pixels_per_point - scale).abs() < 0.01);
                    assert!(out.shapes.iter().any(|e|matches!(&e.shape,Shape::Text(t) if t.galley.text()=="Odesláno" && e.clip_rect.intersects(Rect::from_min_size(t.pos,t.galley.size())))),"{scheme:?} {size:?} {sharing}");
                    cases += 1;
                }
            }
        }
    }
    assert!(cases >= 180);
    println!("Passed {cases} combinations of native scale, size, palette and sharing state.");
}

#[test]
fn fluent_chat_real_room() {
    let mut scene = Scene::new(1580., 1234.);
    scene.save("01-chat");
    let expand = scene.label("Zobrazit celou zprávu").expect("fold control");
    let before = scene.label("What is Lorem Ipsum?").unwrap();
    scene.click(expand.center(), PointerButton::Primary);
    scene.save("02-expanded");
    let name = scene
        .shapes
        .iter()
        .rev()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == "Tomáš" => Some(t.pos),
            _ => None,
        })
        .unwrap();
    scene.click(name + vec2(-40., 10.), PointerButton::Primary);
    assert!(
        scene.label("Zobrazit celou zprávu").is_some(),
        "collapse from byline"
    );
    scene.click(
        scene.label("Zobrazit celou zprávu").unwrap().center(),
        PointerButton::Primary,
    );
    let after = scene.label("What is Lorem Ipsum?").expect("anchor visible");
    assert!(
        (before.top() - after.top()).abs() < 3.,
        "scroll drift {before:?} {after:?}"
    );
    let target = scene.label("Why do we use it?").expect("second heading");
    scene.click(target.center(), PointerButton::Secondary);
    scene.save("03-menu");
    assert!(scene.label("Kopírovat prostý text").is_some());
    let copy_as = scene.label("Kopírovat jako…").expect("export submenu");
    scene.frame(vec![E::PointerMoved(copy_as.center())]);
    scene.settle();
    scene.save("04-copy-as");
    assert!(
        scene.label("Markdown").is_some()
            && scene.label("HTML").is_some()
            && scene.label("Citaci").is_some()
    );
    assert!(scene.ctx.memory(|m| m.top_modal_layer().is_none()));
}

impl Scene {
    fn point(&mut self, point: Pos2) {
        self.frame(vec![E::PointerMoved(point)]);
        self.settle();
    }
    fn strip(&self, w: f32) -> Option<Rect> {
        self.shapes.iter().find_map(|s| match &s.shape {
            Shape::Rect(r)
                if r.rect.size() == vec2(w, 36.)
                    && r.corner_radius.nw == 8
                    && r.stroke.width == 1. =>
            {
                Some(r.rect)
            }
            _ => None,
        })
    }
}
#[test]
fn floating_actions_track_the_tile_and_allow_crossing_the_gap() {
    let mut scene = Scene::new(1490., 1010.);
    let title = scene.label("What is Lorem Ipsum?").unwrap();
    scene.point(title.center());
    let bar = scene.strip(132.).expect("own actions");
    assert!(
        (bar.right() + 6. - (title.left() - 9.)).abs() < 2.,
        "{bar:?} {title:?}"
    );
    assert_eq!(scene.label("What is Lorem Ipsum?"), Some(title));
    scene.save("19-long");
    scene.point(bar.right_center() + vec2(3., 0.));
    assert_eq!(scene.strip(132.), Some(bar));
    scene.frame(vec![E::PointerGone]);
    assert!(scene.strip(132.).is_some());
    scene.settle();
    assert!(scene.strip(132.).is_none());
    scene.point(bar.center());
    assert!(
        scene.strip(132.).is_none(),
        "empty space must not summon actions"
    );
    let incoming = scene.label("Test").unwrap();
    scene.point(incoming.center());
    let left = scene.strip(100.).expect("received actions");
    assert!(left.left() > incoming.right() && left.left() - incoming.right() < 120.);
    scene.save("20-incoming");
    scene.click(left.right_center() - vec2(18., 0.), PointerButton::Primary);
    assert!(scene.label("Připnout").is_some());
    assert!(scene.label("Smazat").is_none());
    assert!(scene.label("Upravit").is_none());
    let pin = scene.label("Připnout").unwrap();
    scene.click(pin.center(), PointerButton::Primary);
    assert_eq!(
        scene
            .ctx
            .data(|d| d.get_temp::<([u8; 32], String)>(Id::new("dispatched-reaction"))),
        Some(([2; 32], crate::net::archive::PIN.into()))
    );
}
#[test]
fn floating_more_removes_destructive_shortcut_and_keeps_confirmation() {
    let mut scene = Scene::new(1490., 1010.);
    let own = scene.label("Ahoj").unwrap();
    scene.point(own.center());
    let strip = scene.strip(132.).unwrap();
    assert!((strip.right() + 6. - (own.left() - 9.)).abs() < 2.);
    scene.save("21-short");
    scene.click(strip.right_center() - vec2(18., 0.), PointerButton::Primary);
    let del = scene.label("Smazat").expect("delete in overflow only");
    assert!(scene.label("Kopírovat odkaz na zprávu").is_some());
    scene.save("22-more");
    scene.click(del.center(), PointerButton::Primary);
    assert!(matches!(scene.app.media.menu,Some(message_actions::Menu::Delete(id)) if id==[1;32]));
    assert_eq!(scene.app.chat.front().unwrap().body, "Ahoj");
}
#[test]
fn message_link_only_seeks_after_explicit_click() {
    let mut scene = Scene::new(1390., 890.);
    let dest = history::cursor(scene.app.chat.front().unwrap()).unwrap();
    let token = reading::message_link(dest);
    assert_eq!(reading::parse_link(&token), Some(dest));
    for invalid in [
        format!("{token}1"),
        format!("a{token}"),
        "bitwave:msg/2/".into(),
        "bitwave:msg/-1/notvalid".into(),
    ] {
        assert_eq!(reading::parse_link(&invalid), None);
    }
    scene.app.chat.back_mut().unwrap().body = token;
    scene.settle();
    assert!(scene.app.media.highlight.is_none());
    scene.click(
        scene.label("Přejít na zprávu").unwrap().center(),
        PointerButton::Primary,
    );
    assert_eq!(scene.app.media.highlight.map(|t| t.0), Some(dest.1));
    scene.save("23-reference");
}
#[test]
fn small_share_chat_keeps_reply_and_edit_in_more() {
    let mut scene = Scene::new(1180., 800.);
    scene.app.chat.back_mut().unwrap().body = "Druhý návrh pošlu večer.".into();
    scene.app.room.join(2, "Pavel".into()).unwrap();
    scene.app.room.sharing = Some(2);
    scene.app.texture = Some(crate::av1::Texture::stub());
    scene.settle();
    let body = scene.label("Druhý návrh").unwrap();
    scene.point(body.center());
    scene.save("24-sharing");
    let bar = scene.strip(68.).expect("compact actions");
    assert!(bar.right() < body.left());
    scene.click(bar.right_center() - vec2(18., 0.), PointerButton::Primary);
    assert!(scene.label("Upravit").is_some() && scene.label("Odpovědět").is_some());
    scene.save("25-sharing-more");
}

#[test]
fn compact_toolbar() {
    let mut scene = Scene::new(1040., 710.);
    scene.save("05-compact");
    let button = scene.label("Aa").unwrap();
    scene.click(button.center(), PointerButton::Primary);
    scene.save("06-tools");
    let tool = scene
        .label("B")
        .filter(|r| r.top() > 500. && r.width() < 22.)
        .or_else(|| {
            scene.shapes.iter().find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == "B" => {
                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                }
                _ => None,
            })
        })
        .expect("toolbar appeared");
    let expand = scene
        .label("Zobrazit celou zprávu")
        .expect("fold control remains visible");
    assert!(
        expand.bottom() + 18. <= tool.top(),
        "toolbar occludes fold control {expand:?} {tool:?}"
    );
    let heading = scene.label("H3").expect("all 14 tools in the room input");
    assert!((heading.center().y - tool.center().y).abs() < 2.);
    assert!(scene.shapes.iter().any(|e|matches!(&e.shape,Shape::Rect(t) if t.rect.contains(tool.center())&&t.rect.contains(heading.center())&&t.rect.contains(button.center())&&t.rect.height()<100.)));
    assert!(!Popup::is_any_open(&scene.ctx));
    scene.click(tool.center() + vec2(106., 0.), PointerButton::Primary);
    assert!(scene.app.draft.starts_with("```"));
    assert!(
        scene.label("H3").is_some(),
        "manual toolbar stays open after applying a tool"
    );
    scene.click(scene.label("Aa").unwrap().center(), PointerButton::Primary);
    assert!(scene.label("H3").is_none());
}

#[test]
fn formatting_strip_wraps_inside_share_panel_and_direct_editor() {
    let mut scene = Scene::new(1180., 800.);
    scene.app.room.join(2, "Pavel".into()).unwrap();
    scene.app.room.sharing = Some(2);
    scene.app.texture = Some(crate::av1::Texture::stub());
    scene.app.chat.back_mut().unwrap().body = "Podívej se na druhý návrh.".into();
    scene.app.preferences.chat.format.pin_tools = true;
    scene.settle();
    scene.save("26-format-sharing");
    let aa = scene.label("Aa").unwrap();
    let heading = scene.label("H1").expect("headings on second row");
    assert!(heading.left() > 880. && heading.bottom() < aa.top());
    assert!(!Popup::is_any_open(&scene.ctx));
    scene.click(heading.center(), PointerButton::Primary);
    assert!(scene.app.draft.starts_with("# "));
    let mut dm = Scene::new(1140., 812.);
    dm.app = BitWave::direct_fixture();
    dm.app.preferences.appearance.scheme = Scheme::Fluent;
    dm.settle();
    let key = dm
        .shapes
        .iter()
        .rev()
        .find_map(|e| match &e.shape {
            Shape::Text(t) if t.galley.text() == "Aa" && t.pos.y < 745. => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            _ => None,
        })
        .expect("private editor Aa");
    dm.click(key, PointerButton::Primary);
    dm.save("27-format-direct");
    assert!(dm.label("H3").is_some_and(|h| h.bottom() < key.y));
}

#[test]
fn formatting_strip_keeps_text_selection_and_replies() {
    let mut scene = Scene::new(1490., 980.);
    scene.app.draft = "Příliš žluťoučký kůň".into();
    scene.app.media.reply = Some([2; 32]);
    scene.app.media.focus = true;
    scene.settle();
    scene.frame(vec![E::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::CTRL | Modifiers::COMMAND,
    }]);
    scene.settle();
    let tool = scene
        .shapes
        .iter()
        .find_map(|e| match &e.shape {
            Shape::Text(t) if t.galley.text() == "B" && t.pos.y > 500. => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            _ => None,
        })
        .expect("automatic strip for selection");
    scene.click(tool, PointerButton::Primary);
    scene.save("28-format-selection");
    assert_eq!(scene.app.draft, "**Příliš žluťoučký kůň**");
    assert_eq!(scene.app.media.reply, Some([2; 32]));
    assert!(!Popup::is_any_open(&scene.ctx));
}

#[test]
fn spelling_click_keeps_the_draft_and_attachment_action() {
    let mut scene = Scene::new(1200., 760.);
    scene.app.alerts.focused = true;
    scene.app.draft = "Dekuji, prijdu pozdeji. Ahojj".into();
    scene.app.media.focus = true;
    scene.settle();
    let bounds = scene.label("Dekuji,").expect("draft");
    scene.save("29-spelling");
    let at = pos2(bounds.left() + 14., bounds.center().y);
    for _ in 0..12 {
        scene.click(at, PointerButton::Secondary);
        if scene.label("Děkuji").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    scene.save("30-corrections");
    assert!(scene.label("Ignorovat v této zprávě").is_some());
    assert!(scene.label("Vložit přílohu ze schránky").unwrap().bottom() < bounds.top());
    assert!(scene.label("Přidat do osobního slovníku").is_some());
    assert!(scene.label("Vložit přílohu ze schránky").is_some());
    scene.click(
        scene.label("Děkuji").unwrap().center(),
        PointerButton::Primary,
    );
    assert_eq!(scene.app.draft, "Děkuji, prijdu pozdeji. Ahojj");
    let end = scene.label("Děkuji,").unwrap();
    scene.click(
        pos2(end.right() - 16., end.center().y),
        PointerButton::Secondary,
    );
    for _ in 0..30 {
        if scene.label("Hledám návrhy").is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        scene.settle();
    }
    scene.save("31-typos");
    let add = scene
        .label("Přidat do osobního slovníku")
        .expect("word action");
    scene.click(add.center(), PointerButton::Primary);
    assert!(scene.app.spellbook.words.contains("ahojj"));
    assert_eq!(scene.app.draft, "Děkuji, prijdu pozdeji. Ahojj");
}

#[test]
fn keyboard_spelling_preserves_reply_and_uses_word_before_space() {
    let mut scene = Scene::new(1170., 760.);
    scene.app.alerts.focused = true;
    scene.app.media.reply = Some([2; 32]);
    scene.app.media.focus = true;
    scene.settle();
    scene.frame(vec![E::Text("prijdu ".into())]);
    let key = |key, modifiers| E::Key {
        key,
        modifiers,
        physical_key: None,
        pressed: true,
        repeat: false,
    };
    scene.frame(vec![key(Key::Space, Modifiers::CTRL | Modifiers::COMMAND)]);
    for _ in 0..80 {
        std::thread::sleep(Duration::from_millis(4));
        scene.frame(vec![]);
        if scene.label("přijdu").is_some() {
            break;
        }
    }
    scene.settle();
    scene.save("32-keyboard");
    assert!(scene.label("přijdu").is_some());
    scene.frame(vec![key(Key::Escape, Modifiers::NONE)]);
    scene.settle();
    assert_eq!(scene.app.media.reply, Some([2; 32]));
    assert_eq!(scene.app.draft, "prijdu ");
    assert!(!Popup::is_any_open(&scene.ctx));
}

fn suggest_key(key: Key, modifiers: Modifiers) -> E {
    E::Key {
        key,
        modifiers,
        physical_key: None,
        pressed: true,
        repeat: false,
    }
}
fn await_label(scene: &mut Scene, label: &str) {
    for _ in 0..250 {
        scene.frame(vec![]);
        if scene.label(label).is_some() {
            scene.settle();
            return;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    panic!("No suggestion {label} for {}", scene.app.draft)
}
fn compose_scene(width: f32) -> Scene {
    let mut scene = Scene::new(width, 760.);
    scene.app.alerts.focused = true;
    scene.app.media.focus = true;
    scene.app.chat.pop_back();
    scene.app.chat[0].body = "Dneska můžeme začít v osm.".into();
    scene.app.chat[1].body = "Super! Pozveš mě pak do hry?".into();
    scene.settle();
    scene
}
#[test]
fn fluent_composer_does_not_grow_on_empty_enter_and_hints_only_while_writing() {
    for sharing in [false, true] {
        let mut scene = compose_scene(1180.);
        if sharing {
            scene.app.room.join(2, "Pavel".into()).unwrap();
            scene.app.room.sharing = Some(2);
            scene.app.texture = Some(crate::av1::Texture::stub());
            scene.app.media.focus = true;
            scene.settle();
        }
        let hint = "Ctrl + Enter";
        let before = scene.label("Napiš zprávu…").unwrap();
        assert!(scene.label(hint).is_none());
        scene.frame(vec![suggest_key(Key::Enter, Modifiers::NONE)]);
        scene.settle();
        assert!(scene.app.draft.is_empty());
        assert_eq!(scene.label("Napiš zprávu…"), Some(before));
        if !sharing {
            scene.save("composer-empty");
        }
        scene.frame(vec![E::Text("První odstavec.\n\nDruhý odstavec.".into())]);
        scene.settle();
        assert!(scene.label(hint).is_some());
        assert!(scene.label("První odstavec.").unwrap().top() < before.top());
        let (clip, text) = scene
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == scene.app.draft => Some((s.clip_rect, t)),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            text.galley.rows.len(),
            3,
            "short paragraphs should fit even during sharing"
        );
        assert!(
            text.pos.y >= clip.top() - 1.
                && text.pos.y + text.galley.size().y <= clip.bottom() + 1.
        );
        scene.save(if sharing {
            "composer-sharing"
        } else {
            "composer-paragraphs"
        });
        scene.ctx.memory_mut(|m| m.stop_text_input());
        scene.settle();
        assert!(scene.label(hint).is_none());
        scene.app.draft.clear();
        scene.settle();
        assert_eq!(scene.label("Napiš zprávu…"), Some(before));
    }
}

#[test]
fn suggestions_alt_number_accepts_only_visible_choices() {
    for (key, expected) in [
        (Key::Num1, "pozvánku"),
        (Key::Num2, "pozvánky"),
        (Key::Num3, "poznámky"),
    ] {
        let mut scene = compose_scene(1200.);
        scene.frame(vec![E::Text("Pošlu ti poz".into())]);
        await_label(&mut scene, "pozvánku");
        scene.frame(vec![suggest_key(key, Modifiers::ALT)]);
        assert_eq!(scene.app.draft, format!("Pošlu ti {expected}"));
        assert_eq!(scene.app.chat.len(), 2);
    }
}
#[test]
fn alt_number_previews_hidden_sentence_or_narrow_choice_before_accepting() {
    for narrow in [false, true] {
        let mut scene = compose_scene(1180.);
        if narrow {
            scene.app.room.join(2, "Pavel".into()).unwrap();
            scene.app.room.sharing = Some(2);
            scene.app.texture = Some(crate::av1::Texture::stub());
            scene.app.media.focus = true;
            scene.settle();
        }
        let (raw, first, second, expected) = if narrow {
            ("Pošlu ti poz", "pozvánku", "pozvánky", "Pošlu ti pozvánky")
        } else {
            (
                "Pošlu ti",
                "pozvánku na večer.",
                "odkaz do chatu.",
                "Pošlu ti odkaz do chatu.",
            )
        };
        scene.frame(vec![E::Text(raw.into())]);
        await_label(&mut scene, first);
        assert!(scene.label(second).is_none());
        scene.frame(vec![suggest_key(Key::Num2, Modifiers::ALT)]);
        scene.settle();
        assert_eq!(scene.app.draft, raw);
        assert!(scene.label(second).is_some());
        scene.frame(vec![suggest_key(Key::Tab, Modifiers::NONE)]);
        assert_eq!(scene.app.draft, expected);
        assert_eq!(scene.app.chat.len(), 2);
    }
}
#[test]
fn suggestions_accept_one_word_keep_selected_suffix_and_undo() {
    let mut scene = compose_scene(1200.);
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    scene.frame(vec![E::Text("Pošlu ti".into())]);
    await_label(&mut scene, "pozvánku na večer.");
    scene.frame(vec![suggest_key(Key::ArrowDown, Modifiers::NONE)]);
    scene.settle();
    assert!(scene.label("odkaz do chatu.").is_some());
    scene.frame(vec![suggest_key(Key::ArrowRight, ctrl)]);
    assert_eq!(&scene.app.draft, "Pošlu ti odkaz");
    await_label(&mut scene, "do chatu.");
    scene.save("37-word-by-word");
    // A held arrow is a repeat. Only a new physical press may accept more.
    scene.frame(vec![suggest_key(Key::ArrowRight, ctrl)]);
    assert_eq!(&scene.app.draft, "Pošlu ti odkaz");
    let mut release = suggest_key(Key::ArrowRight, ctrl);
    if let E::Key { pressed, .. } = &mut release {
        *pressed = false;
    }
    scene.frame(vec![release]);
    scene.frame(vec![suggest_key(Key::ArrowRight, ctrl)]);
    assert_eq!(&scene.app.draft, "Pošlu ti odkaz do");
    await_label(&mut scene, "chatu.");
    scene.frame(vec![suggest_key(Key::Z, ctrl)]);
    scene.settle();
    assert_eq!(&scene.app.draft, "Pošlu ti odkaz");
    assert_eq!(scene.app.chat.len(), 2);
}
#[test]
fn suggestion_latency_on_simulated_uhd_sharing() {
    let mut scene = compose_scene(1200.);
    scene.size = vec2(3840., 2160.);
    scene.app.room.join(2, "Pavel".into()).unwrap();
    scene.app.room.sharing = Some(2);
    scene.app.texture = Some(crate::av1::Texture::stub());
    scene.app.media.focus = true;
    scene.settle();
    scene.app.preferences.chat.spell.delay_ms = 0;
    let start = Instant::now();
    scene.frame(vec![E::Text("Pošlu ti poz".into())]);
    while scene.label("pozvánku").is_none() {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(1));
        scene.frame(vec![]);
    }
    let label = start.elapsed();
    let mut times = Vec::new();
    for _ in 0..80 {
        let now = Instant::now();
        scene.frame(vec![]);
        times.push(now.elapsed());
    }
    times.sort();
    println!(
        "LATENCY890 3840x2160 synthetic, no delay, first visible {label:?}, full egui frame median {:?}, p95 {:?}",
        times[40], times[76]
    );
    assert!(spell::strip::showing(&scene.ctx));
    spell::clear_private(&scene.ctx);
    assert!(!spell::strip::showing(&scene.ctx));
}
#[test]
fn feedback_during_simulated_uhd_sharing_is_persisted() {
    for accepted in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let mut scene = compose_scene(1200.);
        scene.size = vec2(3840., 2160.);
        scene.app.room.join(2, "Pavel".into()).unwrap();
        scene.app.room.sharing = Some(2);
        scene.app.texture = Some(crate::av1::Texture::stub());
        scene.app.media.focus = true;
        let opt = &mut scene.app.preferences.chat.spell;
        opt.delay_ms = 0;
        opt.adapt = true;
        opt.separate_rooms = false;
        spell::fixture_writer(&mut scene.app.spellbook, dir.path());
        scene.settle();
        scene.frame(vec![E::Text("Pošlu ti poz".into())]);
        await_label(&mut scene, "pozvánku");
        let start = Instant::now();
        scene.frame(vec![suggest_key(
            if accepted { Key::Tab } else { Key::Escape },
            Modifiers::NONE,
        )]);
        let feedback = start.elapsed();
        assert_eq!(
            scene.app.draft,
            if accepted {
                "Pošlu ti pozvánku"
            } else {
                "Pošlu ti poz"
            }
        );
        let flush = Instant::now();
        scene.app.spellbook = Default::default();
        println!(
            "WRITE890 3840x2160 synthetic, accepted={accepted}, frame {feedback:?}, drain {:?}",
            flush.elapsed()
        );
        spell::check_feedback(dir.path(), accepted);
    }
}
#[test]
fn grammar_requires_confirmation_and_preserves_undo() {
    let mut scene = compose_scene(1200.);
    scene.ctx.enable_accesskit();
    scene.frame(vec![E::Text("Deti si hrali".into())]);
    await_label(&mut scene, "Děti si hrály");
    assert_eq!(scene.app.draft, "Deti si hrali");
    scene.save("38-grammar");
    assert!(
        scene
            .accessible
            .iter()
            .any(|s| s.contains("Gramatická oprava") && s.contains("Děti si hrály")),
        "{:?}",
        scene.accessible
    );
    scene.frame(vec![suggest_key(Key::Tab, Modifiers::NONE)]);
    scene.settle();
    assert_eq!(scene.app.draft, "Děti si hrály");
    scene.frame(vec![suggest_key(
        Key::Z,
        Modifiers::CTRL | Modifiers::COMMAND,
    )]);
    scene.settle();
    assert_eq!(scene.app.draft, "Deti si hrali");
}
#[test]
fn delayed_suggestions_do_not_surface_a_superseded_prefix() {
    let mut scene = compose_scene(1060.);
    scene.app.preferences.chat.spell.delay_ms = 400;
    scene.app.preferences.chat.spell.limit = 1;
    scene.app.preferences.chat.spell.ghost = false;
    for segment in ["Pošlu ", "ti poz", "vánku", " h", "n"] {
        scene.frame(vec![E::Text(segment.into())]);
        assert!(!spell::strip::showing(&scene.ctx));
    }
    await_label(&mut scene, "hned po práci.");
    assert_eq!(scene.app.draft, "Pošlu ti pozvánku hn");
    scene.frame(vec![suggest_key(Key::Escape, Modifiers::NONE)]);
    scene.settle();
    assert!(!spell::strip::showing(&scene.ctx));
}
#[test]
fn suggestions_word_click_sentence_tab_and_undo() {
    let mut scene = compose_scene(1200.);
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    scene.frame(vec![E::Text("Jasně, pošlu ti poz".into())]);
    await_label(&mut scene, "pozvánku");
    scene.save("33-suggestion-words");
    assert!(scene.label("Tab").is_some());
    assert_eq!(scene.app.draft, "Jasně, pošlu ti poz");
    let hit = scene.label("pozvánku").unwrap();
    scene.click(hit.center(), PointerButton::Primary);
    assert_eq!(scene.app.draft, "Jasně, pošlu ti pozvánku");
    await_label(&mut scene, "hned po práci.");
    assert!(scene.label("Ctrl + →").is_some());
    scene.save("34-suggestion-sentence");
    scene.frame(vec![suggest_key(Key::ArrowDown, Modifiers::NONE)]);
    scene.settle();
    assert!(scene.label("ještě dnes večer.").is_some());
    scene.frame(vec![suggest_key(Key::Tab, Modifiers::NONE)]);
    scene.settle();
    assert_eq!(
        scene.app.draft,
        "Jasně, pošlu ti pozvánku ještě dnes večer."
    );
    scene.frame(vec![suggest_key(Key::Z, ctrl)]);
    scene.settle();
    assert_eq!(scene.app.draft, "Jasně, pošlu ti pozvánku");
    assert_eq!(scene.app.chat.len(), 2);
}
#[test]
fn escape_hides_strip_before_reply_and_tab_accepts_fix() {
    let mut scene = compose_scene(1040.);
    scene.app.media.reply = Some([2; 32]);
    scene.frame(vec![E::Text("Jasně, pošlu ti pozvnaku".into())]);
    await_label(&mut scene, "pozvánku");
    scene.save("35-suggestion-typo");
    scene.frame(vec![suggest_key(Key::Escape, Modifiers::NONE)]);
    scene.settle();
    assert!(scene.label("pozvánku").is_none());
    assert_eq!(scene.app.media.reply, Some([2; 32]));
    scene.frame(vec![E::Text("u".into())]);
    scene.frame(vec![suggest_key(Key::Backspace, Modifiers::NONE)]);
    await_label(&mut scene, "pozvánku");
    scene.frame(vec![suggest_key(Key::Tab, Modifiers::NONE)]);
    scene.settle();
    assert_eq!(scene.app.draft, "Jasně, pošlu ti pozvánku");
    assert_eq!(scene.app.media.reply, Some([2; 32]));
}
#[test]
fn suggestion_never_replaces_selection_or_paste() {
    let mut scene = compose_scene(990.);
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    scene.frame(vec![E::Paste("Pošlu ti poz".into())]);
    for _ in 0..20 {
        scene.frame(vec![]);
        std::thread::sleep(Duration::from_millis(3))
    }
    assert!(scene.label("pozvánku").is_none());
    scene.frame(vec![E::Text("v".into())]);
    await_label(&mut scene, "pozvánku");
    scene.frame(vec![suggest_key(Key::A, ctrl)]);
    scene.settle();
    assert!(scene.label("pozvánku").is_none());
    assert_eq!(scene.app.draft, "Pošlu ti pozv");
}

#[test]
fn narrow_suggestions_remain_inside_sharing_editor() {
    let mut scene = compose_scene(1180.);
    scene.app.room.join(2, "Pavel".into()).unwrap();
    scene.app.room.sharing = Some(2);
    scene.app.texture = Some(crate::av1::Texture::stub());
    scene.app.preferences.chat.grow = false;
    scene.app.media.focus = true;
    scene.settle();
    scene.frame(vec![E::Text("ahojj\nprijdu\nPošlu ti poz".into())]);
    await_label(&mut scene, "pozvánku");
    let suggestion = scene.label("pozvánku").unwrap();
    assert!(suggestion.left() > 800.);
    scene.save("36-suggestion-sharing");
    // Positional check on actual egui rows, independent of glyph rasterization.
    let (at, clip, galley) = scene
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == scene.app.draft => {
                Some((t.pos, s.clip_rect, &t.galley))
            }
            _ => None,
        })
        .expect("composer galley");
    let rows = &galley.rows;
    let last = rows.last().unwrap();
    let previous = &rows[rows.len() - 2];
    assert!(
        at.y + last.pos.y >= clip.top() - 1.5
            && at.y + last.pos.y + last.size.y <= clip.bottom() + 1.5,
        "last row {:?} at {at:?} clip {clip:?}",
        last.pos
    );
    assert!(
        at.y + previous.pos.y + previous.size.y <= clip.top() + 1.5,
        "previous {:?} at {at:?} clip {clip:?}",
        previous.pos
    );
    assert!(scene.label("jedno slovo").is_none());
    scene.frame(vec![suggest_key(Key::Tab, Modifiers::NONE)]);
    assert_eq!(scene.app.draft, "ahojj\nprijdu\nPošlu ti pozvánku");
    let mut release = suggest_key(Key::Tab, Modifiers::NONE);
    if let E::Key { pressed, .. } = &mut release {
        *pressed = false;
    }
    scene.frame(vec![release, E::Text(" hn".into())]);
    await_label(&mut scene, "hned po práci.");
    scene.frame(vec![suggest_key(Key::Tab, Modifiers::NONE)]);
    assert!(
        scene.app.draft.ends_with("pozvánku hned po práci."),
        "{:?}",
        scene.app.draft
    );
}

#[test]
fn compact_expansion_keeps_anchor() {
    let mut scene = Scene::new(1040., 710.);
    let title = scene.label("What is Lorem Ipsum?").unwrap();
    let button = scene.label("Zobrazit celou zprávu").unwrap();
    scene.click(button.center(), PointerButton::Primary);
    scene.save("07-narrow-expanded");
    let after = scene
        .label("What is Lorem Ipsum?")
        .expect("top of the expanded message stays visible");
    assert!(
        (title.top() - after.top()).abs() < 3.,
        "anchor drift {title:?} -> {after:?}"
    );
}

#[test]
fn selection_copies_only_chosen_fragment_and_preserves_emphasis() {
    let mut scene = Scene::new(1580., 1234.);
    scene
        .ctx
        .data_mut(|d| d.insert_temp(Id::new("mock-clipboard"), true));
    let line = scene.label("simply dummy text").unwrap();
    let start = line.left_top() + vec2(1., 10.);
    let end = start + vec2(174., 0.);
    let press = |pos, pressed| E::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    scene.frame(vec![E::PointerMoved(start)]);
    scene.frame(vec![press(start, true)]);
    scene.frame(vec![E::PointerMoved(end)]);
    scene.frame(vec![press(end, false)]);
    scene.settle();
    scene.frame(vec![E::Copy]);
    let key = Id::new("test-copy");
    let (plain, html, source) = scene
        .ctx
        .data_mut(|d| d.remove_temp::<(String, String, String)>(key))
        .expect("Ctrl+C");
    assert!(
        plain.starts_with("Lorem Ipsum") && plain.len() < 45,
        "{plain}"
    );
    assert!(
        html.contains("<strong>") && source.contains("**Lorem Ipsum**"),
        "{html} {source}"
    );
    scene.click(end, PointerButton::Secondary);
    scene.save("08-selection");
    let copy = scene
        .label("Kopírovat výběr")
        .expect("copy selection action");
    scene.click(copy.center(), PointerButton::Primary);
    let (again, _, _) = scene
        .ctx
        .data_mut(|d| d.remove_temp::<(String, String, String)>(key))
        .expect("menu copy");
    assert_eq!(again, plain);
}

#[test]
fn settings_search_alignment() {
    use crate::net::custom::Slot;
    use settings_nav::Destination::Page;

    for (mode, w, h) in [("small", 860_f32, 626.), ("wide", 1280., 850.)] {
        for (page, heading, width, inset) in [
            ("app", "Vzhled", (w - 40.).min(980.), 65.),
            ("room", "Nastavení místnosti", (w - 28.).min(1100.), 62.),
        ] {
            let mut s = Scene::new(w, h);
            if page == "room" {
                s.app = super::interaction::studio_fixture(Slot::Style);
                s.app.preferences.appearance.scheme = Scheme::Fluent;
            } else {
                s.app.guard_settings(Page(Tab::Look, 0, ""));
            }
            s.settle();
            let name = format!("{mode}-{page}-search");
            // The navigation also contains “Vzhled” in a smaller font.
            let label = |s: &Scene, text: &str| {
                s.shapes
                    .iter()
                    .filter_map(|e| match &e.shape {
                        Shape::Text(t) if t.galley.text() == text => {
                            Some(Rect::from_min_size(t.pos, t.galley.size()).intersect(e.clip_rect))
                        }
                        _ => None,
                    })
                    .filter(|r| r.is_positive())
                    .max_by(|a, b| a.height().total_cmp(&b.height()))
                    .unwrap_or_else(|| panic!("{name}: missing {text}"))
            };
            let title = label(&s, heading);
            let hint = label(&s, "Hledat v nastavení");
            let shortcut = label(&s, "Ctrl + F");
            let y = title.center().y;
            let right = (w + width) * 0.5 - inset;
            let left = right - 230.;
            let lens = pos2(left + 15., y - 2.);
            assert!(
                s.shapes.iter().any(|e| matches!(&e.shape, Shape::Circle(c)
                if c.radius == 6. && c.center.distance(lens) <= 1.5)),
                "{name}: missing lens"
            );
            assert!(
                hint.left() > left + 24.
                    && hint.right() < shortcut.left()
                    && shortcut.right() < right,
                "{name}: {hint:?} {shortcut:?}"
            );
            for r in [hint, shortcut] {
                assert!(
                    (r.center().y - y).abs() <= 1.5,
                    "{name}: {r:?} vs {title:?}"
                );
            }
            s.save(&name);

            s.click(hint.center(), PointerButton::Primary);
            s.frame(vec![E::Text("zvuk".into())]);
            s.settle();
            assert_eq!(s.app.preferences.nav.query, "zvuk", "{name}");
            let typed = label(&s, "zvuk");
            assert!(
                (typed.center().y - y).abs() <= 1.5
                    && typed.left_center().distance(hint.left_center()) <= 1.5,
                "{name}: {typed:?} vs {hint:?}"
            );
            s.save(&format!("{name}-typed"));

            s.click(pos2(right - 17., y), PointerButton::Primary);
            assert!(s.app.preferences.nav.query.is_empty(), "{name}");
            s.frame(vec![E::Text("z".into())]);
            assert_eq!(
                s.app.preferences.nav.query, "z",
                "{name}: clear restores focus"
            );
            s.settle();
            s.click(pos2(right - 17., y), PointerButton::Primary);
            s.click(title.center(), PointerButton::Primary);
            assert_eq!(label(&s, "Hledat v nastavení"), hint, "{name}");
            assert_eq!(label(&s, "Ctrl + F"), shortcut, "{name}");
            s.frame(vec![suggest_key(
                Key::F,
                Modifiers::CTRL | Modifiers::COMMAND,
            )]);
            s.frame(vec![E::Text("zvuk".into())]);
            assert_eq!(s.app.preferences.nav.query, "zvuk", "{name}: Ctrl + F");
            if page == "app" {
                s.settle();
                s.frame(vec![suggest_key(Key::Tab, Modifiers::NONE)]);
                s.settle();
                s.frame(vec![suggest_key(Key::Enter, Modifiers::NONE)]);
                s.settle();
                assert!(
                    s.app.preferences.nav.query.is_empty(),
                    "{name}: Tab and Enter clear"
                );
                assert_eq!(s.app.preferences.tab, Some(Tab::Look));
                s.frame(vec![E::Text("zvuk".into())]);
                s.settle();
                s.frame(vec![suggest_key(Key::Enter, Modifiers::NONE)]);
                s.settle();
                assert_eq!(s.app.preferences.tab, Some(Tab::Voice));
            }
        }
    }
}

#[test]
fn settings_textbox_alignment() {
    use crate::net::custom::Slot;
    use settings_nav::Destination::Page;

    for (mode, w, h) in [("small", 860., 626.), ("wide", 1280., 850.)] {
        let check = |s: &Scene, point: Pos2, expected: &str, focused: bool| {
            let c = swatch();
            let field = s
                .shapes
                .iter()
                .find_map(|e| match &e.shape {
                    Shape::Rect(r) if r.fill == c.input && r.rect.contains(point) => Some(r),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{mode}: missing field at {point:?}"));
            let bounds = field.rect;
            assert_eq!(bounds.height(), 34., "{mode}: {bounds:?}");
            if focused {
                assert_eq!(field.stroke.color, c.accent, "{mode}: {bounds:?}");
            }
            // The same title is also displayed in the room header and preview.
            let text = s
                .shapes
                .iter()
                .find_map(|e| match &e.shape {
                    Shape::Text(t) if t.galley.text() == expected && bounds.contains(t.pos) => {
                        Some(Rect::from_min_size(t.pos, t.galley.size()).intersect(e.clip_rect))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{mode}: missing {expected} in {bounds:?}"));
            assert!(
                text.is_positive()
                    && text
                        .left_center()
                        .distance(bounds.left_center() + vec2(10., 0.))
                        <= 1.5,
                "{mode}: {text:?} in {bounds:?}"
            );
            bounds
        };

        let mut s = Scene::new(w, h);
        s.app = super::interaction::studio_fixture(Slot::Style);
        s.app.preferences.appearance.scheme = Scheme::Fluent;
        s.settle();
        let title = s.label("Název v záhlaví").unwrap().left_bottom() + vec2(20., 24.);
        let field = check(&s, title, "Herní večery", false);
        s.click(field.right_center() - vec2(16., 0.), PointerButton::Primary);
        s.frame(vec![E::Text(" 2".into())]);
        s.settle();
        check(&s, title, "Herní večery 2", true);
        assert_eq!(s.app.media.board.style().unwrap().title, "Herní večery");
        s.save(&format!("{mode}-room-textbox"));

        let mut s = Scene::new(w, h);
        s.app.guard_settings(Page(Tab::Identity, 4, ""));
        s.settle();
        let create = s.label("Vytvořit zálohu").unwrap();
        s.click(create.center(), PointerButton::Primary);
        let hint = "Alespoň 12 znaků";
        let repeat = "Zopakuj heslo";
        let password = s.label(hint).unwrap().center();
        let confirm = s.label(repeat).unwrap().center();
        check(&s, password, hint, false);
        check(&s, confirm, repeat, false);
        let sample = "Testovací1234";
        let masked = "•".repeat(sample.chars().count());
        for point in [password, confirm] {
            s.click(point, PointerButton::Primary);
            s.frame(vec![E::Text(sample.into())]);
            s.settle();
            assert!(s.label(sample).is_none(), "{mode}: unmasked password");
            check(&s, point, &masked, true);
        }
        assert!(!s.app.identity.updating());
        assert!(s.label("Heslo zálohy").is_some() && s.label("Potvrzení hesla").is_some());
        s.save(&format!("{mode}-identity-textbox"));
    }
}

#[test]
fn settings_controls_094() {
    use crate::net::custom::Slot;

    for (mode, w, h) in [("small", 860., 626.), ("wide", 1280., 850.)] {
        let mut s = Scene::new(w, h);
        s.app = super::interaction::studio_fixture(Slot::Style);
        s.app.preferences.appearance.scheme = Scheme::Fluent;
        s.settle();
        let label = |scene: &Scene, text: &str| {
            scene
                .label(text)
                .unwrap_or_else(|| panic!("{mode}: missing {text}"))
        };
        let icon = label(&s, "Ikona místnosti…");
        assert!(
            s.shapes.iter().any(|e| matches!(&e.shape, Shape::Rect(r)
                if r.rect.contains(icon.center()) && r.rect.width() >= icon.width()
                && (r.rect.height() - 34.).abs() <= 1.)),
            "{mode}: unexpected button size around {icon:?}"
        );
        // Scroll the editor, not the live preview or the navigation pane.
        s.frame(vec![
            E::PointerMoved(icon.center()),
            E::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0., -240.),
                modifiers: Modifiers::NONE,
            },
        ]);
        s.settle();
        s.settle();
        s.frame(vec![E::PointerGone]);
        let tint = "Vlastní barva motivu";
        assert!(!s.app.room_dirty());
        s.click(label(&s, tint).center(), PointerButton::Primary);
        assert!(
            s.app.room_dirty() && s.label("Nezveřejněné změny").is_some(),
            "{mode}: enable"
        );
        assert!(s.app.media.board.style().unwrap().tint.is_none());
        s.save(&format!("{mode}-controls-switch"));
        s.click(label(&s, tint).center(), PointerButton::Primary);
        assert!(!s.app.room_dirty(), "{mode}: disable");

        // The first “Osobní” is the room theme. Opening it must not change the draft.
        s.click(label(&s, "Osobní").center(), PointerButton::Primary);
        let emerald = label(&s, "Emerald");
        assert!(
            s.label("Midnight").is_some() && !s.app.room_dirty(),
            "{mode}: open"
        );
        s.save(&format!("{mode}-controls-combo"));
        s.click(emerald.center(), PointerButton::Primary);
        assert!(
            s.label("Emerald").is_some() && s.label("Midnight").is_none(),
            "{mode}: select"
        );
        assert!(s.app.room_dirty(), "{mode}: theme draft");
        assert!(s.app.media.board.style().unwrap().scheme.is_none());
    }
}

#[test]
fn settings_hover_changes_only_the_button_under_the_pointer() {
    fn hotspot(s: &Scene, bounds: Rect) -> Option<Pos2> {
        s.shapes.iter().find_map(|e| {
            let Shape::Mesh(mesh) = &e.shape else {
                return None;
            };
            if mesh.texture_id != TextureId::default()
                || !mesh.vertices.iter().all(|v| bounds.contains(v.pos))
            {
                return None;
            }
            mesh.vertices
                .iter()
                .max_by_key(|v| v.color.a())
                .map(|v| v.pos)
        })
    }

    fn frame(s: &Scene, text: &str, height: f32) -> (Rect, Color32, Stroke) {
        let label = s
            .shapes
            .iter()
            .find_map(|e| match &e.shape {
                Shape::Text(t) if t.galley.text() == text => {
                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {text}"));
        s.shapes
            .iter()
            .find_map(|e| match &e.shape {
                Shape::Rect(r)
                    if r.rect.contains(label.center())
                        && (r.rect.height() - height).abs() <= 1.
                        && r.fill != Color32::TRANSPARENT =>
                {
                    Some((r.rect, r.fill, r.stroke))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("no frame for {text} at {label:?}"))
    }

    let mut scene = Scene::new(860., 626.);
    scene
        .app
        .guard_settings(settings_nav::Destination::Page(Tab::Voice, 1, ""));
    scene.settle();
    // Secondary action, selected and unselected painted tiles, primary action.
    let items = [
        ("Poslechnout", TEXT_BOX_HEIGHT),
        ("Drift", 91.),
        ("Rainfall", 91.),
        ("Hotovo", TEXT_BOX_HEIGHT),
    ];
    let frames = |s: &Scene| items.map(|(label, h)| frame(s, label, h));
    let idle = frames(&scene);
    let mut native = None;
    for (i, (name, _)) in items.into_iter().enumerate() {
        scene.frame(vec![E::PointerMoved(idle[i].0.center())]);
        let hot = frames(&scene);
        for j in 0..items.len() {
            if j != i {
                assert_eq!(hot[j], idle[j], "{name} affected {}", items[j].0);
            }
        }
        assert_eq!(hot[i].0, idle[i].0, "{name} moved");
        assert_ne!(hot[i].1, idle[i].1, "{name} has no hover");
        assert_eq!(hot[i].2, idle[i].2, "{name} changed its outline");
        let pos = idle[i].0.center();
        assert!(
            hotspot(&scene, idle[i].0).is_some_and(|pt| pt.distance(pos) < 8.),
            "{name} missing reveal"
        );
        if i == 0 {
            assert_ne!(hot[i].2.color, swatch().accent);
            native = Some(hot[i].1);
        }
        scene.save(&format!("hover-{i}"));
        if i == 0 {
            for (dx, side) in [(-35., "left"), (35., "right")] {
                let at = pos + vec2(dx, 0.);
                scene.frame(vec![E::PointerMoved(at)]);
                assert_eq!(frames(&scene), hot);
                assert!(hotspot(&scene, idle[i].0).is_some_and(|pt| pt.distance(at) < 6.));
                scene.save(&format!("light-{side}"));
            }
        }
        // Move into the header. PointerGone retains the interaction position
        // for the rest of the frame to support dragging out of the window.
        scene.frame(vec![E::PointerMoved(pos2(500., 90.))]);
        assert_eq!(frames(&scene), idle, "{name} stayed highlighted");
        assert!(hotspot(&scene, idle[i].0).is_none());
    }
    // A real monitor survey may add a resolution row between the idle and hover frames.
    scene.app.preferences.detector.fixed =
        Some(display_survey::Profile::basic(Some((1920, 1080)), false));
    scene
        .app
        .guard_settings(settings_nav::Destination::Page(Tab::Sharing, 2, ""));
    scene.settle();
    for (name, snapshot) in [("Vyvážený", "hover-choice"), ("Kvalita", "hover-selected")] {
        let idle = frame(&scene, name, TEXT_BOX_HEIGHT);
        scene.frame(vec![E::PointerMoved(idle.0.center())]);
        let hot = frame(&scene, name, TEXT_BOX_HEIGHT);
        assert_eq!(hot.0, idle.0);
        assert_ne!(hot.1, idle.1);
        assert_eq!(hot.2, idle.2);
        assert!(hotspot(&scene, hot.0).is_some());
        if name == "Vyvážený" {
            assert_eq!(Some(hot.1), native);
        }
        scene.save(snapshot);
        scene.frame(vec![E::PointerGone]);
        scene.frame(vec![]);
        assert_eq!(frame(&scene, name, TEXT_BOX_HEIGHT), idle);
    }

    let primary = |s: &Scene| frame(s, "Hotovo", TEXT_BOX_HEIGHT);
    let idle = primary(&scene);
    let pos = idle.0.center();
    scene.frame(vec![E::PointerMoved(pos)]);
    let hovered = primary(&scene);
    scene.frame(vec![E::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    }]);
    let pressed = primary(&scene);
    assert!(hotspot(&scene, pressed.0).is_none());
    assert_eq!(pressed.0, hovered.0);
    assert_ne!(pressed.1, hovered.1);
    assert_ne!(pressed.1, idle.1);
}

#[test]
fn settings_audio_controls_follow_the_right_edge_of_the_row_above() {
    use settings_nav::Destination::Page;
    use std::sync::atomic::Ordering;

    fn control(s: &Scene, text: &str, height: f32) -> Rect {
        let label = s.label(text).unwrap_or_else(|| panic!("missing {text}"));
        s.shapes
            .iter()
            .find_map(|e| match &e.shape {
                Shape::Rect(r)
                    if r.rect.contains(label.center())
                        && (r.rect.height() - height).abs() <= 1. =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing frame around {text} at {label:?}"))
    }

    for (mode, w, h) in [("wide", 1280., 850.), ("small", 860., 626.)] {
        let mut s = Scene::new(w, h);
        s.app.guard_settings(Page(Tab::Voice, 0, ""));
        for (mic, volume) in [(103, 100), (200, 7)] {
            s.app
                .voice_settings
                .microphone
                .store(mic, Ordering::Relaxed);
            s.app.voice_settings.volume.store(volume, Ordering::Relaxed);
            s.settle();
            for level in [mic, volume] {
                let field = control(&s, &format!("{level} %"), TEXT_BOX_HEIGHT);
                let combo = s
                    .shapes
                    .iter()
                    .find_map(|e| match &e.shape {
                        Shape::Rect(r)
                            if r.rect.width() > 200.
                                && (r.rect.height() - TEXT_BOX_HEIGHT).abs() <= 1.
                                && (field.top() - r.rect.bottom() - 8.).abs() <= 1.
                                && r.rect.x_range().contains(field.center().x) =>
                        {
                            Some(r.rect)
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("{mode}: no device above {field:?}"));
                assert!(
                    (field.right() - combo.right()).abs() <= 1.,
                    "{mode}: {field:?} {combo:?}"
                );
            }
            if mic == 103 {
                s.save(&format!("{mode}-audio-aligned"));
            }
        }
        s.app.guard_settings(Page(Tab::Voice, 1, ""));
        for (preview, action) in [(false, "Poslechnout"), (true, "Zastavit")] {
            s.app.effects.preview = preview;
            s.settle();
            let tile = control(&s, "Neon", 91.);
            let button = control(&s, action, TEXT_BOX_HEIGHT);
            assert!(
                (button.right() - tile.right()).abs() <= 1.,
                "{mode}: {button:?} {tile:?}"
            );
            if !preview {
                s.save(&format!("{mode}-ambient-aligned"));
            }
        }
    }
}

#[test]
fn settings_room_hints_follow_pending_changes_without_saving() {
    use crate::net::custom::Slot;
    use personal::Section;
    for (mode, w, h) in [("wide", 1280., 850.), ("small", 860., 626.)] {
        let mut scene = Scene::new(w, h);
        scene.app = super::interaction::studio_fixture(Slot::Style);
        scene.app.preferences.appearance.scheme = Scheme::Fluent;
        scene.app.preferences.editor.section = Section::Alerts;
        scene.settle();
        let mute_hint = "Nepřečtené zprávy se počítají";
        assert!(scene.label(mute_hint).is_none());
        let button = scene.label("Trvale").unwrap();
        scene.click(button.center(), PointerButton::Primary);
        assert!(scene.label(mute_hint).is_some());
        let privacy = scene.label("Při sdílení monitoru zůstává").unwrap();
        let details = scene.label("Jak budou oznámení fungovat").unwrap();
        assert!(privacy.bottom() <= details.top());
        scene.save(&format!("{mode}-room-muted"));
        let button = scene.label("Neztišovat").unwrap();
        scene.click(button.center(), PointerButton::Primary);
        assert!(scene.label(mute_hint).is_none());

        scene.app.preferences.editor.section = Section::Audio;
        scene.settle();
        let listen_hint = "Platí jen pro otevřený chat";
        assert!(scene.label(listen_hint).is_none());
        scene.app.preferences.editor.draft.auto_listen = Some(true);
        scene.settle();
        assert!(scene.label(listen_hint).is_some());
        scene.save(&format!("{mode}-room-listening"));

        scene.app.preferences.editor.section = Section::Video;
        scene.settle();
        assert!(scene.label("Pro tuto místnost ·").is_none());
        scene.app.preferences.editor.draft.kbps = Some(8_500);
        scene.settle();
        assert!(scene.label("Pro tuto místnost ·").is_some());
        assert!(scene.label("8,5 Mb/s").is_some());
        scene.save(&format!("{mode}-room-mixed"));
        assert!(scene.app.local.kbps.is_none() && scene.app.local.auto_listen.is_none());
        assert!(!scene.app.local.notices.muted());
    }
}

// Optional, repeatable capture of the real settings window with synthetic room data.
#[test]
fn settings_review_094() {
    if std::env::var_os("BITWAVE_FLUENT_REVIEW").is_none() {
        return;
    }
    use crate::net::custom::Slot;
    use settings_nav::Destination::Page;
    for (mode, w, h) in [("wide", 1280., 850.), ("small", 860., 626.)] {
        let mut scene = Scene::new(w, h);
        let render = |s: &mut Scene, name: &str| {
            s.settle();
            s.save(&format!("{mode}-{name}"));
        };
        let click = |s: &mut Scene, label: &str| {
            let rect = s.label(label).unwrap_or_else(|| panic!("{mode}: {label}"));
            s.click(rect.center(), PointerButton::Primary);
        };
        for (page, section, name) in [
            (Tab::Sharing, 0, "sharing"),
            (Tab::Sharing, 1, "sharing-gpu"),
            (Tab::Sharing, 2, "sharing-advanced"),
            (Tab::Voice, 0, "voice"),
            (Tab::Voice, 1, "voice-ambient"),
            (Tab::Chat, 0, "chat"),
            (Tab::Chat, 1, "chat-receipts"),
            (Tab::Chat, 2, "chat-spell"),
            (Tab::Chat, 3, "chat-format"),
            (Tab::Chat, 4, "chat-diagnostics"),
            (Tab::Shortcuts, 0, "shortcuts"),
            (Tab::General, 0, "general"),
            (Tab::Performance, 0, "performance"),
            (Tab::Network, 0, "network"),
            (Tab::Notifications, 0, "notifications"),
            (Tab::Notifications, 1, "notifications-sound"),
            (Tab::Identity, 0, "identity"),
            (Tab::Identity, 1, "identity-proof"),
            (Tab::Identity, 2, "identity-contacts"),
            (Tab::Identity, 3, "identity-history"),
            (Tab::Identity, 4, "identity-backup"),
            (Tab::Security, 0, "security"),
            (Tab::Storage, 0, "storage"),
            (Tab::Updates, 0, "updates"),
            (Tab::Look, 0, "look"),
            (Tab::Look, 1, "look-nav"),
            (Tab::Look, 2, "look-chat"),
        ] {
            scene.app.guard_settings(Page(page, section, ""));
            render(&mut scene, name);
        }
        scene.app.preferences.nav.query = "zvuk".into();
        render(&mut scene, "search");
        scene
            .app
            .guard_settings(Page(Tab::Storage, 0, "Autorské podpisy"));
        render(&mut scene, "storage-end");
        let compression = "Nastavit trvalou kompresi…";
        click(&mut scene, compression);
        assert!(scene.app.preferences.nav.confirm_storage);
        assert!(scene.label(compression).is_some());
        render(&mut scene, "storage-confirm");
        click(&mut scene, "Zrušit");
        assert!(!scene.app.preferences.nav.confirm_storage);
        assert!(scene.label(compression).is_some());
        assert!(scene.label("Zastavit další kompresi").is_none());
        scene.app.guard_settings(Page(Tab::Security, 0, ""));
        scene.settle();
        let saved = scene.app.endpoint.policy();
        click(&mut scene, "Po 15 min");
        assert!(scene.app.preferences.protection.changed());
        scene.frame(vec![
            E::PointerMoved(pos2(w * 0.6, h * 0.6)),
            E::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0., -3200.),
                modifiers: Modifiers::NONE,
            },
        ]);
        scene.settle();
        scene.settle();
        scene.frame(vec![E::PointerGone]);
        click(&mut scene, "Spravovat zařízení");
        let target = Some(Page(Tab::Identity, 2, ""));
        assert_eq!(scene.app.preferences.nav.pending, target);
        render(&mut scene, "security-confirm");
        click(&mut scene, "Zůstat");
        assert!(scene.app.preferences.nav.pending.is_none());
        assert_eq!(scene.app.preferences.tab, Some(Tab::Security));
        assert_eq!(scene.app.preferences.protection.pending.absence_minutes, 15);
        click(&mut scene, "Spravovat zařízení");
        assert_eq!(scene.app.preferences.nav.pending, target);
        click(&mut scene, "Zahodit");
        assert!(scene.app.preferences.nav.pending.is_none());
        assert_eq!(scene.app.endpoint.policy(), saved);
        assert_eq!(scene.app.preferences.tab, Some(Tab::Identity));
        assert_eq!(scene.app.preferences.nav.section, 2);
        assert!(scene.label("Zpět na zabezpečení").is_some());
        render(&mut scene, "device-target");
        scene.app = super::interaction::studio_fixture(Slot::Style);
        scene.app.preferences.appearance.scheme = Scheme::Fluent;
        let me = scene.app.my_room_key().unwrap();
        for (card, name) in [
            (Slot::Style, "shared-style"),
            (Slot::Welcome, "shared-welcome"),
            (Slot::Policy, "shared-roles"),
            (Slot::Wall, "shared-wall"),
            (Slot::Pack, "shared-pack"),
            (Slot::Profile(me), "shared-profile"),
        ] {
            scene
                .app
                .preferences
                .editor
                .studio
                .select(&scene.app.media.board, card);
            render(&mut scene, name);
            if mode == "small" {
                scene.app.preferences.editor.studio.preview_only = true;
                render(&mut scene, &format!("{name}-preview"));
            }
        }
        use personal::Section::*;
        for (part, name) in [
            (General, "room-general"),
            (Access, "room-access"),
            (Look, "room-look"),
            (Alerts, "room-alerts"),
            (Audio, "room-audio"),
            (Ambient, "room-ambient"),
            (Video, "room-video"),
        ] {
            scene.app.preferences.editor.section = part;
            render(&mut scene, name);
        }
        scene.app.preferences.editor.draft.fps = Some(30);
        scene
            .app
            .request_room_action(room_settings::Action::Page(Access));
        render(&mut scene, "room-confirm");
    }
}

#[test]
fn logging_limit_confirmation_cancels_in_every_theme() {
    for (i,scheme) in Scheme::ALL.into_iter().enumerate(){
        let mut scene=Scene::new(860.,590.);
        scene.app.preferences.appearance.scheme=scheme;
        scene.app.apply_appearance(&scene.ctx);
        scene.app.preferences.tab=Some(Tab::Logging);
        scene.app.preferences.nav.section=1;
        scene.app.preferences.logs.mock_confirmation();
        scene.settle();
        scene.save(&format!("logging-confirm-{i}"));
        assert!(scene.label("Potvrdit změnu").is_some());
        let cancel=scene.label("Zrušit").unwrap().center();
        scene.click(cancel,PointerButton::Primary);
        scene.settle();
        assert!(!scene.app.preferences.logs.pending_confirmation());
        assert_eq!(scene.app.preferences.tab,Some(Tab::Logging));
        assert!(scene.label("Maximální počet souborů").is_some());
    }
}
