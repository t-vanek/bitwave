//! Actions on a room row. Only the owning list mutates its saved room or switches tabs.
use super::*;
use crate::net::nearby::Tag;
use context_menu::item;

pub(super) enum Location<'a> {
    Sidebar(Option<Tag>),
    Home { more: &'a Response },
}

pub(super) enum Choice {
    Settings,
    Favorite,
    Reorder(Tag, Tag),
    Move(Option<String>),
    Manage(FolderEditor),
    Backup,
    Exit(Exit),
}

pub(in crate::app) fn favorite_label(pinned: bool) -> &'static str {
    if pinned {
        "Odebrat z oblíbených"
    } else {
        "Přidat k oblíbeným"
    }
}

pub(super) fn folder_row(ui: &mut Ui, current: bool, label: &str) -> bool {
    let glyph = if current { Icon::Check } else { Icon::Folder };
    let hit = context_menu::row(ui, glyph, label, false);
    hit.widget_info(|| {
        WidgetInfo::selected(WidgetType::SelectableLabel, hit.enabled(), current, label)
    });
    hit.clicked()
}

pub(super) fn is_open(ui: &Ui) -> bool {
    Popup::is_id_open(ui.ctx(), ui.id().with("room-actions"))
}

pub(super) fn show(
    ui: &Ui,
    tile: Rect,
    saved: Option<(&Saved, &History)>,
    live: Option<&tabs::Online<'_>>,
    location: Location<'_>,
) -> Option<Choice> {
    let popup = ui.id().with("room-actions");
    if let Location::Home { more, .. } = location
        && more.clicked()
    {
        context_menu::open_at(ui, popup, pos2(tile.right() + 4., more.rect.top()));
    }
    let mut choice = None;
    context_menu::show(ui, popup, tile, |ui| {
        if item(ui, Icon::Settings, "Nastavení místnosti") {
            choice = Some(Choice::Settings);
            ui.close();
            return;
        }
        let Some((room, history)) = saved else {
            choice = exit_rows(ui, live, None).map(Choice::Exit);
            return;
        };
        if item(ui, Icon::Star, favorite_label(room.pinned)) {
            choice = Some(Choice::Favorite);
        }
        if room.pinned
            && let Location::Sidebar(Some(tag)) = location
        {
            for (offset, glyph, label) in [
                (-1, Icon::ArrowUp, "Posunout nahoru"),
                (1, Icon::ArrowDown, "Posunout dolů"),
            ] {
                if let Some(other) = history.adjacent_favorite(tag, offset)
                    && item(ui, glyph, label)
                {
                    choice = Some(Choice::Reorder(tag, other));
                }
            }
        }
        ui.separator();
        let folders = &history.folders;
        let current = folders.for_code(&room.code);
        if folders.names().next().is_some() {
            context_menu::submenu(ui, Icon::Folder, "Přesunout do složky", 220., |ui| {
                ScrollArea::vertical()
                    .max_height(240.)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for folder in std::iter::once(None).chain(folders.names().map(Some)) {
                            let name = match folder {
                                None => "Bez složky",
                                Some("Bez složky") => "Složka · Bez složky",
                                Some(name) => name,
                            };
                            if folder_row(ui, current == folder, name) {
                                if current != folder {
                                    choice = Some(Choice::Move(folder.map(str::to_owned)));
                                }
                                Popup::close_id(ui.ctx(), popup);
                                ui.close();
                                break;
                            }
                        }
                    });
            });
        }
        if item(ui, Icon::Edit, "Spravovat složky…") {
            choice = Some(Choice::Manage(FolderEditor::select(current)));
        }
        if let Location::Home { .. } = location {
            ui.separator();
            let backup = ui
                .add_enabled_ui(live.is_none(), |ui| {
                    context_menu::row(ui, Icon::Storage, "Zálohovat místnost", false)
                })
                .inner;
            if backup
                .on_disabled_hover_text("Před zálohováním opusť tuto místnost.")
                .clicked()
            {
                choice = Some(Choice::Backup);
            }
        }
        if let Some(exit) = exit_rows(ui, live, room.tag()) {
            choice = Some(Choice::Exit(exit));
        } else if choice.is_some() {
            ui.close();
        }
    });
    choice
}
