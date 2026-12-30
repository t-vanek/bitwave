use super::*;
use crate::net::archive::{Change, Hash, PIN};

use crate::emoji::QUICK as EMOJI;
pub(super) enum Menu {
    Choose(Hash),
    React(Hash),
    Windows(Hash, String, bool),
    Edit(Hash, String),
    StopSharing(Hash),
    Delete(Hash),
}

pub(super) fn stoppable_file(meta: &media::Meta) -> Option<&crate::files::Meta> {
    meta.details.stoppable_file(meta.mine)
}

pub(super) fn file_time(stamp: u64) -> String {
    let (day, time) = bubbles::local_time(stamp);
    day.map_or_else(String::new, |d| {
        format!("{} · {time}", d.format("%-d. %-m. %Y"))
    })
}
pub(super) fn stop_confirmation(
    ui: &mut Ui,
    file: &crate::files::Meta,
    stamp: u64,
) -> Option<bool> {
    let mut answer = None;
    ui.heading("Ukončit sdílení souboru?");
    settings_ui::card(ui, |ui| {
        ui.label(
            RichText::new(file.name.as_str())
                .color(swatch().text)
                .strong(),
        );
        settings_ui::hint(
            ui,
            &format!("{}  ·  {}", crate::files::size(file.size), file_time(stamp)),
        );
    });
    ui.label("Po synchronizaci přestanou soubor nabízet i ostatní členové místnosti. Zastaví se také probíhající stahování.");
    settings_ui::hint(
        ui,
        "Zpráva a stažené kopie zůstanou. Pro nové sdílení musíš soubor poslat znovu.",
    );
    ui.horizontal(|ui| {
        if ui.action_button("Zrušit").clicked() {
            answer = Some(false);
        }
        if ui
            .action_button(RichText::new("Ukončit sdílení").color(ROSE))
            .clicked()
        {
            answer = Some(true);
        }
    });
    answer
}

const SLOT: f32 = 32.;
const GAP: f32 = 6.;
const HEIGHT: f32 = 36.;
const FADE: f64 = 0.120;
const GRACE: f64 = 0.180;
const COMPACT: &[(Icon, &str)] = &[(Icon::Smile, "Reagovat"), (Icon::More, "Další možnosti")];
const RECEIVED: &[(Icon, &str)] = &[
    (Icon::Smile, "Reagovat"),
    (Icon::Reply, "Odpovědět"),
    (Icon::More, "Další možnosti"),
];
const OWN: &[(Icon, &str)] = &[
    (Icon::Smile, "Reagovat"),
    (Icon::Reply, "Odpovědět"),
    (Icon::Edit, "Upravit"),
    (Icon::More, "Další možnosti"),
];

fn width(buttons: &[(Icon, &str)]) -> f32 {
    buttons.len() as f32 * SLOT + 4.
}

// Reserve space before wrapping. Pointing at a message must never reflow its text.
pub(super) fn margin(row: f32, editable: bool) -> f32 {
    let buttons = if row >= 680. {
        if editable { OWN } else { RECEIVED }
    } else {
        COMPACT
    };
    width(buttons) + GAP + 2.
}

