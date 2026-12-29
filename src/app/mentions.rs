//! Mentions are a view over the signed chat text and the current room roster.
use super::*;
use std::ops::Range;

const EVERYONE: &str = "everyone";

#[derive(Default)]
pub(super) struct Roster(Vec<Target>);

struct Target {
    folded: String,
    len: usize,
    personal: bool,
}

struct Hit {
    bytes: Range<usize>,
    personal: bool,
}

pub(super) fn starts_here(before: &str) -> bool {
    before
        .chars()
        .next_back()
        .is_none_or(|c| c.is_whitespace() || "([{<„“\"'«:,;".contains(c))
}

fn ends_here(after: &str) -> bool {
    after
        .chars()
        .next()
        .is_none_or(|c| c.is_whitespace() || ")]}>“”\"'»:;,.!?…".contains(c))
}

impl Roster {
    pub(super) fn new(room: &Room, me: Option<Peer>) -> Self {
        let mut names = room
            .members
            .values()
            .filter(|m| !m.name.eq_ignore_ascii_case(EVERYONE))
            .map(|m| Target {
                folded: m.name.to_lowercase(),
                len: m.name.chars().count(),
                personal: me == Some(m.id),
            })
            .collect::<Vec<_>>();
        names.push(Target {
            folded: EVERYONE.into(),
            len: EVERYONE.len(),
            personal: true,
        });
        names.sort_by_key(|target| std::cmp::Reverse(target.len));
        Self(names)
    }

    fn hits<'a>(&'a self, body: &'a str) -> impl Iterator<Item = Hit> + 'a {
        let mut covered = 0;
        body.match_indices('@').filter_map(move |(start, _)| {
            if start < covered || !starts_here(&body[..start]) {
                return None;
            }
            let rest = &body[start + 1..];
            self.0.iter().find_map(|target| {
                // Use offsets of the original text. Unicode case mapping can change its byte length.
                let n = rest
                    .char_indices()
                    .nth(target.len)
                    .map_or(rest.len(), |(n, _)| n);
                if !ends_here(&rest[n..]) || rest[..n].to_lowercase() != target.folded {
                    return None;
                }
                covered = start + 1 + n;
                Some(Hit {
                    bytes: start..covered,
                    personal: target.personal,
                })
            })
        })
    }

    pub(super) fn mentions_me(&self, body: &str) -> bool {
        self.hits(body).any(|hit| hit.personal)
    }

