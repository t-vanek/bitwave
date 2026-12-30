//! Fluent roster interactions are attached to a member in the current room.
use super::*;
use crate::net::{contacts::Relation, identity};

pub(super) struct MemberPopup {
    id: Id,
    menu: bool,
    opened: bool,
}

// Use separate area IDs for the two surfaces so that neither inherits a stale
// size, focus or click from the other. The row ID includes room and identity.
pub(super) fn trigger(
    ui: &Ui,
    hit: &Response,
    row: Rect,
    name: &str,
    moving: bool,
) -> Option<MemberPopup> {
    let ctx = ui.ctx();
    let card = hit.id.with("profile");
    let actions = hit.id.with("actions");
    let rect = row.with_min_x(hit.rect.right());
    let more = ui
        .interact(rect, hit.id.with("more"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    more.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            ui.is_enabled(),
            format!("Akce · {name}"),
        )
    });
    let keyboard = (hit.has_focus() || more.has_focus())
        && ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F10));
    let menu_click = hit.secondary_clicked() || more.secondary_clicked() || keyboard;
    if menu_click {
        Popup::open_id(ctx, actions);
    } else if more.clicked() {
        Popup::toggle_id(ctx, actions);
    } else if hit.clicked() {
        Popup::toggle_id(ctx, card);
    }
    let menu = Popup::is_id_open(ctx, actions);
    let id = if menu { actions } else { card };
    let open = menu || Popup::is_id_open(ctx, card);
    highlight(ui, hit, moving, open);
    let tint = if menu || more.hovered() || more.has_focus() {
        ui.painter()
            .rect_filled(rect.shrink2(vec2(1., 9.)), 5, swatch().selected);
        swatch().accent
    } else {
        swatch().sub
    };
    icon(ui.painter(), rect.center(), Icon::More, tint);
    let opened = menu_click || more.clicked() || hit.clicked();
    if !open {
        more.on_hover_text("Akce člena · Shift+F10");
    }
    open.then_some(MemberPopup { id, menu, opened })
}

fn highlight(ui: &Ui, hit: &Response, moving: bool, open: bool) {
    let c = swatch();
    let t = if moving {
        ui.ctx()
            .animate_bool_with_time(hit.id.with("open"), open, 0.1)
    } else {
        f32::from(u8::from(open))
    };
    let base = c.selected.gamma_multiply(t);
    let (fill, edge) = controls::interaction(hit, base, Color32::TRANSPARENT);
    ui.painter().rect(
        hit.rect.shrink(1.),
        4,
        fill,
        Stroke::new(1_f32, edge),
        StrokeKind::Inside,
    );
    controls::reveal(ui.painter(), hit, hit.rect.shrink(1.));
}

pub(super) fn speaking(ui: &Ui, at: Pos2, size: f32, right: f32, level: f32, moving: bool) {
    let p = ui.painter();
    let accent = swatch().accent;
    let pulse = if moving && motion::visible(ui, Rect::from_center_size(at, Vec2::splat(size + 6.)))
    {
        ui.ctx().request_repaint_after(Duration::from_millis(32));
        ui.input(|i| (i.time * 8.).sin() as f32 * 0.2 + 0.8)
    } else {
        1.
    };
    p.rect_stroke(
        Rect::from_center_size(at, Vec2::splat(size)).expand(2.5),
        5,
        Stroke::new(1.5 + level.sqrt(), accent.gamma_multiply(pulse)),
        StrokeKind::Inside,
    );
    // The meter follows this member's actual audio envelope.
    for (i, factor) in [0.4, 0.75, 1., 0.58].into_iter().enumerate() {
        let height = 3. + factor * if moving { 15. * level } else { 12. };
        let center = pos2(right - 21. + 4. * i as f32, at.y);
        p.rect_filled(Rect::from_center_size(center, vec2(2.5, height)), 1, accent);
    }
}

#[derive(Default)]
struct Navigation(Vec<Id>);

impl Navigation {
    fn track(&mut self, response: &Response) {
        if response.enabled() {
            self.0.push(response.id);
        }
    }

    fn item(&mut self, ui: &mut Ui, glyph: Icon, label: &str) -> bool {
        let row = context_menu::row(ui, glyph, label, matches!(glyph, Icon::Trash));
        self.track(&row);
        row.clicked()
    }

