use super::*;
use eframe::egui::{
    Event as E,
    text::{CCursor, CCursorRange},
    text_edit::TextEditOutput,
};

pub(in crate::app) struct Input<'a> {
    book: &'a mut Book,
    scope: u64,
    room_id: Option<[u8; 32]>,
    activity: Activity,
    names: Vec<String>,
    paste: Option<&'a mut bool>,
}
impl<'a> Input<'a> {
    pub(in crate::app) fn new(book: &'a mut Book, scope: u64, names: Vec<String>) -> Self {
        Self {
            book,
            scope,
            room_id: None,
            activity: Activity::default(),
            names,
            paste: None,
        }
    }
    pub(in crate::app) fn room(book: &'a mut Book, scope: u64, room: &Room) -> Self {
        Self::new(
            book,
            scope,
            room.members.values().map(|m| m.name.clone()).collect(),
        )
    }
    pub(in crate::app) fn with_activity(mut self, a: Activity) -> Self {
        self.activity = a;
        self
    }
    pub(in crate::app) fn in_room(mut self, room: Option<[u8; 32]>) -> Self {
        self.room_id = room;
        self
    }
    pub(in crate::app) fn with_paste(mut self, request: Option<&'a mut bool>) -> Self {
        self.paste = request;
        self
    }
    pub(in crate::app) fn prepare(&self, ui: &Ui, id: Id) {
        // The room composer reuses the same TextEdit ID across tabs.
        let key = id.with("spelling-scope");
        if ui.data(|d| d.get_temp::<u64>(key)) != Some(self.scope) {
            ui.data_mut(|d| {
                d.insert_temp(key, self.scope);
                d.remove::<Ignored>(id);
                d.remove::<RetryOpen>(id);
                d.remove::<Pending>(id);
                d.remove::<Target>(id);
            });
            strip::clear(ui, id);
            if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
                state.clear_undoer();
                state.cursor.set_char_range(None);
                TextEdit::store_state(ui.ctx(), id, state);
            }
        }
    }
}