#[derive(Clone, Copy)]
pub(super) struct Toolbar {
    pub bar: Rect,
    buttons: &'static [(Icon, &'static str)],
    base: Id,
    pub amount: f32,
}
impl Toolbar {
    fn layout(row: Rect, tile: Rect, clip: Rect, mine: bool, editable: bool, base: Id) -> Self {
        let full = if editable { OWN } else { RECEIVED };
        let space = if mine {
            tile.left() - row.left()
        } else {
            row.right() - tile.right()
        };
        let buttons = if row.width() < 480. || space < width(full) + GAP {
            COMPACT
        } else {
            full
        };
        let w = width(buttons);
        let x = if mine {
            tile.left() - GAP - w
        } else {
            tile.right() + GAP
        };
        let y = tile
            .top()
            .max(clip.top() + 2.)
            .min(clip.bottom() - HEIGHT - 2.);
        Self {
            bar: rect(x, y, w, HEIGHT),
            buttons,
            base,
            amount: 0.,
        }
    }
    fn overflow(&self) -> Id {
        self.base.with("more")
    }
    fn button(&self, i: usize) -> Rect {
        rect(
            self.bar.left() + 2. + i as f32 * SLOT,
            self.bar.top() + 2.,
            SLOT,
            SLOT,
        )
    }
    pub fn paint(
        self,
        ui: &Ui,
        tile: Rect,
        line: &Line,
        a: reading::Actions,
        media: &mut media::Panel,
    ) {
        let s = swatch();
        let id = a.target.1;
        let popup = self.overflow();
        let opened = Popup::is_id_open(ui.ctx(), popup);
        // Rich text and attachment menus handle the same secondary click earlier in this frame.
        if !opened && Popup::is_any_open(ui.ctx()) {
            return;
        }
        if !opened && ui.rect_contains_pointer(tile) && ui.input(|i| i.pointer.secondary_clicked())
        {
            media.menu = Some(Menu::Choose(id));
            return;
        }
        let mut p = ui.painter().clone();
        p.multiply_opacity(self.amount);
        p.add(
            epaint::Shadow {
                offset: [0, 3],
                blur: 10,
                spread: 0,
                color: Color32::from_black_alpha(85),
            }
            .as_shape(self.bar, 8),
        );
        p.rect(
            self.bar,
            8,
            s.card.lerp_to_gamma(s.text, 0.038),
            Stroke::new(1_f32, s.border.lerp_to_gamma(s.text, 0.12)),
            StrokeKind::Inside,
        );
        for (i, &(glyph, label)) in self.buttons.iter().enumerate() {
            let r = self.button(i);
            let hit = ui
                .interact(r, self.base.with(i), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
            let more = matches!(glyph, Icon::More);
            let selected = more && opened;
            let hot = hit.hovered() || hit.has_focus() || selected;
            let base = if selected {
                s.selected
            } else {
                Color32::TRANSPARENT
            };
            let (fill, border) = controls::interaction(&hit, base, Color32::TRANSPARENT);
            p.rect(r, 6, fill, Stroke::new(1_f32, border), StrokeKind::Inside);
            controls::reveal(&p, &hit, r);
            icon(&p, r.center(), glyph, if hot { s.accent } else { s.text });
            if hit.clicked() {
                if more {
                    if opened {
                        Popup::close_id(ui.ctx(), popup);
                    } else {
                        let x = if line.meta.as_ref().is_some_and(|m| m.mine) {
                            self.bar.right() - 226.
                        } else {
                            self.bar.left()
                        };
                        let pos = if self.buttons.len() == COMPACT.len() {
                            // Keep the drop-down in the chat pane alongside shared video.
                            let clip = ui.clip_rect();
                            let x = x.clamp(
                                clip.left() + 2.,
                                (clip.right() - 228.).max(clip.left() + 2.),
                            );
                            let below = self.bar.bottom().max(tile.bottom()) + 5.;
                            let y = if below + 226. <= clip.bottom()
                                && below - self.bar.bottom() < 100.
                            {
                                below
                            } else if self.bar.top() - 232. >= clip.top() {
                                self.bar.top() - 232.
                            } else {
                                self.bar.bottom() + 5.
                            };
                            pos2(x, y)
                        } else {
                            pos2(x, self.bar.bottom() + 5.)
                        };
                        reading::open_at(ui, popup, pos);
                    }
                } else {
                    perform(glyph, line, id, a.editable, media);
                }
            }
            if !opened {
                hit.on_hover_text(label);
            }
        }
        // The small menu contains only actions not already on the bar.
        let mut action = None;
        reading::popup_menu(ui, popup, Rect::NOTHING, None, |ui| {
            if self.buttons.len() == COMPACT.len() {
                if reading::item(ui, Icon::Reply, "Odpovědět", false) {
                    action = Some(Icon::Reply);
                }
                if a.editable && reading::item(ui, Icon::Edit, "Upravit", false) {
                    action = Some(Icon::Edit);
                }
                ui.separator();
            }
            if !line.body.is_empty() && reading::item(ui, Icon::Copy, "Kopírovat", false) {
                paste::copy(
                    ui.ctx(),
                    &line.body,
                    media.format.markdown && line.meta.as_ref().is_some_and(|m| m.details.markdown),
                );
                ui.close();
            } else if line.body.is_empty()
                && let Some(file) = line.meta.as_ref().and_then(|m| m.details.file.as_ref())
                && reading::item(ui, Icon::Copy, "Kopírovat název", false)
            {
                ui.ctx().copy_text(file.name.clone());
                paste::feedback(ui.ctx());
                ui.close();
            }
            if let Some(glyph) = reading::secondary(ui, a) {
                action = Some(glyph);
            }
            if action.is_some() {
                ui.close();
            }
        });
        if let Some(glyph) = action {
            perform(glyph, line, id, a.editable, media);
        }
    }
}

// One owner per conversation. A dormant action strip never has invisible hit zones.
#[derive(Default)]
pub(super) struct Hover {
    owner: Option<Id>,
    since: f64,
    last: f64,
}
impl Hover {
    pub fn track(
        &mut self,
        ui: &Ui,
        row: Rect,
        tile: Rect,
        mine: bool,
        a: reading::Actions,
        moving: bool,
    ) -> Option<Toolbar> {
        let base = ui.id().with(("message-actions", a.target.1));
        let mut strip = Toolbar::layout(row, tile, ui.clip_rect(), mine, a.editable, base);
        let popup = strip.overflow();
        let open = Popup::is_id_open(ui.ctx(), popup);
        if !ui.is_enabled() || (Popup::is_any_open(ui.ctx()) && !open) {
            if self.owner == Some(base) {
                self.owner = None;
            }
            return None;
        }
        let now = ui.input(|i| i.time);
        let active = self.owner == Some(base);
        let bridge = strip.bar.expand2(vec2(GAP, 0.));
        let over = ui.rect_contains_pointer(tile)
            || open
            || active
                && (ui.rect_contains_pointer(bridge)
                    || ui.memory(|m| (0..strip.buttons.len()).any(|i| m.has_focus(base.with(i)))));
        if over {
            if !active {
                self.owner = Some(base);
                self.since = now;
            }
            self.last = now;
        } else if !active {
            return None;
        } else {
            let left = GRACE - (now - self.last);
            if left <= 0. || now < self.last {
                self.owner = None;
                return None;
            }
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(left));
        }
        strip.amount = if moving && ui.style().animation_time > 0. {
            ((now - self.since) / FADE).clamp(0., 1.) as f32
        } else {
            1.
        };
        if strip.amount < 1. {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        Some(strip)
    }
}

pub(super) fn perform(
    glyph: Icon,
    line: &Line,
    id: Hash,
    editable: bool,
    media: &mut media::Panel,
) {
    if matches!(glyph, Icon::Edit | Icon::Trash) && !editable {
        return;
    }
    match glyph {
        Icon::Smile => media.menu = Some(Menu::React(id)),
        Icon::Reply => {
            media.reply = Some(id);
            media.focus = true;
        }
        Icon::Pin => media.reaction = Some((id, PIN.into())),
        Icon::Edit => media.menu = Some(Menu::Edit(id, edit_text(line))),
        Icon::Trash => media.menu = Some(Menu::Delete(id)),
        Icon::Stop if line.meta.as_ref().and_then(stoppable_file).is_some() => {
            media.menu = Some(Menu::StopSharing(id))
        }
        _ => {}
    }
}
fn edit_text(line: &Line) -> String {
    line.legacy_media()
        .map_or(line.body.as_str(), |(_, caption)| caption)
        .to_owned()
}

pub(super) fn find(lines: &VecDeque<Line>, id: Hash) -> Option<&Line> {
    lines
        .iter()
        .find(|line| line.meta.as_ref().is_some_and(|m| m.details.id == id))
}
pub(super) fn quote(
    lines: &VecDeque<Line>,
    id: Hash,
    names: &crate::net::archive::names::Names,
) -> String {
    let Some(line) = find(lines, id) else {
        return "Původní zpráva není dostupná".into();
    };
    if line.meta.as_ref().is_some_and(|m| m.details.deleted) {
        return "Původní zpráva byla smazána".into();
    }
    let name = line.display_name(names);
    let text = if let Some((id, caption)) = line.legacy_media() {
        if caption.is_empty() {
            id.label()
        } else {
            caption
        }
    } else if line.body.is_empty() {
        line.meta
            .as_ref()
            .and_then(|m| m.details.file.as_ref())
            .map_or("Obrázek nebo GIF", |f| f.name.as_str())
    } else {
        line.body.as_str()
    };
    let mut excerpt = text
        .chars()
        .take(64)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>();
    if text.chars().nth(64).is_some() {
        excerpt.push('…');
    }
    format!("{name}  ·  {excerpt}")
}

impl BitWave {
    pub(super) fn send_change(&mut self, change: Change) -> bool {
        if self
            .session
            .as_ref()
            .is_some_and(|s| s.tx.try_send(Input::Change(change)).is_ok())
        {
            true
        } else {
            self.error = "Změnu zprávy se nepodařilo odeslat.".into();
            false
        }
    }
    pub(super) fn reply_bar(&mut self, ui: &mut Ui, r: Rect) -> f32 {
        let Some(id) = self.media.reply else {
            return 0.;
        };
        let p = ui.painter();
        p.rect_filled(r, radius(8), swatch().field);
        p.rect_filled(
            rect(r.left(), r.top() + 5., 3., r.height() - 10.),
            2,
            swatch().accent,
        );
        let clipped = p.with_clip_rect(ui.clip_rect().intersect(r.shrink2(vec2(38., 0.))));
        text(p, r.left() + 12., r.center().y, "↩", 18., swatch().accent);
        crate::emoji::inline(
            &clipped,
            r.left() + 38.,
            r.center().y,
            &format!("Odpovídáš  ·  {}", quote(&self.chat, id, &self.media.names)),
            14.,
            swatch().text,
        );
        if button(
            ui,
            rect(r.right() - 34., r.top() + 2., 32., 32.),
            "×",
            None,
            swatch().field,
            swatch().sub,
        ) || ui.input(|i| i.key_pressed(Key::Escape))
            && !spell::strip::active(ui, ui.make_persistent_id("Napiš zprávu…"))
            && !Popup::is_any_open(ui.ctx())
            && self.media.menu.is_none()
        {
            self.media.reply = None;
        }
        43.
    }
    pub(super) fn message_dialogs(&mut self, ctx: &Context) {
        if let Some((id, i)) = self.media.reaction.take() {
            #[cfg(test)]
            ctx.data_mut(|d| d.insert_temp(Id::new("dispatched-reaction"), (id, i.clone())));
            if self.send_change(Change::React(id, i.clone())) {
                reading::remember(ctx, &i);
            }
        }
        let Some(mut menu) = self.media.menu.take() else {
            return;
        };
        let id = match menu {
            Menu::Choose(id)
            | Menu::React(id)
            | Menu::Windows(id, _, _)
            | Menu::Edit(id, _)
            | Menu::StopSharing(id)
            | Menu::Delete(id) => id,
        };
        let Some(line) = find(&self.chat, id) else {
            return;
        };
        let Some(meta) = &line.meta else { return };
        let details = &meta.details;
        if details.deleted || self.me.is_none() {
            return;
        }
        let hide=self.my_room_key().and_then(|me|moderation::Prompt::hide(&self.media.board,me,meta.key,id));
        let editable = meta.mine && details.editable;
        let sharing = stoppable_file(meta);
        let only_reactions = matches!(menu, Menu::React(_));
        let mut next = None;
        let mut change = None;
        let mut close = false;
        let modal=Self::dialog("message-actions").show(ctx,|ui|{
            Self::dialog_style(ui);
            ui.set_width(384.);
            match &mut menu{
                Menu::Choose(_) | Menu::React(_)=>{
                    ui.heading(if only_reactions {"Reakce na zprávu"} else {"Možnosti zprávy"});
                    settings_ui::card(ui,|ui|{
                        let preview=quote(&self.chat,id,&self.media.names);
                        ui.add(Label::new(RichText::new(&preview).color(swatch().text)).truncate()).on_hover_text(preview);
                    });
                    if !only_reactions {
                        ui.add_space(4.);
                        ui.horizontal(|ui|{
                            if ui.action_button(RichText::new("↩  Odpovědět").color(swatch().accent)).clicked(){
                                self.media.reply=Some(id);
                                self.media.focus=true;
                                close=true;
                            }
                            if ui.action_button(if details.pin()==Some(true) {"Odepnout"} else {"Připnout"}).clicked(){
                                change=Some(Change::React(id,PIN.into()));
                            }
                            if editable{
                                if ui.action_button("Upravit").clicked(){next=Some(Menu::Edit(id,edit_text(line)));}
                                if ui.action_button(RichText::new("Smazat").color(ROSE)).clicked(){next=Some(Menu::Delete(id));}
                            }
                        });
                        if hide.is_some() && ui.action_button("Skrýt zprávu v místnosti…").clicked(){
                            self.media.moderation=hide;
                            close=true;
                        }
                        if sharing.is_some() && ui.action_button(RichText::new("Ukončit sdílení souboru").color(ROSE)).clicked() {
                            next = Some(Menu::StopSharing(id));
                        }
                        ui.separator();
                        settings_ui::heading(ui,"Reakce");
                    }
                    settings_ui::hint(ui,"Dalším kliknutím reakci odebereš.");
                    ui.spacing_mut().button_padding=vec2(4.,4.);
                    let mut iter=EMOJI.chars().enumerate();
                    for _ in 0..4{
                        ui.horizontal(|ui|{
                            for (i,ch) in iter.by_ref().take(8){
                                let mine=details.selected&(1<<i)!=0;
                                if crate::emoji::button(ui,&ch.to_string(),mine){
                                    change=Some(Change::React(id,ch.to_string()));
                                }
                            }
                        });
                    }
                    ui.horizontal(|ui|{
                        if ui.action_button("Zavřít").clicked(){close=true;}
                        if ui.action_button(RichText::new("Emoji Windows   ·   Win + .").color(swatch().accent)).clicked(){next=Some(Menu::Windows(id,String::new(),true));}
                    });
                }
                Menu::Windows(_,text,open)=>{
                    ui.heading("Reakce z Windows");
                    ui.label("Vyber jedno emoji. Stejnou reakcí svůj hlas odebereš.");
                    let field=crate::emoji::edit(ui,text,|e|e.desired_width(380.).char_limit(48).hint_text("Win + tečka"));
                    if std::mem::take(open){field.request_focus();crate::emoji::open();}
                    ui.horizontal(|ui|{
                        if ui.action_button("Zpět").clicked(){next=Some(Menu::Choose(id));}
                        if ui.action_button("Otevřít panel").clicked(){field.request_focus();crate::emoji::open();}
                        if ui.add_enabled(crate::emoji::valid(text),settings_ui::primary("Potvrdit")).clicked(){
                            change=Some(Change::React(id,text.clone()));
                        }
                    });
                }
                Menu::Edit(_,text) if editable=>{
                    let external=line.legacy_media();
                    let attachment=meta.image.is_some() || details.file.is_some() || external.is_some();
                    ui.heading(if attachment{"Upravit popisek"}else{"Upravit zprávu"});
                    let submit=self.preferences.chat.dialog(ui,ui.make_persistent_id(("edit-message",id)),text,"Text zprávy…",380.,spell::Input::room(&mut self.spellbook,self.tab_id,&self.room).in_room(self.effects.room_key));
                    let message=external.map_or_else(||text.clone(),|(item,_)|item.message(text));
                    let too_long=message.chars().count()>CHAT_LIMIT;
                    if too_long { ui.colored_label(ROSE,"Zkrať text na nejvýše 16 384 znaků včetně označení média."); }
                    let ok=!too_long && (attachment||!message.trim().is_empty()) && message!=line.body;
                    ui.horizontal(|ui|{
                        if ui.action_button("Zrušit").clicked(){close=true;}
                        if ui.add_enabled(ok,settings_ui::primary("Uložit změny")).clicked()
                        ||ok && submit {
                            change=Some(Change::Edit(id,message));
                        }
                    });
                }
                Menu::StopSharing(_) => {
                    let Some(file) = sharing else { close = true; return; };
                    match stop_confirmation(ui, file, line.stamp) {
                        Some(true) => change = Some(Change::StopSharing(id)),
                        Some(false) => close = true,
                        None => {}
                    }
                }
                Menu::Delete(_) if editable=>{
                    ui.heading("Smazat zprávu pro všechny?");
                    ui.add(Label::new(RichText::new(quote(&self.chat,id,&self.media.names)).color(swatch().text)).truncate());
                    ui.label("Po synchronizaci zmizí i příloha a reakce. Uložené kopie mimo BitWave mohou zůstat.");
                    ui.horizontal(|ui|{
                        if ui.action_button("Zrušit").clicked(){close=true;}
                        if ui.action_button(RichText::new("Smazat zprávu").color(ROSE)).clicked(){change=Some(Change::Delete(id));}
                    });
                }
                _=>close=true,
            }
        });
        if let Some(change) = change {
            if let Change::React(_, ref glyph) = change {
                reading::remember(ctx, glyph);
            }
            close = self.send_change(change);
        }
        if !close && !modal.should_close() {
            self.media.menu = Some(next.unwrap_or(menu));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        files::{Lifetime, Meta, Validity},
        net::archive::{Details, Post},
    };
    use eframe::egui::Event as UiEvent;

    #[test]
    fn only_author_can_open_stop_confirmation_on_an_active_offer() {
        let id = [41; 32];
        for (mine, editable, validity, visible) in [
            (true, true, Lifetime::Day.start(), true),
            (true, true, Validity::Original, true),
            (true, true, Validity::Legacy, true),
            (true, true, Validity::Until(1), false),
            (false, true, Validity::Original, false),
            (true, false, Validity::Original, false),
        ] {
            let ctx = Context::default();
            let mut app = BitWave {
                me: Some(1),
                ..Default::default()
            };
            app.chat.push_back(Line::from(Post {
                key: [4; 32],
                name: "Eva".into(),
                stamp: 1,
                body: "Popisek".into(),
                mine,
                image: None,
                historical: true,
                details: Details {
                    id,
                    editable,
                    file: Some(Box::new(Meta {
                        name: "Dokument.pdf".into(),
                        validity,
                        size: 12,
                        token: [3; 32],
                        root: [6; 32],
                        hash: [7; 32],
                    })),
                    ..Default::default()
                },
            }));
            let pos = pos2(if mine { 660. - 231. } else { 231. }, 111.);
            for pressed in [None, Some(true), Some(false)] {
                let mut events = vec![UiEvent::PointerMoved(pos)];
                if let Some(pressed) = pressed {
                    events.push(UiEvent::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    });
                }
                let out = ctx.run(
                    RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            app.chat[0].draw(ui, 660., app.me, &mut app.media, &app.chat, false);
                        });
                    },
                );
                assert_eq!(
                    out.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Ukončit sdílení")),
                    visible
                );
            }
            assert_eq!(
                matches!(app.media.menu, Some(Menu::StopSharing(h)) if h == id),
                visible
            );
            // A synced revision can remove the offer while confirmation is open.
            app.chat[0].meta.as_mut().unwrap().details.file = None;
            let _ = ctx.run(RawInput::default(), |ctx| app.message_dialogs(ctx));
            assert!(app.media.menu.is_none());
            assert!(app.error.is_empty());
        }
    }
}
