//! Render actual egui meshes with a test-only rasterizer. No desktop capture,
//! user profile, clipboard, connection or graphics device required.
use super::*;
use crate::net::archive::{Details, Post};
use eframe::egui::{Event as E, epaint::Primitive};
use std::collections::HashMap;

#[derive(Default)]
struct Scene {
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
                CentralPanel::default()
                    .frame(Frame::NONE.fill(swatch().bg))
                    .show(ctx, |ui| {
                        self.app.room_ui(ui, ui.max_rect(), 1);
                    });
                if self.app.social.open {
                    self.app.social_ui(ctx);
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
            for tri in m.indices.chunks_exact(3) {
                let [a, b, c] = [0, 1, 2].map(|i| m.vertices[tri[i] as usize]);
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
