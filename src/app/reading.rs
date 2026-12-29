//! Inline folding and message actions. All state keys belong to a
//! specific message in a specific conversation, including private chats.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Actions {
    pub editable: bool,
    pub pinned: bool,
    pub stop: bool,
    pub target: crate::net::archive::Cursor,
}

#[derive(Clone, Copy)]
pub(super) struct View {
    pub folded: bool,
    pub height: f32,
    pub progress: f32,
    pub hidden: usize,
}
impl View {
    pub fn new(ui: &Ui, id: Id, full: f32, cut: f32, hidden: usize) -> Self {
        let folded = !ui.data(|d| d.get_temp::<bool>(id.with("expanded")).unwrap_or_default());
        let progress = ui.ctx().animate_bool_with_time(
            id.with("expand"),
            !folded,
            ui.style().animation_time.min(0.16),
        );
        Self {
            folded,
            hidden,
            height: lerp(cut..=full, progress),
            progress,
        }
    }
    pub fn footer(&self, ui: &mut Ui, id: Id, r: Rect, owner: Id) {
        if self.progress > 0. && self.progress < 1. {
            ui.data_mut(|d| d.insert_temp(owner.with("preserve-row"), true))
        }
        let s = swatch();
        let top = r.top() + self.height;
        let compact = r.width() < 186.;
        let label = if self.folded {
            if compact {
                "Rozbalit"
            } else {
                "Zobrazit celou zprávu"
            }
        } else {
            "Sbalit"
        };
        let title = if r.width() < 80. {
            if self.folded { "+" } else { "−" }
        } else {
            label
        };
        let count = match self.hidden {
            0 => String::new(),
            1 => "ještě 1 řádek".to_string(),
            n @ 2..=4 => format!("ještě {n} řádky"),
            n => format!("ještě {n} řádků"),
        };
        let full = if self.folded && !count.is_empty() {
            format!("{title}  ·  {count}")
        } else {
            title.to_owned()
        };
        let fits = ui
            .painter()
            .layout_no_wrap(full.clone(), FontId::proportional(14.), s.accent)
            .size()
            .x
            + 32.
            <= r.width();
        let text = if fits { full.as_str() } else { title };
        let expand = rect(
            r.left(),
            top + 4.,
            r.width().min(if self.folded { 312. } else { 86. }),
            29.,
        );
        if ui
            .place(
                expand,
                Button::new(RichText::new(text).size(14.).color(s.accent)).frame(false),
            )
            .on_hover_text(full.clone())
            .clicked()
        {
            ui.data_mut(|d| {
                d.insert_temp(id.with("expanded"), self.folded);
                d.insert_temp(owner.with("preserve-row"), true)
            });
            ui.ctx().request_repaint();
        }
    }
}

pub fn preserve(ui: &Ui) -> bool {
    let key = ui.id().with("preserve-row");
    ui.data_mut(|d| d.remove_temp::<bool>(key).unwrap_or_default())
}