#[derive(Default, Clone)]
pub(in crate::app) struct Commands {
    open: bool,
    confirm: bool,
    movement: isize,
    cancel: bool,
    literal: bool,
    spaces: Vec<usize>,
}
impl Commands {
    pub(in crate::app) fn after_formatting(mut self, changed: bool) -> Self {
        self.literal |= changed;
        self
    }
    pub(in crate::app) fn block_send(&self) -> bool {
        self.open || self.confirm || self.cancel
    }
}
pub(in crate::app) fn keys(ui: &Ui, id: Id, opt: Options) -> Commands {
    let mut keys = Commands::default();
    let waiting = ui.data(|d| {
        d.get_temp::<Pending>(id).is_some_and(|p| p.waiting)
            || d.get_temp::<RetryOpen>(id).is_some()
    });
    let popup = id.with("word-corrections");
    let opened = Popup::is_id_open(ui.ctx(), popup);
    if !opt.enabled
        || !ui.is_enabled()
        || (!opened && (!ui.memory(|m| m.has_focus(id)) || Popup::is_any_open(ui.ctx())))
    {
        return keys;
    }
    keys.literal = ui.data(|d| d.get_temp::<bool>(id.with("draft-ime")).unwrap_or_default());
    ui.input_mut(|input| {
        keys.literal |= !input.focused
            || input
                .events
                .iter()
                .any(|e| matches!(e, E::Paste(_) | E::Cut | E::Ime(_)));
        if keys.literal {
            return;
        }
        keys.open = input.consume_key(Modifiers::CTRL, Key::Space);
        if keys.open {
            input.events.retain(|e| !matches!(e,E::Text(s) if s==" "));
        }
        if opened || waiting || keys.open {
            keys.cancel = input.consume_key(Modifiers::NONE, Key::Escape);
            keys.confirm = input.consume_key(Modifiers::NONE, Key::Enter);
            keys.movement = input.consume_key(Modifiers::NONE, Key::ArrowDown) as isize
                - input.consume_key(Modifiers::NONE, Key::ArrowUp) as isize;
            return;
        }
        if !opt.auto_typos && !opt.auto_accents {
            return;
        }
        let mut tail = 0;
        for event in input.events.iter().rev() {
            match event {
                E::Text(s) => {
                    if s == " " {
                        keys.spaces.push(tail)
                    }
                    tail += s.chars().count();
                }
                E::Key {
                    key: Key::Space, ..
                } => {}
                E::Key { pressed: true, .. } if tail > 0 => {}
                E::Key { pressed: true, .. } if tail == 0 => break,
                _ => {}
            }
        }
    });
    keys
}
// A full worker queue can defer the first report by a frame. Keep only the
// request for this exact editor state, never the text or a pending edit.
#[derive(Clone, Copy, PartialEq, Eq)]
struct RetryOpen(Id, Option<usize>);
#[derive(Clone)]
struct Pending {
    env: Id,
    stamp: Id,
    length: usize,
    report: Arc<OnceLock<Report>>,
    prediction: Option<Arc<OnceLock<Option<suggest::Offer>>>>,
    last: Option<(usize, Arc<OnceLock<Report>>)>,
    cache: Arc<std::sync::Mutex<Cache>>,
    auto: Vec<usize>,
    caret: Option<usize>,
    waiting: bool,
    ready_at: f64,
}
#[derive(Clone)]
struct Target {
    stamp: Id,
    index: usize,
    anchor: Rect,
    choices: Option<Arc<OnceLock<Vec<String>>>>,
    selected: Option<usize>,
}
#[derive(Clone, Default)]
struct Ignored(BTreeSet<String>);
pub(super) fn clear_private(ctx: &Context) {
    ctx.data_mut(|d| {
        d.remove_by_type::<RetryOpen>();
        d.remove_by_type::<Pending>();
        d.remove_by_type::<Target>();
        d.remove_by_type::<Ignored>();
    })
}
fn display(
    out: &TextEditOutput,
    marks: &[Mark],
    caret: Option<usize>,
    completing: Option<usize>,
) -> Option<(usize, Rect)> {
    let rect = out.text_clip_rect;
    let painter = out
        .response
        .ctx
        .layer_painter(out.response.layer_id)
        .with_clip_rect(rect);
    let at = out
        .response
        .interact_pointer_pos()
        .filter(|p| rect.contains(*p));
    let mut target = None;
    let mut offset = 0;
    for row in &out.galley.rows {
        let origin = out.galley_pos + row.pos.to_vec2();
        if origin.y > rect.bottom() {
            break;
        }
        let end = offset + row.glyphs.len();
        if origin.y + row.height() >= rect.top() {
            let first = marks.partition_point(|m| m.chars.end <= offset);
            for (i, m) in marks.iter().enumerate().skip(first) {
                if m.chars.start >= end {
                    break;
                }
                let x = origin.x + row.x_offset(m.chars.start.saturating_sub(offset));
                let right = origin.x + row.x_offset(m.chars.end.min(end) - offset);
                let b = origin.y + row.height();
                if caret.map_or_else(
                    || at.is_some_and(|p| p.y >= origin.y && p.y <= b && p.x >= x && p.x <= right),
                    |pos| pos >= m.chars.start.max(offset) && pos <= m.chars.end.min(end),
                ) {
                    target = Some((i, Rect::from_min_max(pos2(x, origin.y), pos2(right, b))));
                }
                if completing == Some(m.bytes.start) {
                    continue;
                }
                let color = if m.accents.is_empty() {
                    Color32::from_rgb(255, 111, 125)
                } else {
                    Color32::from_rgb(93, 177, 255)
                };
                let mut pts = Vec::new();
                let mut xx = x;
                while xx <= right {
                    let dy = if pts.len() % 2 == 0 { 0. } else { 1.5 };
                    pts.push(pos2(xx, b - 2.6 + dy));
                    xx += 2.;
                }
                if pts.len() >= 2 {
                    painter.add(Shape::line(pts, Stroke::new(1.2_f32, color)));
                }
            }
        }
        offset = end + usize::from(row.ends_with_newline);
    }
    target
}