    fn navigate(&self, ui: &Ui, id: Id) {
        let Some(&first) = self.0.first() else { return };
        // A new egui area has a disabled sizing pass before its controls can focus.
        let opened = ui
            .data_mut(|d| d.remove_temp::<bool>(id.with("focus-first")))
            .is_some();
        let direction = ui.input_mut(|input| {
            if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                1
            } else if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                -1
            } else {
                0
            }
        });
        ui.memory_mut(|m| {
            if direction != 0 {
                m.move_focus(FocusDirection::None);
                let current = self.0.iter().position(|&id| m.has_focus(id));
                let next = current.map_or(0, |i| {
                    (i as isize + direction).rem_euclid(self.0.len() as isize) as usize
                });
                m.request_focus(self.0[next]);
            } else if opened {
                m.request_focus(first);
            }
        });
    }
}

impl BitWave {
    pub(super) fn member_card(
        &mut self,
        ui: &Ui,
        hit: &Response,
        peer: Peer,
        me: Peer,
        popup: MemberPopup,
        microphone: &str,
    ) {
        let MemberPopup { id, menu, opened } = popup;
        if !ui.is_enabled() || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            Popup::close_id(ui.ctx(), id);
            if ui.is_enabled() {
                hit.request_focus();
            }
            return;
        }
        let Some(m) = self.room.members.get(&peer) else {
            return;
        };
        let room_key=m.profile;
        let info = self.roster_info(m);
        let own = peer == me;
        let key = m
            .profile
            .filter(|_| info.profile || own && !self.media_locked());
        let name = m.name.clone();
        let role = key
            .map(|k| self.media.board.role_label(k))
            .unwrap_or_default();
        let c = swatch();
        let area = Popup::new(id, ui.ctx().clone(), hit, hit.layer_id)
            .open_memory(None)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .align(RectAlign::LEFT_START)
            .gap(8.);
        let width = if menu { 230. } else { 262. };
        if opened {
            ui.data_mut(|d| d.insert_temp(id.with("focus-first"), true));
        }
        context_menu::surface(ui, area, width, |ui| {
            let mut nav = Navigation::default();
            if self.effects.moving {
                let start_id = id.with("fade");
                if opened {
                    ui.data_mut(|d| d.insert_temp(start_id, Instant::now()));
                }
                if let Some(start) = ui.data(|d| d.get_temp::<Instant>(start_id)) {
                    let f = motion::progress(start, 160.);
                    if f < 1. {
                        ui.multiply_opacity(0.65 + 0.35 * f);
                        ui.ctx().request_repaint();
                    }
                }
            }
            if menu {
                ui.add(Label::new(RichText::new(&name).color(c.sub)).truncate())
                    .on_hover_text(&name);
                if nav.item(ui, Icon::Person, "Zobrazit profil") {
                    let card = hit.id.with("profile");
                    ui.data_mut(|d| d.insert_temp(card.with("focus-first"), true));
                    Popup::open_id(ui.ctx(), card);
                    return;
                }
            } else {
                let (header, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 60.), Sense::hover());
                let at = header.left_center() + vec2(27., 0.);
                if !self.media.portraits.draw(
                    ui,
                    at,
                    48.,
                    key.and_then(|k| self.media.names.avatar(&k)),
                ) {
                    avatar_sized(ui.painter(), at, &name, peer, 48.);
                }
                let title = header
                    .with_min_x(header.left() + 61.)
                    .with_max_y(header.top() + 29.);
                fit_text(ui.painter(), title, &name, 18., c.text);
                let relation = match info.relation {
                    _ if own => "Ty",
                    _ if key.is_none() => "Profil není ověřený",
                    Some(Relation::Friend) => "V přátelích",
                    Some(Relation::Incoming) => "Příchozí žádost",
                    Some(Relation::Sent) => "Žádost odeslána",
                    None => "Člen místnosti",
                };
                fit_text(
                    ui.painter(),
                    title.translate(vec2(0., 24.)),
                    relation,
                    14.,
                    c.sub,
                );
                let state = match info.presence {
                    _ if self.room.reconnecting => "Obnovování spojení…",
                    Some(Presence::Busy) => "Nerušit",
                    Some(Presence::Away) => "Pryč",
                    Some(Presence::Online) => "Online",
                    _ => "V místnosti",
                };
                let detail = if role.is_empty() {
                    state.to_owned()
                } else {
                    format!("{role} · {state}")
                };
                ui.add(Label::new(&detail).truncate()).on_hover_text(detail);
                ui.colored_label(c.sub, microphone);
                if let Some(key) = key {
                    let copy = context_menu::row(
                        ui,
                        Icon::Copy,
                        &format!("ID · {}", identity::short(&key)),
                        false,
                    )
                    .on_hover_text("Zkopírovat celé ID profilu");
                    nav.track(&copy);
                    if copy.clicked() {
                        ui.ctx().copy_text(identity::fingerprint(&key));
                    }
                }
            }
            ui.separator();
            if menu && !own && let Some(target)=room_key {
                self.member_moderation_menu(ui,target,&name);
            }
            if own {
                if nav.item(ui, Icon::Edit, "Upravit profil") {
                    self.open_tab(Tab::Room);
                    self.preferences.editor.section = personal::Section::Badge;
                    ui.close();
                }
            } else if let Some(key) = key {
                if info.friend {
                    let label = if menu { "Soukromá zpráva" } else { "Napsat" };
                    if nav.item(ui, Icon::Chat, label) {
                        self.open_roster_peer(peer, false);
                        ui.close();
                    }
                    let call = ui
                        .add_enabled_ui(info.call, |ui| {
                            context_menu::row(ui, Icon::Phone, "Zavolat", false)
                        })
                        .inner;
                    nav.track(&call);
                    if call.clicked() {
                        self.open_roster_peer(peer, true);
                        ui.close();
                    }
                    if !info.call {
                        call.on_disabled_hover_text(self.call_unavailable_reason());
                    }
                    ui.separator();
                }
                let (level, mute) = self.member_volume(ui, &key, menu);
                nav.track(&level);
                if let Some(mute) = mute {
                    nav.track(&mute);
                }
                ui.separator();
                let changed = match info.relation {
                    None if nav.item(ui, Icon::Plus, "Poslat žádost") => {
                        self.request_friendship(key, name);
                        true
                    }
                    Some(Relation::Incoming) if nav.item(ui, Icon::Check, "Přijmout žádost") => {
                        self.accept_friendship(key);
                        true
                    }
                    Some(Relation::Incoming | Relation::Sent) => {
                        let label = if info.relation == Some(Relation::Sent) {
                            "Zrušit žádost"
                        } else {
                            "Odmítnout žádost"
                        };
                        if nav.item(ui, Icon::Close, label) {
                            self.dismiss_request(key);
                            true
                        } else {
                            false
                        }
                    }
                    Some(Relation::Friend)
                        if menu && nav.item(ui, Icon::Trash, "Odebrat z přátel…") =>
                    {
                        self.confirm_roster_removal(peer);
                        ui.close();
                        false
                    }
                    _ => false,
                };
                if changed {
                    if !self.social.error.is_empty() {
                        self.error.clone_from(&self.social.error);
                    }
                    ui.close();
                }
                if !menu && nav.item(ui, Icon::Person, "Zobrazit profil") {
                    self.open_roster_contact(peer);
                    ui.close();
                }
            } else {
                ui.colored_label(c.sub, "Osobní akce nejsou dostupné.");
            }
            if menu
                && let Some(key) = key
                && nav.item(ui, Icon::Copy, "Kopírovat ID")
            {
                ui.ctx().copy_text(identity::fingerprint(&key));
                ui.close();
            }
            nav.navigate(ui, id);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Event as E;

    fn render(ctx: &Context, app: &mut BitWave, events: Vec<E>) -> FullOutput {
        let input = RawInput {
            screen_rect: Some(rect(0., 0., 840., 590.)),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                app.members_panel(ui, rect(620., 0., 220., 590.), 1);
            });
        })
    }

    fn locate(frame: &FullOutput, label: &str) -> Option<Pos2> {
        // The voice footer is painted first and repeats the active speaker's name.
        frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
                _ => None,
            })
            .min_by(|a, b| a.y.total_cmp(&b.y))
    }

    fn click(ctx: &Context, app: &mut BitWave, pos: Pos2) {
        press(ctx, app, pos, PointerButton::Primary);
    }

    fn press(ctx: &Context, app: &mut BitWave, pos: Pos2, button: PointerButton) {
        render(ctx, app, vec![E::PointerMoved(pos)]);
        for pressed in [true, false] {
            render(
                ctx,
                app,
                vec![E::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
    }

    fn room() -> (Context, BitWave, Pos2) {
        let ctx = Context::default();
        let mut app = BitWave {
            me: Some(1),
            ..Default::default()
        };
        for (id, name) in [(1, "Eva"), (2, "Ilona")] {
            app.room.join(id, name.into()).unwrap();
            app.room.members.get_mut(&id).unwrap().profile = Some([id as u8; 32]);
        }
        app.refresh_contacts();
        let first = render(&ctx, &mut app, vec![]);
        assert!(locate(&first, "Zobrazit profil").is_none());
        let point = locate(&first, "Ilona").unwrap();
        (ctx, app, point)
    }

    fn key(ctx: &Context, app: &mut BitWave, key: Key, modifiers: Modifiers) {
        render(
            ctx,
            app,
            vec![E::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
        );
    }

    #[test]
    fn moderation_menu_is_scoped_to_assigned_role_and_opens_confirmation() {
        use crate::net::custom::{Policy, Value, fixture};
        for role in [None, Some(1), Some(2)] {
            let (ctx, mut app, pos) = room();
            let mut policy = Policy::default();
            if let Some(rank) = role {
                policy.members.insert([1; 32], rank);
            }
            let board = fixture(vec![Value::Policy(policy)]);
            if role.is_none() {
                app.room.members.get_mut(&1).unwrap().profile = board.owner();
            }
            app.media.board = std::sync::Arc::new(board);
            render(&ctx, &mut app, vec![]);
            press(&ctx, &mut app, pos, PointerButton::Secondary);
            let menu = render(&ctx, &mut app, vec![]);
            assert_eq!(locate(&menu, "Spravovat roli").is_some(), role.is_none());
            let item = locate(&menu, "Moderování");
            assert_eq!(item.is_some(), role != Some(2));
            if let Some(point) = item {
                render(&ctx, &mut app, vec![E::PointerMoved(point)]);
                let actions = render(&ctx, &mut app, vec![]);
                click(&ctx, &mut app, locate(&actions, "Zakázat psaní").unwrap());
                assert!(app.media.moderation.is_some());
            }
        }
    }

    #[test]
    fn first_keyboard_open_and_switch_to_card_focus_the_first_action() {
        let (ctx, mut app, pos) = room();
        let focused_at = |point| {
            ctx.memory(|m| m.focused())
                .and_then(|id| ctx.read_response(id))
                .is_some_and(|r| r.rect.contains(point))
        };
        for _ in 0..15 {
            key(&ctx, &mut app, Key::Tab, Modifiers::NONE);
            if focused_at(pos) {
                break;
            }
        }
        assert!(focused_at(pos));
        key(&ctx, &mut app, Key::F10, Modifiers::SHIFT);
        let menu = render(&ctx, &mut app, vec![]);
        assert!(focused_at(locate(&menu, "Zobrazit profil").unwrap()));
        key(&ctx, &mut app, Key::Enter, Modifiers::NONE);
        render(&ctx, &mut app, vec![]);
        let profile = render(&ctx, &mut app, vec![]);
        let id_label = format!("ID · {}", identity::short(&[2; 32]));
        assert!(focused_at(locate(&profile, &id_label).unwrap()));
    }

    #[test]
    fn withdrawn_request_cannot_turn_a_pending_click_into_a_new_request() {
        use crate::net::social::Signal;
        let (ctx, mut app, pos) = room();
        app.room_signal([2; 32], Signal::Offer([3; 24]));
        press(&ctx, &mut app, pos, PointerButton::Secondary);
        let menu = render(&ctx, &mut app, vec![]);
        let accept = locate(&menu, "Přijmout žádost").unwrap();
        render(&ctx, &mut app, vec![E::PointerMoved(accept)]);
        for pressed in [true, false] {
            if !pressed {
                app.room_signal([2; 32], Signal::Cancel([3; 24]));
            }
            render(
                &ctx,
                &mut app,
                vec![E::PointerButton {
                    pos: accept,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
        assert!(app.roster_info(&app.room.members[&2]).relation.is_none());
        assert!(locate(&render(&ctx, &mut app, vec![]), "Poslat žádost").is_none());
    }

    #[test]
    fn context_menu_keeps_focus_and_restores_only_this_listeners_volume() {
        let (ctx, mut app, pos) = room();
        let original = crate::audio::Placement {
            volume: 137,
            pan: 10,
            distance: 45,
            ..Default::default()
        };
        app.voice_settings
            .mix
            .lock()
            .unwrap()
            .set(&[2; 32], original);
        click(&ctx, &mut app, pos);
        press(&ctx, &mut app, pos, PointerButton::Secondary);
        let menu = render(&ctx, &mut app, vec![]);
        let mute = locate(&menu, "Ztlumit u mě").unwrap();
        assert!(locate(&menu, "Poslat žádost").is_some());
        assert!(locate(&menu, "Napsat").is_none());
        assert!(locate(&menu, "Mimo hovor").is_none());
        click(&ctx, &mut app, mute);
        let restored = render(&ctx, &mut app, vec![]);
        let restore = locate(&restored, "Obnovit zvuk").unwrap();
        let focus = ctx.memory(|m| m.focused()).unwrap();
        assert!(ctx.read_response(focus).unwrap().rect.contains(restore));
        assert_eq!(
            app.voice_settings.mix.lock().unwrap().get(&[2; 32]).volume,
            0
        );
        assert_eq!(
            app.voice_settings.mix.lock().unwrap().get(&[1; 32]).volume,
            100
        );
        key(&ctx, &mut app, Key::Enter, Modifiers::NONE);
        assert_eq!(
            app.voice_settings.mix.lock().unwrap().get(&[2; 32]),
            original
        );
        key(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert!(!Popup::is_any_open(&ctx));
        key(&ctx, &mut app, Key::F10, Modifiers::SHIFT);
        let menu = render(&ctx, &mut app, vec![]);
        let copy = locate(&menu, "Kopírovat ID").unwrap();
        key(&ctx, &mut app, Key::ArrowUp, Modifiers::NONE);
        let focus = ctx.memory(|m| m.focused()).unwrap();
        assert!(ctx.read_response(focus).unwrap().rect.contains(copy));
        key(&ctx, &mut app, Key::ArrowDown, Modifiers::NONE);
        key(&ctx, &mut app, Key::Enter, Modifiers::NONE);
        render(&ctx, &mut app, vec![]);
        let profile = render(&ctx, &mut app, vec![]);
        assert!(locate(&profile, "Mimo hovor").is_some());
        assert!(locate(&profile, "Ztlumit u mě").is_none());
        assert!(!app.social.open);
        click(&ctx, &mut app, pos2(44., 40.));
        assert!(!Popup::is_any_open(&ctx));
    }

    #[test]
    fn more_and_secondary_click_follow_requests_and_require_confirmation_to_remove() {
        let (ctx, mut app, pos) = room();
        let peer = [2; 32];
        let action = |app: &mut BitWave, label: &str| {
            let frame = render(&ctx, app, vec![]);
            click(
                &ctx,
                app,
                locate(&frame, label).unwrap_or_else(|| panic!("Missing {label}")),
            );
        };
        click(&ctx, &mut app, pos2(806., pos.y));
        action(&mut app, "Poslat žádost");
        assert!(app.roster_info(&app.room.members[&2]).relation == Some(Relation::Sent));
        press(&ctx, &mut app, pos, PointerButton::Secondary);
        action(&mut app, "Zrušit žádost");
        assert!(app.roster_info(&app.room.members[&2]).relation.is_none());
        app.room_signal(peer, crate::net::social::Signal::Offer([3; 24]));
        press(&ctx, &mut app, pos, PointerButton::Secondary);
        action(&mut app, "Přijmout žádost");
        assert!(app.roster_info(&app.room.members[&2]).friend);
        press(&ctx, &mut app, pos, PointerButton::Secondary);
        action(&mut app, "Zavolat");
        assert!(!app.social.open && !app.dm_calling());
        action(&mut app, "Odebrat z přátel…");
        assert!(app.social.open && !app.social.conversations);
        assert!(app.roster_info(&app.room.members[&2]).friend);
    }

    #[test]
    fn menu_is_scoped_to_identity_and_own_profile_has_no_remote_actions() {
        let (ctx, mut app, pos) = room();
        press(&ctx, &mut app, pos, PointerButton::Secondary);
        let menu = render(&ctx, &mut app, vec![]);
        assert!(locate(&menu, "Kopírovat ID").is_some());
        app.room.members.get_mut(&2).unwrap().profile = None;
        let frame = render(&ctx, &mut app, vec![]);
        assert!(locate(&frame, "Kopírovat ID").is_none());
        click(&ctx, &mut app, pos);
        let card = render(&ctx, &mut app, vec![]);
        assert!(locate(&card, "Profil není ověřený").is_some());
        assert!(locate(&card, "Poslat žádost").is_none());
        assert!(locate(&card, "Hlasitost uživatele").is_none());
        let me = locate(&card, "Eva  ·  Ty").unwrap();
        press(&ctx, &mut app, me, PointerButton::Secondary);
        let menu = render(&ctx, &mut app, vec![]);
        assert!(locate(&menu, "Upravit profil").is_some());
        assert!(locate(&menu, "Ztlumit u mě").is_none());
        let pos = locate(&menu, "Kopírovat ID").unwrap();
        render(&ctx, &mut app, vec![E::PointerMoved(pos)]);
        let mut copied = false;
        for pressed in [true, false] {
            let out = render(
                &ctx,
                &mut app,
                vec![E::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
            );
            copied |= out.platform_output.commands.iter().any(|cmd| {
                matches!(cmd, OutputCommand::CopyText(text) if text == &identity::fingerprint(&[1; 32]))
            });
        }
        assert!(copied);
    }

    #[test]
    fn fluent_card_keeps_the_voice_group_first_and_follows_the_verified_identity() {
        let ctx = Context::default();
        let mut a = BitWave {
            me: Some(1),
            ..Default::default()
        };
        a.room.join(1, "Eva".into()).unwrap();
        a.room.join(2, "Ilona".into()).unwrap();
        a.room.members.get_mut(&1).unwrap().profile = Some([1; 32]);
        a.room.members.get_mut(&2).unwrap().listening = true;
        a.refresh_contacts();
        activate(Appearance {
            scheme: Scheme::Fluent,
            ..Default::default()
        });
        let first = render(&ctx, &mut a, vec![]);
        let point = locate(&first, "Ilona").unwrap();
        assert!(locate(&first, "V HOVORU  ·  1").unwrap().y < point.y);
        assert!(locate(&first, "ONLINE  ·  1").unwrap().y > point.y);
        assert!(locate(&first, "V místnosti").is_some());
        click(&ctx, &mut a, point);
        let label = "Hlasitost uživatele";
        assert!(locate(&render(&ctx, &mut a, vec![]), label).is_none());
        a.room.members.get_mut(&2).unwrap().profile = Some([2; 32]);
        render(&ctx, &mut a, vec![]);
        click(&ctx, &mut a, point);
        let card = render(&ctx, &mut a, vec![]);
        assert!(locate(&card, label).is_some());
        assert!(locate(&card, "Soukromá zpráva").is_none());
        assert!(locate(&card, "Zavolat").is_none());
        assert!(!a.social.open);
        // The slider sits one row below the volume caption. It must leave the
        // popup open and adjust only this member, even if the peer ID is reused.
        let slider = locate(&card, label).unwrap() + vec2(-20., 24.);
        click(&ctx, &mut a, slider);
        assert!(locate(&render(&ctx, &mut a, vec![]), label).is_some());
        {
            let mix = a.voice_settings.mix.lock().unwrap();
            assert!(mix.get(&[2; 32]).volume < 80);
            assert_eq!(mix.get(&[1; 32]).volume, 100);
            assert_eq!(mix.get(&[3; 32]).volume, 100);
        }
        a.room.members.get_mut(&2).unwrap().profile = Some([3; 32]);
        assert!(locate(&render(&ctx, &mut a, vec![]), label).is_none());
        click(&ctx, &mut a, point);
        let card = render(&ctx, &mut a, vec![]);
        click(&ctx, &mut a, locate(&card, "Zobrazit profil").unwrap());
        assert!(a.social.open);
        activate(Appearance {
            scheme: Scheme::Emerald,
            ..Default::default()
        });
    }
}
