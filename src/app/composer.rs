//! Shared by room drafts, direct messages, captions and edits. The owning chat
//! retains the text and attachments. Only preferences are serialized.
use super::*;
use eframe::egui::{Event as InputEvent, ImeEvent};

pub(super) const ROW: f32 = 48.;
pub(super) const FOOTER: f32 = 24.;
const SHARING_ROW_LIMIT: u8 = 4;

// Keep all four actions reachable in the narrow side panel. The same
// measurements are used for wrapping, clipping and pointer hit testing.
pub(super) struct Controls {
    pub compact: bool,
    pub send: f32,
    pub emoji: f32,
    pub attach: f32,
}

impl Controls {
    pub(super) fn for_width(width: f32) -> Self {
        if width < 360. {
            Self {
                compact: true,
                send: 44.,
                emoji: 32.,
                attach: 36.,
            }
        } else {
            Self {
                compact: false,
                send: 52.,
                emoji: 42.,
                attach: 46.,
            }
        }
    }

    pub(super) fn insets(&self, fluent: bool) -> Vec2 {
        if self.compact {
            vec2(self.attach + 4., self.send + self.emoji)
        } else if fluent {
            vec2(self.attach + 14., self.send + self.emoji + 18.)
        } else {
            vec2(17., 171.)
        }
    }
}

pub(super) fn has_text(value: &str) -> bool {
    !value.trim().is_empty()
}

// Keep indentation and all paragraph breaks in real drafts. An isolated
// Return, including one restored from an older draft, has no visible content.
fn remove_blank_lines(value: &mut String) {
    if value.contains(['\n', '\r']) && !has_text(value) {
        value.retain(|c| c != '\n' && c != '\r');
    }
}

pub(super) fn can_send(value: &str, attachments: usize, ready: bool) -> bool {
    ready && (attachments > 0 || has_text(value)) && value.chars().count() <= CHAT_LIMIT
}

// A disabled send control keeps its slot but cannot take keyboard focus.
pub(super) fn send_button(ui: &mut Ui, area: Rect, enabled: bool, label: &str, hint: &str) -> bool {
    let active = enabled && ui.is_enabled();
    let theme = swatch();
    let visual = if area.width() < ROW {
        area.shrink2(vec2(4., 6.))
    } else {
        area.shrink2(vec2(6., 4.))
    };
    if active && !label.is_empty() {
        return button(ui, visual, label, Some(Icon::Send), theme.accent, theme.ink);
    }
    let sense = if active {
        Sense::click()
    } else {
        Sense::hover()
    };
    let hit = ui.allocate_rect(area, sense);
    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, active, hint));
    let hit = if active {
        hit.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        hit
    };
    let hit = hit.on_hover_text(hint);
    let (fill, border) = if active {
        controls::primary_colors(&hit)
    } else {
        (
            theme.card.lerp_to_gamma(theme.border, 0.48),
            Color32::TRANSPARENT,
        )
    };
    let p = ui.painter();
    p.rect(
        visual,
        6,
        fill,
        Stroke::new(1_f32, border),
        StrokeKind::Inside,
    );
    if active {
        controls::reveal(p, &hit, visual);
    }
    if active && hit.has_focus() {
        p.rect_stroke(
            visual.shrink(2.),
            5,
            Stroke::new(1.5_f32, theme.ink),
            StrokeKind::Inside,
        );
    }
    icon(
        p,
        visual.center(),
        Icon::Send,
        if active { theme.ink } else { theme.sub },
    );
    active && hit.clicked()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Options {
    // Reset the old shortcut once because Ctrl+Enter used to send in both modes.
    #[serde(rename = "plain_enter_sends")]
    pub enter_sends: bool,
    pub grow: bool,
    pub hint: bool,
    pub keep_drafts: bool,
    pub rows: u8,
    pub format: rich::Options,
    pub spell: spell::Options,
    pub receipts: delivery::Privacy,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            enter_sends: true,
            grow: true,
            hint: true,
            keep_drafts: true,
            rows: 8,
            format: rich::Options::default(),
            spell: Default::default(),
            receipts: Default::default(),
        }
    }
}

impl Options {
    pub(super) fn normalized(mut self) -> Self {
        self.rows = self.rows.clamp(2, 12);
        self
    }