    // Paint behind each wrapped segment, preserving text selection and Windows emoji overlays.
    pub(super) fn highlight(&self, p: &Painter, at: Pos2, body: &Galley) {
        let mut hits = self.hits(body.text());
        let Some(mut hit) = hits.next() else { return };
        let mut bytes = body.text().char_indices();
        for row in &body.rows {
            let mut first = None;
            for (i, glyph) in row.glyphs.iter().enumerate() {
                let Some((offset, c)) = bytes.next() else {
                    return;
                };
                if offset < hit.bytes.start {
                    continue;
                }
                let x = *first.get_or_insert(glyph.pos.x);
                let last = offset + c.len_utf8() >= hit.bytes.end;
                if last || i + 1 == row.glyphs.len() {
                    let tint = if hit.personal { swatch().accent } else { IRIS };
                    let r = rect(
                        at.x + row.pos.x + x,
                        at.y + row.pos.y,
                        glyph.pos.x + glyph.advance_width - x,
                        row.size.y,
                    );
                    p.rect_filled(r, 3, tint.gamma_multiply(0.20));
                    p.hline(r.x_range(), r.bottom(), Stroke::new(1.0_f32, tint));
                    first = None;
                    if last {
                        let Some(next) = hits.next() else { return };
                        hit = next;
                    }
                }
            }
            if row.ends_with_newline {
                bytes.next();
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Picker {
    visible: bool,
    dismissed: bool,
    selected: Option<usize>,
    query: Option<Id>,
}

struct Suggestions {
    range: Range<usize>,
    names: Vec<String>,
}

fn suggestions(draft: &str, cursor: usize, room: &Room, me: Option<Peer>) -> Option<Suggestions> {
    let end = draft
        .char_indices()
        .nth(cursor)
        .map_or(draft.len(), |(n, _)| n);
    let at = draft[..end].rfind('@')?;
    if !starts_here(&draft[..at]) || !ends_here(&draft[end..]) {
        return None;
    }
    let prefix = draft[at + 1..end].to_lowercase();
    let remaining =
        CHAT_LIMIT.saturating_sub(draft.chars().count() - draft[at..end].chars().count());
    let mut names = room
        .members
        .values()
        .filter(|m| Some(m.id) != me && !m.name.eq_ignore_ascii_case(EVERYONE))
        .map(|m| m.name.as_str())
        .chain([EVERYONE])
        .filter(|name| name.chars().count() < remaining && name.to_lowercase().starts_with(&prefix))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    names.sort_by_key(|n| (n == EVERYONE, n.to_lowercase()));
    (!names.is_empty()).then_some(Suggestions {
        range: at..end,
        names,
    })
}

impl Suggestions {
    fn insert(&self, draft: &mut String, index: usize) -> usize {
        let name = &self.names[index];
        let mut text = format!("@{name}");
        let mut cursor = draft[..self.range.start].chars().count() + text.chars().count();
        if self.range.end == draft.len() && cursor < CHAT_LIMIT {
            text.push(' ');
            cursor += 1;
        }
        draft.replace_range(self.range.clone(), &text);
        cursor
    }
}

impl BitWave {
    fn mention_choices(&mut self, ui: &Ui, id: Id) -> Option<Suggestions> {
        if self.media.modal_open()
            || self.preferences.tab.is_some()
            || self.confirm
            || self.social.open
            || self.media.menu.is_some()
            || self.media.files.open
            || self.media.search.open
            || !self.draft.contains('@')
        {
            return None;
        }
        let cursor = TextEdit::load_state(ui.ctx(), id)?
            .cursor
            .char_range()?
            .single()?
            .index;
        let choices = suggestions(&self.draft, cursor, &self.room, self.me)?;
        let picker = &mut self.media.mentions;
        let query = Id::new((&self.draft, cursor, &choices.names));
        if picker.query != Some(query) {
            *picker = Picker {
                query: Some(query),
                ..Default::default()
            };
        }
        (!picker.dismissed).then_some(choices)
    }

    fn insert_mention(&mut self, ui: &Ui, id: Id, choices: &Suggestions, index: usize) {
        if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
            let cursor = choices.insert(&mut self.draft, index);
            state
                .cursor
                .set_char_range(Some(text::CCursorRange::one(text::CCursor::new(cursor))));
            TextEdit::store_state(ui.ctx(), id, state);
            ui.memory_mut(|m| m.request_focus(id));
            self.media.mentions = Picker::default();
        }
    }

    pub(super) fn mention_keys(&mut self, ui: &Ui, id: Id, focused: bool) {
        if !focused || !self.media.mentions.visible {
            return;
        }
        let Some(choices) = self.mention_choices(ui, id) else {
            return;
        };
        let picker = &mut self.media.mentions;
        let count = choices.names.len();
        let accept = ui.input_mut(|input| {
            if input.consume_key(Modifiers::NONE, Key::Escape) {
                picker.dismissed = true;
            } else if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                picker.selected = Some(picker.selected.map_or(0, |i| (i + 1) % count));
            } else if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                picker.selected = Some((picker.selected.unwrap_or(0) + count - 1) % count);
            } else if !input.events.iter().any(|e| matches!(e, eframe::egui::Event::Ime(_) | eframe::egui::Event::Paste(_)))
                && let Some(i) = input.events.iter().position(|event| matches!(event,
                    eframe::egui::Event::Key { key: Key::Enter, pressed:true, repeat:false, modifiers, .. } if modifiers.is_none()))
            {
                input.events.remove(i);
                return Some(picker.selected.unwrap_or(0));
            }
            None
        });
        if let Some(index) = accept {
            self.insert_mention(ui, id, &choices, index);
        }
    }

    pub(super) fn mention_picker(&mut self, ui: &Ui, composer: Rect, draft: &Response) {
        let clicking = self.media.mentions.visible
            && ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
        if !ui.is_enabled() || (!draft.has_focus() && !clicking) {
            self.media.mentions = Picker::default();
            return;
        }
        let Some(choices) = self.mention_choices(ui, draft.id) else {
            self.media.mentions.visible = false;
            if draft.changed() {
                self.media.mentions = Picker::default();
            }
            return;
        };
        let picker = &mut self.media.mentions;
        picker.visible = true;
        // Escape dismisses just this list. Otherwise egui surrenders input focus before our key hook.
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                draft.id,
                EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                    ..Default::default()
                },
            )
        });
        let rows = ((composer.top() - 52.) / 33.).max(1.) as usize;
        let count = choices.names.len().min(rows);
        let start = (picker.selected.unwrap_or(0) + 1).saturating_sub(count);
        let width = composer.width().min(350.);
        let at = pos2(composer.left(), composer.top() - count as f32 * 33. - 46.);
        let mut chosen = None;
        Area::new(draft.id.with("mentions"))
            .fixed_pos(at)
            .order(Order::Foreground)
            .movable(false)
            .show(ui.ctx(), |ui| {
                let area =
                    Rect::from_min_size(ui.min_rect().min, vec2(width, count as f32 * 33. + 38.));
                ui.set_min_size(area.size());
                panel(ui.painter(), area, 12, swatch().panel, swatch().border);
                fit_text(
                    ui.painter(),
                    rect(area.left() + 14., area.top() + 5., width - 28., 24.),
                    "Zmínky   ·   Enter doplní   ·   Esc zavře",
                    12.,
                    swatch().sub,
                );
                for i in start..start + count {
                    let name = &choices.names[i];
                    let r = rect(
                        area.left() + 6.,
                        area.top() + 29. + (i - start) as f32 * 33.,
                        width - 12.,
                        32.,
                    );
                    let response = ui
                        .interact(r, ui.id().with(i), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if response.hovered() || picker.selected.unwrap_or(0) == i {
                        ui.painter().rect_filled(r, radius(7), swatch().selected);
                    }
                    let label = if name == EVERYONE {
                        "@everyone  ·  Všichni v místnosti".into()
                    } else {
                        format!("@{name}")
                    };
                    fit_text(
                        ui.painter(),
                        r.shrink2(vec2(8., 0.)),
                        &label,
                        15.,
                        if name == EVERYONE {
                            swatch().accent
                        } else {
                            swatch().text
                        },
                    );
                    if response.clicked() {
                        chosen = Some(i);
                    }
                }
            });
        if let Some(index) = chosen {
            self.insert_mention(ui, draft.id, &choices, index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Event as E;

    fn room() -> Room {
        let mut room = Room::default();
        for (id, name) in [(1, "Petr"), (2, "Petr Novák"), (3, "Žaneta")] {
            room.join(id, name.into()).unwrap();
        }
        room
    }

    #[test]
    fn mentions_use_original_offsets_and_longest_complete_name() {
        let roster = Roster::new(&room(), Some(1));
        let body = "👋 (@PETR novák), @žANETA!\n@Petr a @Everyone.";
        let matches = roster
            .hits(body)
            .map(|hit| (&body[hit.bytes], hit.personal))
            .collect::<Vec<_>>();
        assert_eq!(
            matches,
            [
                ("@PETR novák", false),
                ("@žANETA", false),
                ("@Petr", true),
                ("@Everyone", true)
            ]
        );
        for body in [
            "@Petr Novák",
            "mail@Petr.cz",
            "@Petr2",
            "@Petr_",
            "@everyone1",
            "https://x/@Petr",
            "@@Petr",
            "\\@everyone",
            "@neznámý",
        ] {
            assert!(!roster.mentions_me(body), "{body}");
        }
    }

    #[test]
    fn suggestions_respect_caret_limits_and_private_draft() {
        let room = room();
        let mut draft = "👋 @petr n, čau".to_owned();
        let list = suggestions(&draft, "👋 @petr n".chars().count(), &room, Some(1)).unwrap();
        assert_eq!(list.names, ["Petr Novák"]);
        assert_eq!(list.insert(&mut draft, 0), "👋 @Petr Novák".chars().count());
        assert_eq!(draft, "👋 @Petr Novák, čau");
        assert_eq!(
            suggestions("@", 1, &room, Some(1)).unwrap().names,
            ["Petr Novák", "Žaneta", EVERYONE]
        );
        assert!(suggestions("mail@", 5, &room, Some(1)).is_none());
        let long = format!("{} @", "ž".repeat(CHAT_LIMIT - 2));
        assert!(suggestions(&long, CHAT_LIMIT, &room, Some(1)).is_none());
    }

    fn key(key: Key) -> E {
        E::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn mention_picker_completes_without_sending_or_losing_focus() {
        let ctx = Context::default();
        let mut app = BitWave {
            room: room(),
            me: Some(1),
            ..Default::default()
        };
        let mut frame = |events: Vec<E>| {
            let input = RawInput {
                screen_rect: Some(rect(0., 0., 700., 430.)),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let composer = rect(20., 350., 600., 60.);
                    let id = ui.make_persistent_id("Napiš zprávu…");
                    if app.draft.is_empty() {
                        ui.memory_mut(|m| m.request_focus(id));
                    }
                    app.mention_keys(ui, id, ui.memory(|m| m.has_focus(id)));
                    let editor = app.preferences.chat.measure(
                        ui,
                        id,
                        &app.draft,
                        composer.width(),
                        100.,
                        false,
                    );
                    let (response, submit) = editor.show(
                        ui,
                        composer,
                        &mut app.draft,
                        "Napiš zprávu…",
                        true,
                        spell::Input::room(&mut app.spellbook, app.tab_id, &app.room),
                    );
                    assert!(!submit);
                    app.mention_picker(ui, composer, &response);
                    if !ui.input(|i| i.pointer.any_down()) {
                        assert!(response.has_focus());
                    }
                });
            });
            (app.draft.clone(), app.media.mentions.visible)
        };
        frame(vec![]);
        assert!(frame(vec![E::Text("@P".into())]).1);
        frame(vec![key(Key::ArrowDown)]);
        assert_eq!(frame(vec![key(Key::Enter)]), ("@Petr Novák ".into(), false));
        assert!(frame(vec![E::Text("@e".into())]).1);
        assert_eq!(
            frame(vec![key(Key::Escape)]),
            ("@Petr Novák @e".into(), false)
        );
        assert!(frame(vec![E::Text("v".into())]).1);
        let pos = pos2(100., 316.);
        frame(vec![E::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(vec![E::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        assert_eq!(frame(vec![]), ("@Petr Novák @everyone ".into(), false));
    }
}