pub enum Command {
    Action(Icon),
    React(String),
}
fn recent_key() -> Id {
    Id::new("quick-reactions")
}
pub fn remember(ctx: &Context, glyph: &str) {
    if glyph == crate::net::archive::PIN {
        return;
    }
    ctx.data_mut(|d| {
        let mut items = d.get_temp::<Vec<String>>(recent_key()).unwrap_or_default();
        items.retain(|v| v != glyph);
        items.insert(0, glyph.to_owned());
        items.truncate(6);
        d.insert_temp(recent_key(), items);
    });
}
fn reactions(ui: &mut Ui) -> Option<Command> {
    let mut list = ui.data(|d| d.get_temp::<Vec<String>>(recent_key()).unwrap_or_default());
    for e in ["👍", "❤", "😂", "🔥", "😮", "😢"] {
        if !list.iter().any(|g| g == e) {
            list.push(e.to_owned());
        }
    }
    let mut choice = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 1.;
        for (n, glyph) in list
            .iter()
            .take(6)
            .map(String::as_str)
            .chain(["+"])
            .enumerate()
        {
            let (r, hit) = ui.allocate_exact_size(vec2(29., 31.), Sense::click());
            let title = if n == 6 {
                "Další reakce".to_owned()
            } else {
                format!("Reagovat {glyph}")
            };
            let hit = hit
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(&title);
            hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &title));
            if hit.hovered() || hit.has_focus() {
                ui.painter().rect_filled(r, 5, swatch().selected);
            }
            if n == 6 {
                center(ui.painter(), r.center(), "+", 20., swatch().accent)
            } else {
                crate::emoji::paint(ui.painter(), r.center(), glyph, 19.)
            }
            if hit.clicked() {
                choice = Some(if n == 6 {
                    Command::Action(Icon::Smile)
                } else {
                    Command::React(glyph.to_owned())
                });
            }
        }
    });
    ui.separator();
    choice
}
pub(super) fn item(ui: &mut Ui, glyph: Icon, label: &str, danger: bool) -> bool {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 31.), Sense::click());
    let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    let s = swatch();
    let t = ui.ctx().animate_bool_with_time(
        hit.id,
        hit.hovered() || hit.has_focus(),
        ui.style().animation_time.min(0.09),
    );
    ui.painter().rect_filled(r, 5, s.selected.gamma_multiply(t));
    let ink = if danger {
        ROSE
    } else {
        s.text.lerp_to_gamma(s.accent, t)
    };
    icon(
        ui.painter(),
        r.left_center() + vec2(17., 0.),
        glyph,
        if danger { ROSE } else { s.accent },
    );
    ui.painter().text(
        r.left_center() + vec2(36., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.),
        ink,
    );
    if label == "Kopírovat výběr" {
        ui.painter().text(
            r.right_center() - vec2(7., 0.),
            Align2::RIGHT_CENTER,
            "Ctrl+C",
            FontId::proportional(12.),
            s.sub,
        );
    }
    hit.clicked()
}

pub fn menu(
    ui: &mut Ui,
    id: Id,
    area: Rect,
    source: &str,
    markdown: bool,
    selection: &selection::Selection,
    actions: Option<Actions>,
) -> Option<Command> {
    let popup = id.with("fluent-menu");
    let selected = !selection.plain.is_empty();
    let md = if selected && markdown {
        selection.marked.as_str()
    } else if selected {
        selection.plain.as_str()
    } else {
        source
    };
    let copy = || {
        paste::copy_fragment(
            ui.ctx(),
            md,
            markdown,
            selected.then_some(selection.plain.as_str()),
        )
    };
    if selection.keyboard && selected {
        copy()
    }
    popup_menu(ui, popup, area, actions, |ui| {
        if item(
            ui,
            Icon::Copy,
            if selected {
                "Kopírovat výběr"
            } else {
                "Kopírovat"
            },
            false,
        ) {
            copy();
            ui.close()
        }
        if item(ui, Icon::Chat, "Kopírovat prostý text", false) {
            paste::feedback(ui.ctx());
            ui.ctx().copy_text(if selected {
                selection.plain.clone()
            } else {
                paste::export(source, markdown).0
            });
            ui.close()
        }
        let sub = ui
            .scope(|ui| {
                ui.set_width(212.);
                ui.spacing_mut().interact_size.y = 31.;
                ui.visuals_mut().button_frame = false;
                ui.menu_button("         Kopírovat jako…", |ui| {
                    ui.set_width(136.);
                    ui.spacing_mut().item_spacing.y = 2.;
                    ui.spacing_mut().interact_size.y = 31.;
                    for (i, label) in ["Markdown", "HTML", "Citaci"].iter().enumerate() {
                        if ui
                            .add_sized(
                                [136., 31.],
                                Button::new(RichText::new(*label).size(14.)).frame(false),
                            )
                            .clicked()
                        {
                            paste::feedback(ui.ctx());
                            ui.ctx().copy_text(match i {
                                0 => md.to_owned(),
                                1 => paste::export(md, markdown).1,
                                _ => format!("> {}", md.replace('\n', "\n> ")),
                            });
                            Popup::close_id(ui.ctx(), popup);
                            ui.close();
                        }
                    }
                })
                .response
            })
            .inner;
        icon(
            ui.painter(),
            sub.rect.left_center() + vec2(17., 0.),
            Icon::Folder,
            swatch().accent,
        );
    })
}
pub(super) fn open_at(ui: &Ui, popup: Id, pos: Pos2) {
    ui.data_mut(|d| d.insert_temp(popup.with("anchor"), pos));
    Popup::open_id(ui.ctx(), popup);
}