pub(super) fn apply(out: &mut TextEditOutput, value: &mut String, mark: &Mark, fixed: &str) {
    let Some(old) = value.get(mark.bytes.clone()) else {
        return;
    };
    let added = fixed.chars().count();
    let len = value.chars().count();
    if old == fixed || len - mark.chars.len() + added > formatting::DRAFT_MAX {
        return;
    }
    let mut cursor = out
        .cursor_range
        .unwrap_or_else(|| CCursorRange::one(CCursor::new(mark.chars.end)));
    let mut undo = out.state.undoer();
    undo.add_undo(&(cursor, value.clone()));
    value.replace_range(mark.bytes.clone(), fixed);
    for c in [&mut cursor.primary, &mut cursor.secondary] {
        if c.index > mark.chars.start || (mark.chars.is_empty() && c.index == mark.chars.start) {
            c.index = mark.chars.start + added + c.index.saturating_sub(mark.chars.end);
        }
    }
    undo.add_undo(&(cursor, value.clone()));
    out.cursor_range = Some(cursor);
    out.state.set_undoer(undo);
    out.state.cursor.set_char_range(Some(cursor));
    TextEdit::store_state(&out.response.ctx, out.response.id, out.state.clone());
    out.response.mark_changed();
    out.response.request_focus();
    out.response.ctx.request_repaint();
}

fn action(
    ui: &mut Ui,
    glyph: Icon,
    label: &str,
    i: usize,
    selected: Option<usize>,
    confirm: bool,
) -> bool {
    let active = selected == Some(i);
    let hit = context_menu::action_row(ui, glyph, label, active, if active { "Enter" } else { "" });
    hit.clicked() || (active && confirm)
}

fn menu(
    ui: &mut Ui,
    out: &mut TextEditOutput,
    value: &mut String,
    mark: &Mark,
    target: &mut Target,
    input: &mut Input<'_>,
    opt: Options,
    keys: &Commands,
) {
    let Some(raw) = value.get(mark.bytes.clone()) else {
        return;
    };
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(if mark.accents.is_empty() {
                "Pravopis"
            } else if mark
                .accents
                .iter()
                .any(|a| normalized(raw) == a.to_lowercase())
            {
                "Velká písmena"
            } else {
                "Diakritika"
            })
            .color(swatch().sub)
            .size(12.),
        );
        ui.add(Label::new(RichText::new(raw).strong().color(swatch().accent)).truncate())
            .on_hover_text(raw);
    });
    let choices = if !mark.accents.is_empty() {
        Some(&mark.accents)
    } else if opt.typos {
        if target.choices.is_none() {
            let original = canonical(raw);
            target.choices = submit(ui.ctx(), move |cancel| {
                let mut items = if opt.smart {
                    repair::candidates(&normalized(&original), "", opt, &cancel)
                        .into_iter()
                        .map(|(s, _)| case_like(&original, s))
                        .collect::<Vec<_>>()
                } else {
                    vec![]
                };
                for word in dictionary().typos_while(&original, false, cancel) {
                    if !items.contains(&word) {
                        items.push(word);
                    }
                }
                items.truncate(6);
                items
            });
        }
        target.choices.as_ref().and_then(|v| v.get())
    } else {
        None
    };
    let loading = choices.is_none() && opt.typos;
    let labels: Vec<_> = choices
        .into_iter()
        .flatten()
        .take(5)
        .map(|w| case_like(raw, w.clone()))
        .collect();
    if loading {
        ui.weak("Hledám návrhy…");
    } else if labels.is_empty() {
        ui.weak(if opt.typos {
            "Bez návrhu"
        } else {
            "Návrhy překlepů jsou vypnuté"
        });
    }
    let count = labels.len() + 2 + usize::from(input.paste.is_some());
    if !loading && keys.movement != 0 {
        let selected = target
            .selected
            .map(|i| i as isize)
            .unwrap_or(if keys.movement > 0 { -1 } else { 0 });
        target.selected = Some((selected + keys.movement).rem_euclid(count as isize) as usize);
    }
    let confirm = keys.confirm && !loading;
    let selected = if loading { None } else { target.selected };
    for (i, label) in labels.iter().enumerate() {
        if action(ui, Icon::Spelling, label, i, selected, confirm) {
            apply(out, value, mark, label);
            ui.close();
            return;
        }
    }
    ui.separator();
    if action(
        ui,
        Icon::Close,
        "Ignorovat v této zprávě",
        labels.len(),
        selected,
        confirm,
    ) {
        let key = normalized(raw);
        ui.data_mut(|d| {
            d.get_temp_mut_or_default::<Ignored>(out.response.id)
                .0
                .insert(key);
        });
        ui.close();
        out.response.request_focus();
        ui.ctx().request_repaint();
    }
    if action(
        ui,
        Icon::Plus,
        "Přidat do osobního slovníku",
        labels.len() + 1,
        selected,
        confirm,
    ) && input.book.change(raw, true)
    {
        ui.close();
        out.response.request_focus();
        ui.ctx().request_repaint();
    }
    if let Some(error) = input.book.error {
        ui.colored_label(ROSE, error);
    }
    if let Some(request) = input.paste.as_deref_mut() {
        ui.separator();
        if action(
            ui,
            Icon::Image,
            "Vložit přílohu ze schránky",
            labels.len() + 2,
            selected,
            confirm,
        ) {
            *request = true;
            ui.close();
        }
    }
    if !loading {
        ui.separator();
        ui.label(
            RichText::new("↑ ↓ Výběr   ·   Enter Použít   ·   Esc Zavřít")
                .size(12.)
                .color(swatch().sub),
        );
    }
}