    pub(super) fn shortcut(self) -> &'static str {
        if self.enter_sends {
            "Enter"
        } else {
            "Ctrl + Enter"
        }
    }

    pub(super) fn paint_hint(self, ui: &Ui, slot: Rect, draft: &Response, value: &str) {
        if !self.hint
            || !draft.has_focus()
            || !has_text(value)
            || !ui.is_enabled()
            || !ui.input(|i| i.focused)
            || Popup::is_any_open(ui.ctx())
        {
            return;
        }
        let p = ui.painter();
        let slot = slot.intersect(ui.clip_rect()).shrink2(vec2(4., 0.));
        let width = slot.width();
        let enter = if self.enter_sends {
            "Ctrl + Enter"
        } else {
            "Enter"
        };
        let label = format!("{enter}  nový řádek     ·     {}  odeslat", self.shortcut());
        let font = FontId::proportional(13.);
        let color = swatch().sub;
        let mut g = p.layout_no_wrap(label, font.clone(), color);
        if g.size().x > width {
            g = p.layout_no_wrap(format!("{}  odeslat", self.shortcut()), font, color)
        }
        if g.size().x <= width && g.size().y <= slot.height() {
            p.galley(
                Align2::RIGHT_CENTER
                    .anchor_size(slot.right_center(), g.size())
                    .min,
                g,
                color,
            );
        }
    }

    pub(super) fn settings(&mut self, ui: &mut Ui, book: &mut spell::Book, section: usize) {
        use settings_ui::{card, heading, hint, switch};
        match section {
            1 => return self.receipts.settings(ui),
            2 => return self.spell.settings(ui, book),
            3 => return self.format.settings(ui),
            _ => {}
        }
        card(ui, |ui| {
            heading(ui, "Odesílání zpráv");
            ui.radio_value(&mut self.enter_sends, false, "Ctrl + Enter pro odeslání");
            hint(ui, "Enter přidá nový řádek. Dvakrát Enter oddělí odstavce.");
            ui.radio_value(&mut self.enter_sends, true, "Enter pro odeslání");
            hint(
                ui,
                "Nový řádek vložíš přes Ctrl + Enter nebo Shift + Enter.",
            );
        });
        card(ui, |ui| {
            heading(ui, "Psaní zpráv");
            switch(ui, &mut self.grow, "Automaticky zvětšovat textové pole");
            ui.add_enabled_ui(self.grow, |ui| {
                ui.add(Slider::new(&mut self.rows, 2..=12).text("Maximální počet řádků"));
            });
            if self.grow && self.rows > SHARING_ROW_LIMIT {
                hint(ui, "Při sdílení obrazovky nejvýše 4 řádky.");
            }
            switch(ui, &mut self.hint, "Zobrazovat nápovědu kláves při psaní");
            switch(
                ui,
                &mut self.keep_drafts,
                "Zachovat rozepsané zprávy při přepnutí chatu",
            );
            hint(
                ui,
                "Text v uložených místnostech se automaticky ukládá šifrovaně na zařízení. Přílohy, dočasné místnosti a soukromé chaty zůstávají jen v otevřených chatech.",
            );
        });
    }

    pub(super) fn measure(
        self,
        ui: &Ui,
        id: Id,
        value: &str,
        width: f32,
        space: f32,
        sharing: bool,
    ) -> Editor {
        self.measure_frame(ui, id, value, vec2(width, space), Vec2::ZERO, sharing)
    }

    // The top strip spans the input frame, independently of the bottom row's
    // attachment, emoji and send buttons. Insets only constrain the draft text.
    pub(super) fn measure_frame(
        self,
        ui: &Ui,
        id: Id,
        value: &str,
        available: Vec2,
        insets: Vec2,
        sharing: bool,
    ) -> Editor {
        let width = (available.x - insets.x - insets.y).max(1.);
        let space = available.y;
        let line = ui
            .fonts_mut(|f| f.row_height(&FontId::proportional(16.)))
            .ceil();
        let limit = if !self.grow {
            1
        } else if sharing {
            self.rows.min(SHARING_ROW_LIMIT)
        } else {
            self.rows
        };
        let tools = formatting::tools_height(ui, id, value, self.format, available);
        let blank = !has_text(value);
        let status = if blank {
            0.
        } else {
            formatting::status_height(ui, id, value, width).min((space - tools).max(0.))
        };
        let space = space - tools - status;
        let suggestions = if blank {
            0.
        } else {
            spell::strip::height(ui, id, value, self.spell, vec2(available.x, space))
        };
        let space = space - suggestions;
        let width = (width - formatting::button_width(width)).max(1.);
        let preview = if !blank
            && self.format.preview
            && self.format.markdown
            && value.chars().count() <= CHAT_LIMIT
            && rich::styled(value)
            && space >= 85.
            && width >= 125.
        {
            (space * 0.42).clamp(62., 118.)
        } else {
            0.
        };
        let maximum = (line * f32::from(limit.saturating_sub(1))).min((space - preview).max(0.));
        let target = if blank || maximum == 0. {
            0.
        } else {
            let galley = crate::emoji::layout(
                ui.painter(),
                value,
                16.,
                swatch().text,
                (width - 8.).max(1.),
            );
            if galley.rows.len() > 1 {
                (galley.size().y.ceil() - line).clamp(0., maximum)
            } else {
                0.
            }
        };
        let height_id = id.with("draft-height");
        let extra = if !blank && ui.style().animation_time > 0. && self.grow {
            ui.ctx()
                .animate_value_with_time(height_id, target, 0.10)
                .clamp(0., maximum)
        } else {
            // Reset the animation as well as the visible size. A new draft
            // must not inherit the previous draft's last animated height.
            ui.ctx().animate_value_with_time(height_id, target, 0.);
            target
        };
        Editor {
            id,
            options: self,
            insets,
            extra: extra + preview + tools + status + suggestions,
            suggestions,
            status,
            tools,
            preview,
            line,
        }
    }

    pub(super) fn dialog(
        self,
        ui: &mut Ui,
        id: Id,
        value: &mut String,
        hint: &str,
        width: f32,
        spelling: spell::Input<'_>,
    ) -> bool {
        let editor = self.measure(ui, id, value, width - 18., 115., false);
        let (r, _) = ui.allocate_exact_size(vec2(width, ROW + editor.extra), Sense::hover());
        editor.paint_frame(ui, r);
        editor
            .show(ui, r.shrink2(vec2(9., 0.)), value, hint, true, spelling)
            .1
    }
}

impl BitWave {
    pub(crate) fn sync_room_draft(&mut self, flush: bool) {
        if self.find.ephemeral || self.media_locked() || crate::net::media_blocked() {
            return;
        }
        let Some(room) = self.effects.room_key else {
            return;
        };
        let Some(saved) = self.find.history.as_ref() else {
            return;
        };
        if self.media.saved_text.is_none_or(|(key, ..)| key != room)
            && !saved.entries.iter().any(|entry| entry.code == self.ticket)
        {
            return;
        }
        let now = Instant::now();
        let fingerprint = |s: &str| Id::new(s);
        let empty = fingerprint("");
        let keep = self.preferences.chat.keep_drafts;
        if self.media.saved_text.is_none_or(|(key, ..)| key != room) {
            let mut last = empty;
            match saved.load_draft(room) {
                Ok(Some(s)) => {
                    last = fingerprint(&s);
                    if keep && self.draft.is_empty() && has_text(&s) {
                        self.draft = s;
                    }
                }
                Ok(None) => {}
                Err(_) => {
                    self.error =
                        "Koncept se nepodařilo načíst. Původní data zůstala zachována.".into();
                }
            }
            self.media.saved_text = Some((room, last, last, now));
        }
        let Some((_, last, pending, since)) = self.media.saved_text.as_mut() else {
            return;
        };
        let text = if keep && has_text(&self.draft) {
            self.draft.as_str()
        } else {
            ""
        };
        let current = fingerprint(text);
        if current != *pending {
            *pending = current;
            *since = now;
        }
        if current == *last
            || (!flush && !text.is_empty() && since.elapsed() < Duration::from_millis(650))
        {
            return;
        }
        match saved.store_draft(room, text) {
            Ok(()) => *last = current,
            Err(_) => {
                *since = now;
                self.error = "Koncept se nepodařilo uložit na tomto zařízení.".into();
            }
        }
    }
}