// A reference is only a local history cursor. No invitation, key or network address.
pub(super) fn message_link((stamp, id): crate::net::archive::Cursor) -> String {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    format!("bitwave:msg/{stamp}/{}", URL_SAFE_NO_PAD.encode(id))
}
pub(super) fn parse_link(text: &str) -> Option<crate::net::archive::Cursor> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let (stamp, id) = text.trim().strip_prefix("bitwave:msg/")?.split_once('/')?;
    if id.len() != 43 || stamp.len() > 20 || !stamp.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((
        stamp.parse().ok()?,
        URL_SAFE_NO_PAD.decode(id).ok()?.try_into().ok()?,
    ))
}
pub(super) fn secondary(ui: &mut Ui, a: Actions) -> Option<Icon> {
    if item(ui, Icon::Link, "Kopírovat odkaz na zprávu", false) {
        if !crate::net::media_blocked() {
            ui.ctx().copy_text(message_link(a.target));
            paste::feedback(ui.ctx());
        }
        ui.close();
    }
    if item(
        ui,
        Icon::Pin,
        if a.pinned {
            "Odebrat moje připnutí"
        } else {
            "Připnout"
        },
        false,
    ) {
        return Some(Icon::Pin);
    }
    if a.stop || a.editable {
        ui.separator();
    }
    if a.stop && item(ui, Icon::Stop, "Ukončit sdílení", true) {
        return Some(Icon::Stop);
    }
    if a.editable && item(ui, Icon::Trash, "Smazat", true) {
        return Some(Icon::Trash);
    }
    None
}

pub(super) fn popup_menu(
    ui: &Ui,
    popup: Id,
    area: Rect,
    actions: Option<Actions>,
    extra: impl FnOnce(&mut Ui),
) -> Option<Command> {
    if ui.is_enabled()
        && ui.rect_contains_pointer(area)
        && ui.input(|i| i.pointer.secondary_clicked())
    {
        let pointer = ui
            .input(|i| i.pointer.interact_pos())
            .unwrap_or(area.center());
        let screen = ui.ctx().content_rect();
        let x = if screen.right() - area.right() >= 236. {
            area.right() + 4.
        } else if area.left() - screen.left() >= 236. {
            area.left() - 232.
        } else {
            pointer.x
        };
        open_at(ui, popup, pos2(x, pointer.y));
    }
    if !Popup::is_id_open(ui.ctx(), popup) {
        return None;
    }
    let pos = ui
        .data(|d| d.get_temp::<Pos2>(popup.with("anchor")))
        .unwrap_or(area.center());
    let mut op = None;
    Popup::new(popup, ui.ctx().clone(), pos, ui.layer_id())
        .open_memory(None)
        .width(212.)
        .frame(
            Frame::popup(ui.style())
                .corner_radius(8)
                .fill(swatch().panel.lerp_to_gamma(swatch().accent, 0.027)),
        )
        .layout(Layout::top_down_justified(Align::Min))
        .show(|ui| {
            ui.set_width(212.);
            ui.spacing_mut().item_spacing.y = 2.;
            if actions.is_some()
                && let Some(chosen) = reactions(ui)
            {
                op = Some(chosen);
                ui.close();
            }
            extra(ui);
            if let Some(a) = actions {
                ui.separator();
                for (glyph, name) in [(Icon::Reply, "Odpovědět"), (Icon::Smile, "Přidat reakci")]
                {
                    if item(ui, glyph, name, false) {
                        op = Some(Command::Action(glyph));
                        ui.close()
                    }
                }
                if a.editable && item(ui, Icon::Edit, "Upravit", false) {
                    op = Some(Command::Action(Icon::Edit));
                    ui.close()
                }
                if let Some(glyph) = secondary(ui, a) {
                    op = Some(Command::Action(glyph));
                    ui.close()
                }
            }
        });
    op
}
