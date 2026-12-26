use super::*;
use crate::net::archive::{Change, Hash, PIN};

use crate::emoji::QUICK as EMOJI;
pub(super) enum Menu {
    Choose(Hash),
    React(Hash),
    Windows(Hash, String, bool),
    Edit(Hash, String),
    Delete(Hash),
}

const ACTIONS: [(Icon, &str); 5] = [
    (Icon::Smile, "Reagovat"),
    (Icon::Reply, "Odpovědět"),
    (Icon::Pin, "Připnout v místnosti"),
    (Icon::Edit, "Upravit"),
    (Icon::Trash, "Smazat"),
];
const SLOT: f32 = 30.;

fn actions(editable: bool) -> &'static [(Icon, &'static str)] {
    &ACTIONS[..if editable { 5 } else { 3 }]
}

pub(super) fn toolbar_width(editable: bool) -> f32 {
    actions(editable).len() as f32 * SLOT + 6.
}

pub(super) fn toolbar(
    ui: &Ui,
    bubble: Rect,
    line: &Line,
    id: Hash,
    mine: bool,
    editable: bool,
    media: &mut media::Panel,
) {
    let width = toolbar_width(editable);
    let x = if mine {
        bubble.left() - width - 8.
    } else {
        bubble.right() + 8.
    };
    let visible = bubble.intersect(ui.clip_rect());
    let y = (visible.top() + 22.)
        .min(visible.center().y)
        .clamp(bubble.top() + 18., bubble.bottom() - 18.);
    let bar = rect(x, y - 18., width, 36.);
    // Include the gap so that moving from the bubble to a button keeps it open.
    if ui.rect_contains_pointer(bubble) && ui.input(|i| i.pointer.secondary_clicked()) {
        media.menu = Some(Menu::Choose(id));
    }
    let base = ui.id().with(("message-actions", id));
    let buttons = actions(editable);
    if !ui.rect_contains_pointer(bubble)
        && !ui.rect_contains_pointer(bar.expand2(vec2(8., 0.)))
        && !ui.memory(|m| (0..buttons.len()).any(|i| m.has_focus(base.with(i))))
    {
        return;
    }
    let p = ui.painter();
    panel(p, bar, 11, CARD, BORDER);
    for (i, &(glyph, label)) in buttons.iter().enumerate() {
        let pinned = matches!(glyph, Icon::Pin)
            && line
                .meta
                .as_ref()
                .is_some_and(|m| m.details.pin() == Some(true));
        let label = if pinned {
            "Odebrat moje připnutí"
        } else {
            label
        };
        let r = rect(x + 3. + SLOT * i as f32, bar.top() + 3., SLOT, SLOT);
        let hit = ui
            .interact(r, base.with(i), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(label);
        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
        let active = hit.hovered() || hit.has_focus();
        let danger = matches!(glyph, Icon::Trash);
        if active {
            p.rect_filled(
                r,
                8,
                if danger {
                    ROSE.gamma_multiply(0.18)
                } else {
                    SELECTED
                },
            );
        }
        icon(
            p,
            r.center(),
            glyph,
            if danger {
                ROSE
            } else if active || pinned {
                MINT
            } else {
                TEXT
            },
        );
        if hit.clicked() {
            match glyph {
                Icon::Smile => media.menu = Some(Menu::React(id)),
                Icon::Reply => {
                    media.reply = Some(id);
                    media.focus = true;
                }
                Icon::Pin => media.reaction = Some((id, PIN.into())),
                Icon::Edit => media.menu = Some(Menu::Edit(id, line.body.clone())),
                Icon::Trash => media.menu = Some(Menu::Delete(id)),
                _ => unreachable!(),
            }
        }
    }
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
    let text = if line.body.is_empty() {
        "Obrázek nebo GIF"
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
        p.rect_filled(r, 8, FIELD);
        p.rect_filled(rect(r.left(), r.top() + 5., 3., r.height() - 10.), 2, MINT);
        let clipped = p.with_clip_rect(ui.clip_rect().intersect(r.shrink2(vec2(38., 0.))));
        text(p, r.left() + 12., r.center().y, "↩", 18., MINT);
        crate::emoji::inline(
            &clipped,
            r.left() + 38.,
            r.center().y,
            &format!("Odpovídáš  ·  {}", quote(&self.chat, id, &self.media.names)),
            14.,
            TEXT,
        );
        if button(
            ui,
            rect(r.right() - 34., r.top() + 2., 32., 32.),
            "×",
            None,
            FIELD,
            SUB,
        ) || ui.input(|i| i.key_pressed(Key::Escape))
            && !self.media.emoji
            && self.media.menu.is_none()
        {
            self.media.reply = None;
        }
        43.
    }
    pub(super) fn message_dialogs(&mut self, ctx: &Context) {
        if let Some((id, i)) = self.media.reaction.take() {
            self.send_change(Change::React(id, i));
        }
        let Some(mut menu) = self.media.menu.take() else {
            return;
        };
        let id = match menu {
            Menu::Choose(id)
            | Menu::React(id)
            | Menu::Windows(id, _, _)
            | Menu::Edit(id, _)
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
        let editable = meta.mine && details.editable;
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
                        ui.add(Label::new(RichText::new(&preview).color(TEXT)).truncate()).on_hover_text(preview);
                    });
                    if !only_reactions {
                        ui.add_space(4.);
                        ui.horizontal(|ui|{
                            if ui.button(RichText::new("↩  Odpovědět").color(MINT)).clicked(){
                                self.media.reply=Some(id);
                                self.media.focus=true;
                                close=true;
                            }
                            if ui.button(if details.pin()==Some(true) {"Odepnout"} else {"Připnout"}).clicked(){
                                change=Some(Change::React(id,PIN.into()));
                            }
                            if editable{
                                if ui.button("Upravit").clicked(){next=Some(Menu::Edit(id,line.body.clone()));}
                                if ui.button(RichText::new("Smazat").color(ROSE)).clicked(){next=Some(Menu::Delete(id));}
                            }
                        });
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
                        if ui.button("Zavřít").clicked(){close=true;}
                        if ui.button(RichText::new("Emoji Windows   ·   Win + .").color(MINT)).clicked(){next=Some(Menu::Windows(id,String::new(),true));}
                    });
                }
                Menu::Windows(_,text,open)=>{
                    ui.heading("Reakce z Windows");
                    ui.label("Vyber jedno emoji. Stejnou reakcí svůj hlas odebereš.");
                    let field=crate::emoji::edit(ui,text,|e|e.desired_width(380.).char_limit(48).hint_text("Win + tečka"));
                    if std::mem::take(open){field.request_focus();crate::emoji::open();}
                    ui.horizontal(|ui|{
                        if ui.button("Zpět").clicked(){next=Some(Menu::Choose(id));}
                        if ui.button("Otevřít panel").clicked(){field.request_focus();crate::emoji::open();}
                        if ui.add_enabled(crate::emoji::valid(text),Button::new(RichText::new("Potvrdit").color(INK)).fill(MINT)).clicked(){
                            change=Some(Change::React(id,text.clone()));
                        }
                    });
                }
                Menu::Edit(_,text) if editable=>{
                    ui.heading(if meta.image.is_some(){"Upravit popisek"}else{"Upravit zprávu"});
                    let edit=crate::emoji::edit(ui,text,|e|e.desired_width(380.).char_limit(CHAT_LIMIT));
                    let ok=(meta.image.is_some()||!text.trim().is_empty()) && text.trim()!=line.body;
                    ui.horizontal(|ui|{
                        if ui.button("Zrušit").clicked(){close=true;}
                        if ui.add_enabled(ok,Button::new(RichText::new("Uložit změny").color(INK)).fill(MINT)).clicked()
                        ||ok && edit.lost_focus() && ui.input(|i|i.key_pressed(Key::Enter)){
                            change=Some(Change::Edit(id,text.trim().to_owned()));
                        }
                    });
                }
                Menu::Delete(_) if editable=>{
                    ui.heading("Smazat zprávu pro všechny?");
                    ui.add(Label::new(RichText::new(quote(&self.chat,id,&self.media.names)).color(TEXT)).truncate());
                    ui.label("Po synchronizaci zmizí i příloha a reakce. Uložené kopie mimo BitWave mohou zůstat.");
                    ui.horizontal(|ui|{
                        if ui.button("Zrušit").clicked(){close=true;}
                        if ui.button(RichText::new("Smazat zprávu").color(ROSE)).clicked(){change=Some(Change::Delete(id));}
                    });
                }
                _=>close=true,
            }
        });
        if let Some(change) = change {
            close = self.send_change(change);
        }
        if !close && !modal.should_close() {
            self.media.menu = Some(next.unwrap_or(menu));
        }
    }
}