pub(in crate::app) fn process(
    ui: &Ui,
    out: &mut TextEditOutput,
    value: &mut String,
    mut input: Input<'_>,
    opt: Options,
    keys: Commands,
    send: bool,
    interaction: strip::Interaction,
) {
    let id = out.response.id;
    let popup = id.with("word-corrections");
    let active = opt.enabled && !value.is_empty() && out.response.enabled();
    if value.is_empty() || send {
        ui.data_mut(|d| d.remove::<Ignored>(id));
    }
    if active {
        input.book.load();
        if input.room_id.is_some() || opt.suggestions && opt.smart {
            input.book.preferences.load();
        }
    }
    let ignored = ui.data(|d| d.get_temp::<Ignored>(id)).unwrap_or_default();
    let env = id.with((
        opt,
        input.scope,
        &input.names,
        input.book.revision,
        input.book.preferences.revision,
        input.room_id,
        input.activity,
        &ignored.0,
    ));
    let stamp = env.with(value.as_str());
    let cursor = out
        .cursor_range
        .filter(|c| c.is_empty())
        .map(|c| c.primary.index);
    let mut pending = ui.data(|d| d.get_temp::<Pending>(id));
    let mut target = ui
        .data(|d| d.get_temp::<Target>(id))
        .filter(|t| t.stamp == stamp);
    let request = RetryOpen(stamp, cursor);
    let retry = ui.data_mut(|d| {
        let saved = d.get_temp::<RetryOpen>(id);
        if saved.is_some() {
            d.remove::<RetryOpen>(id);
        }
        saved == Some(request)
    });
    let mut open = (keys.open || retry)
        && active
        && !send
        && !keys.literal
        && !keys.cancel
        && out.response.has_focus()
        && ui.input(|i| i.focused);
    if !active || pending.as_ref().is_none_or(|p| p.stamp != stamp) {
        ui.data_mut(|d| {
            d.remove::<Pending>(id);
            d.remove::<Target>(id);
        });
        let previous = pending.take().filter(|p| p.env == env);
        if active {
            let mut auto = Vec::new();
            if !send
                && !keys.literal
                && out.response.changed()
                && let Some(caret) = cursor
            {
                // Carry completed spaces only across verified, append-only edits.
                // A paste, undo, selection, room switch or changed prefix cancels them.
                if let Some(prev) = &previous
                    && !prev.auto.is_empty()
                    && value.len() > prev.length
                    && let Some(prefix) = value.get(..prev.length)
                    && env.with(prefix) == prev.stamp
                    && prev.caret == Some(prefix.chars().count())
                    && caret == value.chars().count()
                {
                    auto.clone_from(&prev.auto);
                }
                for tail in keys.spaces.iter().rev() {
                    if let Some(i) = caret.checked_sub(*tail) {
                        auto.push(i)
                    }
                }
                if auto.len() > 16 {
                    auto.drain(..auto.len() - 16);
                }
            }
            // During append-only typing, keep completed words visible while the
            // worker checks the new tail. Only a fresh result is interactive.
            let last = previous.as_ref().and_then(|prev| {
                if !value
                    .get(..prev.length)
                    .is_some_and(|s| env.with(s) == prev.stamp)
                {
                    return None;
                }
                if prev.report.get().is_some() {
                    Some((prev.length, prev.report.clone()))
                } else {
                    prev.last.clone()
                }
            });
            let cache = previous.map(|p| p.cache).unwrap_or_default();
            let text = zeroize::Zeroizing::new(value.clone());
            let mut words = input.book.words.clone();
            input
                .book
                .preferences
                .include_words(input.room_id, &mut words);
            if !ignored.0.is_empty() {
                Arc::make_mut(&mut words).extend(ignored.0.iter().cloned());
            }
            let names = input.names.clone();
            let worker = cache.clone();
            let spaces = auto.clone();
            if let Some(report) = submit(ui.ctx(), move |cancel| {
                worker.lock().unwrap_or_else(|e| e.into_inner()).review(
                    Draft {
                        text: &text,
                        options: opt,
                        personal: &words,
                        names: &names,
                        spaces: &spaces,
                    },
                    cancel,
                )
            }) {
                pending = Some(Pending {
                    env,
                    stamp,
                    length: value.len(),
                    report,
                    prediction: strip::take_continuation(ui, id, stamp, value.len()),
                    ready_at: ui.input(|i| i.time) + f64::from(opt.delay_ms.min(400)) / 1000.,
                    last,
                    auto,
                    cache,
                    caret: cursor,
                    waiting: false,
                });
            } else if open {
                ui.data_mut(|d| d.insert_temp(id, request));
            }
        }
    }
    if keys.cancel || send || !active {
        target = None;
        Popup::close_id(ui.ctx(), popup);
    }
    if let Some(p) = pending.as_mut() {
        if keys.cancel || keys.literal || send || !out.response.has_focus() || p.caret != cursor {
            p.auto.clear();
            p.waiting = false;
        }
        if p.report.get().is_none() {
            p.waiting |= open;
            if let Some((limit, old)) = &p.last
                && let Some(result) = old.get()
            {
                let n = result.marks.partition_point(|m| m.bytes.end < *limit);
                display(out, &result.marks[..n], None, None);
            }
        } else {
            p.last = None;
            open |= std::mem::take(&mut p.waiting);
        }
    }
    let mut corrected = false;
    if let Some(p) = pending.as_mut()
        && let Some(report) = p.report.get()
    {
        if !p.auto.is_empty() {
            p.auto.clear();
            if !open
                && !send
                && out.response.has_focus()
                && ui.input(|i| i.focused)
                && !Popup::is_any_open(ui.ctx())
                && !keys.literal
                && !out.response.secondary_clicked()
            {
                for (i, fixed) in report.corrections.iter().rev() {
                    apply(out, value, &report.marks[*i], fixed);
                    corrected = true;
                }
            }
        }
        let caret = if open {
            out.cursor_range.map(|r| {
                let pos = r.primary.index;
                if pos > 0 && value.chars().nth(pos - 1) == Some(' ') {
                    pos - 1
                } else {
                    pos
                }
            })
        } else {
            None
        };
        let hit = display(out, &report.marks, caret, interaction.word_start());
        if (open || out.response.secondary_clicked()) && !keys.cancel {
            target = hit.map(|(index, anchor)| Target {
                stamp,
                index,
                anchor,
                choices: None,
                selected: open.then_some(0),
            });
            if target.is_some() {
                Popup::open_id(ui.ctx(), popup)
            } else {
                Popup::close_id(ui.ctx(), popup)
            }
        }
        if let Some(t) = target.as_mut()
            && let Some(mark) = report.marks.get(t.index)
        {
            let response = out.response.clone();
            let anchor = t.anchor.intersect(out.text_clip_rect);
            if anchor.is_positive() {
                let corrections = Popup::menu(&response)
                    .id(popup)
                    .open_memory(None)
                    .anchor(anchor)
                    .align(RectAlign::TOP_START)
                    .align_alternatives(&[
                        RectAlign::TOP_END,
                        RectAlign::BOTTOM_START,
                        RectAlign::BOTTOM_END,
                    ])
                    .gap(7.);
                context_menu::surface(ui, corrections, 278., |ui| {
                    menu(ui, out, value, mark, t, &mut input, opt, &keys)
                });
                // A manual correction can keep the character count unchanged
                // while invalidating all byte offsets in the previous report.
                corrected |= env.with(value.as_str()) != stamp;
            } else {
                Popup::close_id(ui.ctx(), popup)
            }
            if !Popup::is_id_open(ui.ctx(), popup) {
                target = None
            }
        }
    }
    if target.is_none() {
        Popup::close_id(ui.ctx(), popup);
        if let Some(request) = input.paste.as_deref_mut() {
            context_menu::surface(ui, Popup::context_menu(&out.response), 266., |ui| {
                if context_menu::action_row(
                    ui,
                    Icon::Image,
                    "Vložit přílohu ze schránky",
                    false,
                    "Ctrl+V",
                )
                .on_hover_text("Obrázky, soubory a videa · Ctrl+V")
                .clicked()
                {
                    *request = true;
                    ui.close();
                }
            });
        }
    }
    if !corrected && active && opt.suggestions && !send {
        // Keep the fast spelling pass independent. Submit the more expensive
        // search only for the current cursor and retry when the queue is full.
        let draft_id = id.with((value.as_str(), opt));
        let mut ranking = input.book.preferences.ranking(opt, input.room_id);
        ranking.activity = input.activity;
        let now = ui.input(|i| i.time);
        if let Some(p) = pending.as_mut()
            && p.prediction.is_none()
            && let Some(report) = p.report.get()
            && let Some(start) = report.tail
            && out.response.has_focus()
            && cursor == Some(value.chars().count())
            && !keys.literal
            && !Popup::is_any_open(ui.ctx())
            && (keys.open || !strip::dismissed(ui, id, draft_id))
            && (keys.open || now >= p.ready_at || {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64((p.ready_at - now).min(0.4)));
                false
            })
        {
            let last = report.marks.last().cloned();
            let text = zeroize::Zeroizing::new(value.clone());
            let mut words = input.book.words.clone();
            input
                .book
                .preferences
                .include_words(input.room_id, &mut words);
            if !ignored.0.is_empty() {
                Arc::make_mut(&mut words).extend(ignored.0);
            }
            let names = std::mem::take(&mut input.names);
            let ordering = ranking.clone();
            p.prediction = submit(ui.ctx(), move |cancel| {
                let draft = Draft {
                    text: &text,
                    options: opt,
                    personal: &words,
                    names: &names,
                    spaces: &[],
                };
                suggest::predict_ranked(&draft, last.as_slice(), start, &ordering, &cancel)
            });
        }
        let offer = pending
            .as_ref()
            .and_then(|p| p.prediction.as_ref()?.get()?.as_ref())
            .filter(|_| {
                target.is_none()
                    && !keys.literal
                    && !keys.cancel
                    && !out.response.secondary_clicked()
            });
        let undo = ui.input(|i| {
            i.events.iter().any(|e| {
                matches!(e, E::Key { key: Key::Z, pressed: true, modifiers, .. } if modifiers.command || modifiers.ctrl)
            })
        });
        let query = strip::ResultRef {
            env,
            opt,
            preferences: &mut input.book.preferences,
            ranking: &ranking,
            draft: draft_id,
            stamp,
            offer,
            suppress: (keys.literal || undo) && out.response.changed(),
            reopen: keys.open,
        };
        corrected = strip::finish(ui, out, value, query, interaction);
    } else {
        strip::clear(ui, id);
    }
    ui.data_mut(|d| {
        if let Some(p) = pending
            && !corrected
        {
            d.insert_temp(id, p)
        } else {
            d.remove::<Pending>(id)
        }
        if let Some(t) = target {
            d.insert_temp(id, t)
        } else {
            d.remove::<Target>(id)
        }
    });
}