pub(super) struct Editor {
    id: Id,
    options: Options,
    pub extra: f32,
    insets: Vec2,
    tools: f32,
    suggestions: f32,
    status: f32,
    preview: f32,
    line: f32,
}

// Capture the original modifiers on the actual key event. Checking lost_focus
// or key_pressed after rendering can mistake focus changes and repeats for sends.
fn keys(ui: &Ui, id: Id, options: Options, allow_send: bool, mut content: bool) -> bool {
    let ime_id = id.with("draft-ime");
    if !ui.is_enabled() || !ui.memory(|m| m.has_focus(id)) {
        ui.data_mut(|d| d.remove::<bool>(ime_id));
        return false;
    }
    let mut composing = ui.data(|d| d.get_temp::<bool>(ime_id).unwrap_or_default());
    let mut submit = false;
    ui.input_mut(|input| {
        let mut guarded = composing || !input.focused;
        for event in &mut input.events {
            match event {
                InputEvent::Ime(ime) => {
                    guarded = true;
                    composing = matches!(ime, ImeEvent::Preedit(s) if !s.is_empty());
                }
                InputEvent::Paste(s) => {
                    guarded = true;
                    if s.contains('\r') {
                        *s = s.replace("\r\n", "\n").replace('\r', "\n");
                    }
                }
                _ => {}
            }
        }
        input.events.retain_mut(|event| {
            // Text and Return can arrive in one input batch. Only suppress a
            // line break before the first word, never one following it.
            if let InputEvent::Text(s) = event {
                content |= has_text(s);
            }
            let InputEvent::Key {
                key: Key::Enter,
                pressed: true,
                repeat,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            if guarded || modifiers.alt || modifiers.mac_cmd || *repeat {
                return false;
            }
            let ctrl = modifiers.ctrl || modifiers.command;
            if modifiers.shift || ctrl == options.enter_sends {
                *modifiers = Modifiers::NONE;
                return content;
            }
            if allow_send {
                submit = true;
            }
            false
        });
    });
    ui.data_mut(|d| d.insert_temp(ime_id, composing));
    submit
}

impl Editor {
    fn text_growth(&self) -> f32 {
        (self.extra - self.preview - self.tools - self.status - self.suggestions).max(0.)
    }

    // Buttons follow the text block, excluding the toolbar, preview and suggestions.
    pub(super) fn controls(&self, frame: Rect) -> Rect {
        rect(
            frame.left(),
            frame.bottom() - ROW - self.text_growth() * 0.5,
            frame.width(),
            ROW,
        )
    }

    pub(super) fn paint_frame(&self, ui: &Ui, frame: Rect) {
        let theme = swatch();
        let focused =
            ui.is_enabled() && ui.memory(|m| m.has_focus(self.id)) && ui.input(|i| i.focused);
        let border = if focused {
            theme.border.lerp_to_gamma(theme.accent, 0.42)
        } else {
            theme.border
        };
        panel(ui.painter(), frame, 6, theme.card, border);
        if focused {
            ui.painter().hline(
                frame.shrink(5.).x_range(),
                frame.bottom() - 1.,
                Stroke::new(1.5_f32, theme.accent),
            );
        }
    }

    // When a delayed completion arrives, don't move an attachment's buttons
    // out from under the pointer. Keep only the geometry, never suggestion text.
    pub(super) fn attachment_row(&mut self, ui: &Ui, base: Rect) -> Rect {
        let id = self.id.with("attachment-row");
        let frame = ui.ctx().cumulative_frame_nr();
        if let Some((last, row, height)) = ui.data(|d| d.get_temp::<(u64, Rect, f32)>(id))
            && last.saturating_add(1) >= frame
            && height != self.suggestions
            && ui.input(|i| {
                i.pointer.interact_pos().is_some_and(|p| row.contains(p))
                    && !i.events.iter().any(|e| {
                        matches!(
                            e,
                            InputEvent::Key { pressed: true, .. }
                                | InputEvent::Text(_)
                                | InputEvent::Paste(_)
                                | InputEvent::Ime(_)
                        )
                    })
            })
        {
            self.extra += height - self.suggestions;
            self.suggestions = height;
        }
        let row = base.translate(vec2(0., -self.extra));
        ui.data_mut(|d| d.insert_temp(id, (frame, row, self.suggestions)));
        row
    }

    pub(super) fn show(
        self,
        ui: &mut Ui,
        area: Rect,
        value: &mut String,
        hint: &str,
        allow_send: bool,
        spelling: spell::Input<'_>,
    ) -> (Response, bool) {
        let id = self.id;
        remove_blank_lines(value);
        spelling.prepare(ui, id);
        let spell_keys = spell::keys(ui, id, self.options.spell);
        let tools = area.with_max_y(area.top() + self.tools);
        let strip = area
            .with_min_y(tools.bottom())
            .with_max_y(tools.bottom() + self.suggestions);
        let interaction = spell::strip::begin(ui, id, strip, value);
        let area = area
            .with_min_y(strip.bottom())
            .with_min_x(area.left() + self.insets.x)
            .with_max_x(area.right() - self.insets.y);
        let converted = self.status >= 26.
            && formatting::status(
                ui,
                id,
                value,
                area.with_max_y(area.top() + self.status),
                self.options.format,
            );
        let format_changed = converted || formatting::input(ui, id, value, self.options.format);
        let area = area.with_min_y(area.top() + self.status);
        if self.preview > 0. {
            let slot = Rect::from_min_size(area.min, vec2(area.width(), self.preview));
            formatting::preview(ui, id, slot, value, self.options.format);
        }
        let area = area.with_min_y(area.top() + self.preview);
        let area = formatting::aa_button(ui, id, area, self.tools > 0.);
        let send = keys(
            ui,
            id,
            self.options,
            allow_send
                && !interaction.block_send()
                && !spell_keys.block_send()
                && !Popup::is_any_open(ui.ctx()),
            has_text(value),
        );
        let view = Rect::from_center_size(
            area.center(),
            vec2(
                area.width().max(1.),
                (self.line + self.text_growth() + if self.options.grow { 2. } else { 0. })
                    .min(area.height()),
            ),
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(id)
                .max_rect(view)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(view.intersect(ui.clip_rect()));
        child.spacing_mut().scroll.floating = true;
        child.spacing_mut().scroll.floating_width = 4.;
        // Keep caret scrolling on real text baselines. Widget spacing would
        // otherwise scroll a few extra pixels from the previous line into view.
        child.spacing_mut().item_spacing.y = 0.;
        let mut scroll = ScrollArea::vertical()
            .animated(false)
            .id_salt("draft-lines")
            .min_scrolled_height(1.)
            .max_height(view.height())
            .auto_shrink([false, false]);
        if !has_text(value) {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let mut scroll = scroll.show(&mut child, |ui| {
            let mut layout = |ui: &Ui, text: &dyn TextBuffer, width: f32| {
                crate::emoji::layout(ui.painter(), text.as_str(), 16., swatch().text, width)
            };
            let mut out = TextEdit::multiline(value)
                .id(id)
                .font(FontId::proportional(16.))
                .layouter(&mut layout)
                .frame(false)
                .margin(0)
                .desired_rows(1)
                .desired_width((view.width() - 8.).max(1.))
                .hint_text(RichText::new(hint).color(swatch().sub))
                .char_limit(formatting::DRAFT_MAX)
                .show(ui);
            out.text_clip_rect = out.text_clip_rect.intersect(ui.clip_rect());
            if !value.is_empty() && !has_text(value) && !hint.is_empty() {
                // Whitespace can be intentional indentation before the first word.
                let at = out.galley_pos + vec2(out.galley.size().x + 2., 0.);
                ui.painter_at(out.text_clip_rect).text(
                    at,
                    Align2::LEFT_TOP,
                    hint,
                    FontId::proportional(16.),
                    swatch().sub,
                );
            }
            crate::emoji::overlay(
                &ui.painter_at(out.text_clip_rect),
                out.galley_pos,
                &out.galley,
                16.,
            );
            spell::process(
                ui,
                &mut out,
                value,
                spelling,
                spell_keys.after_formatting(format_changed),
                send,
                interaction,
            );
            if !self.options.grow && out.galley.rows.len() > 1 {
                // A single-line viewport can be taller than a rendered row.
                // Give the last row room to align its top with the viewport.
                let last = out.galley.rows.last().unwrap();
                ui.add_space((view.height() - last.size.y).max(0.) + 1.);
            }
            (out.response, out.galley)
        });
        let (mut response, galley) = scroll.inner;
        if !self.options.grow && galley.rows.len() > 1 {
            let offset = scroll.state.offset.y;
            let index = galley.rows.partition_point(|r| r.pos.y < offset);
            let above = &galley.rows[index.saturating_sub(1)];
            let below = galley.rows.get(index).unwrap_or(above);
            let nearest = if offset - above.pos.y < below.pos.y - offset {
                above
            } else {
                below
            };
            let max_offset = (scroll.content_size.y - scroll.inner_rect.height()).max(0.);
            let target = nearest.pos.y.clamp(0., max_offset);
            if (target - offset).abs() > 0.5 {
                scroll.state.offset.y = target;
                scroll.state.store(ui.ctx(), scroll.id);
                ui.ctx().request_repaint();
            }
        }
        let toolbar_changed = formatting::toolbar(ui, id, tools, value);
        if toolbar_changed || format_changed {
            response.mark_changed()
        }
        if response.changed() {
            remove_blank_lines(value);
            ui.ctx().request_repaint();
        }
        if ui.input(|i| {
            i.pointer.any_click()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| area.contains(p) && !view.contains(p))
        }) && ui.is_enabled()
            && !Popup::is_any_open(ui.ctx())
        {
            response.request_focus();
        }
        (
            response,
            send && !format_changed && !toolbar_changed && value.chars().count() <= CHAT_LIMIT,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use InputEvent as E;

    #[test]
    fn completion_does_not_move_the_attachment_under_the_pointer() {
        let ctx = Context::default();
        let base = rect(12., 230., 290., 78.);
        let at = base.right_top() + vec2(-20., 20.);
        let draw = |pos, strip, expected| {
            let _ = ctx.run(
                RawInput {
                    events: vec![E::PointerMoved(pos)],
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let mut editor = Options::default().measure(
                            ui,
                            Id::new("test-draft"),
                            "",
                            240.,
                            200.,
                            false,
                        );
                        editor.suggestions = strip;
                        editor.extra = strip;
                        let row = editor.attachment_row(ui, base);
                        assert_eq!(row.top(), base.top() - expected);
                        assert_eq!(editor.suggestions, expected);
                    });
                },
            );
        };
        draw(Pos2::ZERO, 0., 0.);
        draw(at, 40., 0.);
        draw(at, 40., 0.);
        draw(Pos2::ZERO, 40., 40.);
        draw(at - vec2(0., 40.), 0., 40.);
        draw(Pos2::ZERO, 0., 0.);
    }

    fn enter(modifiers: Modifiers, pressed: bool) -> E {
        E::Key {
            key: Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }
    }
    fn press(modifiers: Modifiers) -> Vec<E> {
        vec![enter(modifiers, true), enter(modifiers, false)]
    }
    fn frame(
        ctx: &Context,
        value: &mut String,
        options: Options,
        events: Vec<E>,
        focused: bool,
    ) -> bool {
        let mut sent = false;
        let _ = ctx.run(
            RawInput {
                events,
                screen_rect: Some(rect(0., 0., 500., 360.)),
                focused: true,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let id = ui.make_persistent_id("edit");
                    if focused {
                        ui.memory_mut(|m| m.request_focus(id));
                    } else {
                        ui.memory_mut(|m| m.surrender_focus(id));
                    }
                    let editor = options.measure(ui, id, value, 310., 180., false);
                    let r = rect(20., 15., 310., 44. + editor.extra);
                    sent |= editor
                        .show(
                            ui,
                            r,
                            value,
                            "",
                            true,
                            spell::Input::new(&mut Default::default(), 0, vec![]),
                        )
                        .1;
                });
            },
        );
        sent
    }

    #[test]
    fn space_autocorrects_and_native_undo_keeps_the_space() {
        let ctx = Context::default();
        let mut v = String::new();
        let mut opts = Options::default();
        opts.spell.auto_accents = true;
        opts.spell.auto_typos = true;
        assert!(!frame(
            &ctx,
            &mut v,
            opts,
            vec![E::Text("🙂 Prijdu".into())],
            true
        ));
        // The space must survive a full spell-check queue, even when the
        // retry frame has no input events.
        spell::defer_next_job(&ctx);
        assert!(!frame(&ctx, &mut v, opts, vec![E::Text(" ".into())], true));
        let deadline = Instant::now() + Duration::from_secs(5);
        while v != "🙂 Přijdu " && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
            assert!(!frame(&ctx, &mut v, opts, vec![], true));
        }
        assert_eq!(v, "🙂 Přijdu ");
        let undo = E::Key {
            key: Key::Z,
            pressed: true,
            repeat: false,
            physical_key: None,
            modifiers: Modifiers {
                ctrl: true,
                command: true,
                ..Default::default()
            },
        };
        assert!(!frame(&ctx, &mut v, opts, vec![undo], true));
        assert_eq!(v, "🙂 Prijdu ");
        assert!(!frame(
            &ctx,
            &mut v,
            opts,
            vec![E::Paste("ahojj ".into())],
            true
        ));
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(5));
            assert!(!frame(&ctx, &mut v, opts, vec![], true));
        }
        assert_eq!(v, "🙂 Prijdu ahojj ");
    }

    fn spell_key(key: Key) -> Vec<E> {
        [true, false]
            .into_iter()
            .map(|pressed| E::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: if key == Key::Space {
                    Modifiers::CTRL | Modifiers::COMMAND
                } else {
                    Modifiers::NONE
                },
            })
            .collect()
    }
    #[test]
    fn typing_ahead_keeps_space_fix_and_cursor_but_never_overwrites_edited_text() {
        let mut opts = Options::default();
        opts.spell.auto_accents = true;
        opts.spell.auto_typos = true;
        for (next, expected) in [
            ("ahojj", "přijdu ahoj dál"),
            ("streda", "přijdu středa dál"),
            ("prace", "přijdu prace dál"),
        ] {
            let ctx = Context::default();
            let mut s = String::new();
            for batch in [vec!["prijdu", " "], vec![next, " ", "dál"]] {
                spell::defer_next_job(&ctx);
                assert!(!frame(
                    &ctx,
                    &mut s,
                    opts,
                    batch.into_iter().map(|w| E::Text(w.into())).collect(),
                    true
                ));
            }
            let deadline = Instant::now() + Duration::from_secs(5);
            while s != expected && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(4));
                frame(&ctx, &mut s, opts, vec![], true);
            }
            assert_eq!(s, expected);
            frame(&ctx, &mut s, opts, vec![E::Text("!".into())], true);
            assert_eq!(s, format!("{expected}!"));
        }
        let ctx = Context::default();
        let mut s = String::new();
        frame(
            &ctx,
            &mut s,
            opts,
            vec![E::Text("prijdu".into()), E::Text(" ".into())],
            true,
        );
        s = "nechci měnit".into();
        for _ in 0..6 {
            frame(&ctx, &mut s, opts, vec![], true);
        }
        assert_eq!(s, "nechci měnit");
    }
    #[test]
    fn keyboard_correction_escape_and_ignore_are_draft_local() {
        let ctx = Context::default();
        let mut v = String::new();
        let opts = Options {
            enter_sends: true,
            ..Default::default()
        };
        let run =
            |v: &mut String, events| assert!(!frame(&ctx, v, opts, events, true), "must not send");
        let open = |v: &mut String| {
            run(v, spell_key(Key::Space));
            for _ in 0..150 {
                std::thread::sleep(Duration::from_millis(3));
                run(v, vec![]);
                if Popup::is_any_open(&ctx) {
                    break;
                }
            }
            assert!(Popup::is_any_open(&ctx), "keyboard popup for {v}");
            run(v, vec![]);
        };
        run(&mut v, vec![E::Text("Dekuji".into())]);
        open(&mut v);
        run(&mut v, spell_key(Key::Escape));
        assert_eq!(v, "Dekuji");
        assert!(!Popup::is_any_open(&ctx));
        open(&mut v);
        run(&mut v, spell_key(Key::ArrowDown));
        run(&mut v, spell_key(Key::Enter));
        assert_eq!(v, "Děkují");
        v.clear();
        run(&mut v, vec![]);
        run(&mut v, vec![E::Text("prijdu".into())]);
        open(&mut v);
        run(&mut v, spell_key(Key::ArrowDown));
        run(&mut v, spell_key(Key::Enter));
        assert_eq!(v, "prijdu");
        let ctrl = |key| E::Key {
            key,
            modifiers: Modifiers::CTRL | Modifiers::COMMAND,
            pressed: true,
            repeat: false,
            physical_key: None,
        };
        run(&mut v, vec![ctrl(Key::A)]);
        run(&mut v, vec![ctrl(Key::B)]);
        assert_eq!(v, "**prijdu**");
        run(&mut v, spell_key(Key::ArrowLeft));
        run(&mut v, spell_key(Key::Space));
        for _ in 0..10 {
            std::thread::sleep(Duration::from_millis(2));
            run(&mut v, vec![]);
        }
        assert!(!Popup::is_any_open(&ctx));
        v.clear();
        run(&mut v, vec![]);
        run(&mut v, vec![E::Text("prijdu".into())]);
        open(&mut v);
        run(&mut v, spell_key(Key::Enter));
        assert_eq!(v, "přijdu");
    }
    #[test]
    fn corrections_in_message_edit_and_caption_dialog_dont_submit() {
        for (name, hint) in [
            ("edit-message", "Text zprávy…"),
            ("media-caption", "Popisek (volitelný)"),
        ] {
            let ctx = Context::default();
            let mut v = String::new();
            let mut book = spell::Book::default();
            let mut run = |events| {
                let _ = ctx.run(
                    RawInput {
                        focused: true,
                        events,
                        screen_rect: Some(rect(0., 0., 600., 490.)),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            let id = ui.make_persistent_id((name, 1234));
                            ui.memory_mut(|m| m.request_focus(id));
                            assert!(!Options::default().dialog(
                                ui,
                                id,
                                &mut v,
                                hint,
                                380.,
                                spell::Input::new(&mut book, 1, vec![])
                            ));
                        });
                    },
                );
            };
            run(vec![E::Text("prijdu".into())]);
            run(spell_key(Key::Space));
            for _ in 0..150 {
                std::thread::sleep(Duration::from_millis(3));
                run(vec![]);
                if Popup::is_any_open(&ctx) {
                    break;
                }
            }
            run(vec![]);
            run(spell_key(Key::Enter));
            assert_eq!(v, "přijdu", "{name}");
        }
    }

    #[test]
    fn manual_unicode_correction_restarts_predictions() {
        let ctx = Context::default();
        let opts = Options::default();
        let mut v = String::new();
        let run = |s: &mut String, events| assert!(!frame(&ctx, s, opts, events, true));
        run(&mut v, vec![E::Paste("dekuji ".into())]);
        run(&mut v, spell_key(Key::Space));
        for _ in 0..250 {
            std::thread::sleep(Duration::from_millis(4));
            run(&mut v, vec![]);
            if Popup::is_any_open(&ctx) {
                break;
            }
        }
        assert!(Popup::is_any_open(&ctx));
        run(&mut v, spell_key(Key::ArrowDown));
        run(&mut v, spell_key(Key::Enter));
        assert_eq!(v, "děkují ");
        run(&mut v, vec![E::Text("pošlu ti poz".into())]);
        for _ in 0..250 {
            std::thread::sleep(Duration::from_millis(4));
            run(&mut v, vec![]);
            if spell::strip::showing(&ctx) {
                break;
            }
        }
        run(&mut v, vec![]);
        run(&mut v, spell_key(Key::Tab));
        assert_eq!(v, "děkují pošlu ti pozvánku");
    }

    #[test]
    fn only_confirmed_text_can_be_sent() {
        for with_tab in [false, true] {
            let ctx = Context::default();
            let opts = Options::default();
            let mut s = String::new();
            frame(
                &ctx,
                &mut s,
                opts,
                vec![E::Text("Pošlu ti poz".into())],
                true,
            );
            for _ in 0..250 {
                std::thread::sleep(Duration::from_millis(4));
                frame(&ctx, &mut s, opts, vec![], true);
                if spell::strip::showing(&ctx) {
                    break;
                }
            }
            assert!(spell::strip::showing(&ctx));
            frame(&ctx, &mut s, opts, vec![], true);
            let mut events = if with_tab {
                spell_key(Key::Tab)
            } else {
                Vec::new()
            };
            events.extend(press(Modifiers::NONE));
            let sent = frame(&ctx, &mut s, opts, events, true);
            assert_eq!(sent, !with_tab);
            assert_eq!(
                s,
                if with_tab {
                    "Pošlu ti pozvánku"
                } else {
                    "Pošlu ti poz"
                }
            );
        }
    }

    #[test]
    fn tab_does_not_submit_edit_or_caption() {
        for name in ["edit-message", "media-caption"] {
            let ctx = Context::default();
            let mut text = String::new();
            let mut book = spell::Book::default();
            let mut run = |events| {
                let _ = ctx.run(
                    RawInput {
                        focused: true,
                        events,
                        screen_rect: Some(rect(0., 0., 500., 360.)),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            let id = ui.make_persistent_id((name, 1234));
                            ui.memory_mut(|m| m.request_focus(id));
                            assert!(!Options::default().dialog(
                                ui,
                                id,
                                &mut text,
                                "Popisek…",
                                330.,
                                spell::Input::new(&mut book, 1, vec![])
                            ));
                        });
                    },
                );
            };
            run(vec![E::Text("Díky za pom".into())]);
            for _ in 0..250 {
                std::thread::sleep(Duration::from_millis(4));
                run(vec![]);
                if spell::strip::showing(&ctx) {
                    break;
                }
            }
            assert!(spell::strip::showing(&ctx));
            run(vec![]);
            run(spell_key(Key::Tab));
            assert_eq!(text, "Díky za pomoc");
        }
    }

    #[test]
    fn paste_keeps_selection_spaces_and_safe_limits() {
        let ctx = Context::default();
        let mut value = String::new();
        let opts = Options::default();
        let input = format!("  ž\t\n{}\n  ", "r".repeat(CHAT_LIMIT));
        assert!(!frame(
            &ctx,
            &mut value,
            opts,
            vec![E::Paste(input.clone())],
            true
        ));
        assert_eq!(value, input);
        assert!(!frame(&ctx, &mut value, opts, press(Modifiers::NONE), true));
        assert!(!frame(
            &ctx,
            &mut value,
            opts,
            vec![E::Paste("r".repeat(formatting::DRAFT_MAX))],
            true
        ));
        assert_eq!(value, input);
    }
    #[test]
    fn shortcuts_preserve_utf8_and_preview_can_be_disabled() {
        let ctx = Context::default();
        let mut value = "Příliš 🦀".to_string();
        let mut opts = Options::default();
        let key = |key| E::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL | Modifiers::COMMAND,
        };
        frame(&ctx, &mut value, opts, vec![key(Key::A)], true);
        assert!(!frame(&ctx, &mut value, opts, vec![key(Key::B)], true));
        assert_eq!(value, "**Příliš 🦀**");
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let id = Id::new("live-opt");
                assert!(opts.measure(ui, id, &value, 310., 220., false).preview > 0.);
                opts.format.preview = false;
                assert_eq!(opts.measure(ui, id, &value, 310., 220., false).preview, 0.);
            });
        });
    }

    #[test]
    fn ctrl_and_shift_enter_insert_newlines_only_plain_enter_submits() {
        let ctx = Context::default();
        let mut value = String::new();
        let opt = Options::default();
        for events in [
            vec![E::Text("Řádek".into())],
            press(Modifiers::CTRL | Modifiers::COMMAND),
            press(Modifiers::SHIFT),
            vec![E::Text("Další 😊".into())],
        ] {
            assert!(!frame(&ctx, &mut value, opt, events, true));
        }
        assert_eq!(value, "Řádek\n\nDalší 😊");
        assert!(frame(&ctx, &mut value, opt, press(Modifiers::NONE), true));
        assert_eq!(value, "Řádek\n\nDalší 😊");
        assert!(!frame(&ctx, &mut value, opt, press(Modifiers::NONE), false));
    }

    #[test]
    fn classic_shift_enter_paste_and_auto_repeat_are_safe() {
        let ctx = Context::default();
        let mut value = String::new();
        let opt = Options {
            enter_sends: true,
            ..Default::default()
        };
        let mut paste = vec![E::Paste("První\r\n\r\nDruhý".into())];
        paste.extend(press(Modifiers::NONE));
        assert!(!frame(&ctx, &mut value, opt, paste, true));
        assert_eq!(value, "První\n\nDruhý");
        assert!(!frame(&ctx, &mut value, opt, press(Modifiers::SHIFT), true));
        assert_eq!(value, "První\n\nDruhý\n");
        assert!(frame(
            &ctx,
            &mut value,
            opt,
            vec![enter(Modifiers::NONE, true)],
            true
        ));
        assert!(!frame(&ctx, &mut value, opt, press(Modifiers::NONE), true));
        let legacy = Options {
            enter_sends: false,
            ..opt
        };
        assert!(frame(
            &ctx,
            &mut value,
            legacy,
            press(Modifiers::CTRL),
            true
        ));
        assert!(!frame(
            &ctx,
            &mut value,
            opt,
            press(Modifiers::ALT | Modifiers::CTRL),
            true
        ));
    }

    #[test]
    fn ime_confirmation_does_not_send() {
        let ctx = Context::default();
        let mut value = String::new();
        let opt = Options {
            enter_sends: true,
            ..Default::default()
        };
        assert!(!frame(
            &ctx,
            &mut value,
            opt,
            vec![
                E::Ime(ImeEvent::Enabled),
                E::Ime(ImeEvent::Preedit("か".into()))
            ],
            true
        ));
        assert!(!frame(&ctx, &mut value, opt, press(Modifiers::NONE), true));
        assert!(!frame(
            &ctx,
            &mut value,
            opt,
            vec![
                E::Ime(ImeEvent::Commit("か".into())),
                enter(Modifiers::NONE, true),
                enter(Modifiers::NONE, false)
            ],
            true
        ));
    }

    #[test]
    fn inline_tools_page_without_opening_a_popup_in_small_edits() {
        let ctx = Context::default();
        let mut opt = Options::default();
        opt.format.pin_tools = true;
        let mut value = String::new();
        let mut run = |events: Vec<E>| {
            let out = ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(rect(0., 0., 500., 360.)),
                    focused: true,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let id = ui.make_persistent_id("narrow-editor");
                        let editor = opt.measure(ui, id, &value, 198., 44., true);
                        assert_eq!(editor.extra, 40.);
                        let r = rect(30., 25., 198., 84.);
                        let (input, sent) = editor.show(
                            ui,
                            r,
                            &mut value,
                            "Draft",
                            true,
                            spell::Input::new(&mut Default::default(), 0, vec![]),
                        );
                        assert!(!sent && input.rect.top() >= 65.);
                    });
                },
            );
            assert!(!Popup::is_any_open(&ctx));
            out.shapes
                .iter()
                .any(|e| matches!(&e.shape, Shape::Text(t) if t.galley.text()=="H1"))
        };
        assert!(!run(vec![]));
        let pos = pos2(208., 45.);
        for i in 0..2 {
            run(vec![E::PointerMoved(pos)]);
            for pressed in [true, false] {
                run(vec![E::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
            assert_eq!(run(vec![]), i == 1);
        }
        assert!(value.is_empty());
    }
    #[test]
    fn blank_lines_collapse_without_losing_indentation_or_paragraphs() {
        let ctx = Context::default();
        let opt = Options::default();
        let mut value = String::new();
        for events in [
            press(Modifiers::CTRL | Modifiers::COMMAND),
            press(Modifiers::SHIFT),
            vec![E::Paste("\r\n\r\n".into())],
        ] {
            assert!(!frame(&ctx, &mut value, opt, events, true));
            assert!(value.is_empty(), "{value:?}");
        }
        frame(&ctx, &mut value, opt, vec![E::Text("  ".into())], true);
        assert_eq!(value, "  ");
        assert!(!can_send(&value, 0, true));
        frame(&ctx, &mut value, opt, vec![E::Text("kód".into())], true);
        for _ in 0..2 {
            frame(&ctx, &mut value, opt, press(Modifiers::CTRL), true);
        }
        assert_eq!(value, "  kód\n\n");
        assert!(can_send(&value, 0, true));
        assert!(!can_send(&value, 1, false));
        assert!(can_send("", 1, true));
        assert!(!can_send("\n\t ", 0, true));
        assert!(!can_send(&"x".repeat(CHAT_LIMIT + 1), 1, true));
        let mut batch = vec![E::Text("Řádek".into())];
        batch.extend(press(Modifiers::CTRL));
        let mut next = String::new();
        frame(&Context::default(), &mut next, opt, batch, true);
        assert_eq!(next, "Řádek\n");
    }

    #[test]
    fn clearing_an_animated_draft_resets_the_row_in_both_layouts() {
        let ctx = Context::default();
        let opt = Options::default();
        for sharing in [false, true] {
            for (n, value) in ["a\nb\nc", "\n\n", "   ", "První", ""]
                .into_iter()
                .enumerate()
            {
                let _ = ctx.run(
                    RawInput {
                        time: Some(n as f64 + if sharing { 6. } else { 0. }),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            let editor = opt.measure(
                                ui,
                                Id::new(("reset", sharing)),
                                value,
                                270.,
                                240.,
                                sharing,
                            );
                            let area = rect(10., 10., 270., ROW + editor.extra);
                            if n == 0 {
                                assert!(editor.extra > 0.);
                            } else {
                                assert_eq!(editor.extra, 0.);
                            }
                            assert_eq!(editor.controls(area).center(), area.center());
                            assert_eq!(editor.controls(area).height(), ROW);
                        });
                    },
                );
            }
        }
    }

    #[test]
    fn settings_sharing_hint_only_when_the_row_limit_changes() {
        let ctx = Context::default();
        let mut book = spell::Book::default();
        for (grow, rows, expected) in [(false, 8, false), (true, 4, false), (true, 5, true)] {
            let mut options = Options {
                grow,
                rows,
                ..Default::default()
            };
            let out = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| options.settings(ui, &mut book, 0));
            });
            let shown = out.shapes.iter().any(|entry| {
                matches!(&entry.shape, Shape::Text(t) if t.galley.text() == "Při sdílení obrazovky nejvýše 4 řádky.")
            });
            assert_eq!(shown, expected, "grow={grow}, rows={rows}");
        }
    }

    #[test]
    fn growth_accounts_for_line_breaks_wrapping_sharing_and_small_viewports() {
        let ctx = Context::default();
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ui.style_mut().animation_time = 0.;
                let opt = Options::default();
                let measure =
                    |v: &str, w, h, sharing| opt.measure(ui, Id::new("e"), v, w, h, sharing);
                let text = "odstavec\n".repeat(12);
                let line = measure("", 410., 300., false).line;
                assert_eq!(measure("x", 410., 300., false).extra, 0.);
                assert!(measure("x\n\ny", 410., 300., false).extra > 1.5 * line);
                assert!(measure("Slovo ".repeat(20).as_str(), 110., 300., false).extra > 0.);
                assert_eq!(measure(&text, 410., 300., false).extra, line * 7.);
                assert_eq!(measure(&text, 410., 300., true).extra, line * 3.);
                assert_eq!(measure(&text, 410., 22., false).extra, 22.);
                assert_eq!(
                    Options { grow: false, ..opt }
                        .measure(ui, Id::new("f"), &text, 410., 300., false)
                        .extra,
                    0.
                );
            });
        });
    }

    #[test]
    fn room_editor_does_not_send_until_ctrl_and_keeps_paragraphs_in_history() {
        let ctx = Context::default();
        let mut app = BitWave {
            name: "Anna".into(),
            session: Some(Session::start("Anna".into(), None)),
            ..Default::default()
        };
        app.find.ephemeral = true;
        let render = |app: &mut BitWave, events| {
            app.poll(&ctx);
            let _ = ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(rect(0., 0., 800., 600.)),
                    focused: true,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let id = ui.make_persistent_id("Napiš zprávu…");
                        ui.memory_mut(|m| m.request_focus(id));
                        app.conversation(ui, ui.max_rect());
                    });
                },
            );
        };
        let start = Instant::now();
        while app.me.is_none() {
            render(&mut app, vec![]);
            assert!(start.elapsed() < Duration::from_secs(8));
            std::thread::sleep(Duration::from_millis(8));
        }
        let text = "Příloha\n\nDruhý odstavec";
        for events in [
            vec![E::Text("Příloha".into())],
            press(Modifiers::CTRL | Modifiers::COMMAND),
            press(Modifiers::SHIFT),
            vec![E::Text("Druhý odstavec".into())],
        ] {
            render(&mut app, events);
        }
        assert_eq!(app.draft, text);
        assert!(app.chat.iter().all(|l| l.meta.is_none()));
        render(&mut app, press(Modifiers::NONE));
        assert!(app.draft.is_empty());
        while !app.chat.iter().any(|l| l.body == text) {
            render(&mut app, vec![]);
            assert!(start.elapsed() < Duration::from_secs(10), "{}", app.error);
            std::thread::sleep(Duration::from_millis(8));
        }
        assert_eq!(app.chat.iter().filter(|l| l.meta.is_some()).count(), 1);
    }
}
