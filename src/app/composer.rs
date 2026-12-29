//! Shared by room drafts, direct messages, captions and edits. The owning chat
//! retains the text and attachments. Only preferences are serialized.
use super::*;
use eframe::egui::{Event as InputEvent, ImeEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Options {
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
            enter_sends: false,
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

    pub(super) fn paint_hint(self, p: &Painter, at: Pos2, width: f32, align: Align2) {
        let enter = if self.enter_sends {
            "Shift + Enter"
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
        if g.size().x <= width {
            p.galley(align.anchor_size(at, g.size()).min, g, color);
        }
    }

    pub(super) fn settings(&mut self, ui: &mut Ui, book: &mut spell::Book) {
        use settings_ui::{card, heading, hint, switch};
        card(ui, |ui| {
            heading(ui, "Odesílání zpráv");
            ui.radio_value(
                &mut self.enter_sends,
                false,
                "Ctrl + Enter pro odeslání  ·  doporučeno",
            );
            hint(ui, "Enter přidá nový řádek. Dvakrát Enter oddělí odstavce.");
            ui.radio_value(&mut self.enter_sends, true, "Enter pro odeslání");
            hint(
                ui,
                "Nový řádek vložíš přes Shift + Enter. Ctrl + Enter funguje v obou režimech.",
            );
        });
        card(ui, |ui| {
            heading(ui, "Psaní zpráv");
            switch(ui, &mut self.grow, "Automaticky zvětšovat textové pole");
            ui.add_enabled_ui(self.grow, |ui| {
                ui.add(Slider::new(&mut self.rows, 2..=12).text("Maximální počet řádků"));
            });
            hint(
                ui,
                "Při sdílení obrazovky se pole rozšíří nejvýše na čtyři řádky. Delší text můžeš posouvat.",
            );
            switch(ui, &mut self.hint, "Zobrazovat nápovědu kláves");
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
        self.receipts.settings(ui);
        self.spell.settings(ui, book);
        self.format.settings(ui);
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
            self.rows.min(4)
        } else {
            self.rows
        };
        let tools = formatting::tools_height(ui, id, value, self.format, available);
        let status = formatting::status_height(ui, id, value, width).min((space - tools).max(0.));
        let space = space - tools - status;
        let suggestions = spell::strip::height(ui, id, value, self.spell, vec2(available.x, space));
        let space = space - suggestions;
        let width = (width - formatting::button_width(width)).max(1.);
        let preview = if self.format.preview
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
        let target = if value.is_empty() || maximum == 0. {
            0.
        } else {
            let galley = crate::emoji::layout(
                ui.painter(),
                value,
                16.,
                swatch().text,
                (width - 8.).max(1.),
            );
            (galley.size().y.ceil() - line).clamp(0., maximum)
        };
        let extra = if ui.style().animation_time > 0. && self.grow {
            ui.ctx()
                .animate_value_with_time(id.with("draft-height"), target, 0.10)
                .clamp(0., maximum)
        } else {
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
        let (r, _) = ui.allocate_exact_size(vec2(width, 38. + editor.extra), Sense::hover());
        panel(
            ui.painter(),
            r,
            6,
            swatch().input,
            swatch().control_border(),
        );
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
                    if keep && self.draft.is_empty() {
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
        let text = if keep { self.draft.as_str() } else { "" };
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
fn keys(ui: &Ui, id: Id, options: Options, allow_send: bool) -> bool {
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
            if modifiers.shift || (!modifiers.ctrl && !modifiers.command && !options.enter_sends) {
                *modifiers = Modifiers::NONE;
                return true;
            }
            if allow_send && (modifiers.ctrl || modifiers.command || options.enter_sends) {
                submit = true;
            }
            false
        });
    });
    ui.data_mut(|d| d.insert_temp(ime_id, composing));
    submit
}

impl Editor {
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
        );
        let view = Rect::from_center_size(
            area.center(),
            vec2(
                area.width().max(1.),
                (self.line + self.extra
                    - self.preview
                    - self.tools
                    - self.status
                    - self.suggestions
                    + if self.options.grow { 2. } else { 0. })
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
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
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
                    self.options.spell,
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
        assert!(!frame(&ctx, &mut v, opts, vec![E::Text(" ".into())], true));
        for _ in 0..200 {
            if v == "🙂 Přijdu " {
                break;
            }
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
                assert!(!frame(
                    &ctx,
                    &mut s,
                    opts,
                    batch.into_iter().map(|w| E::Text(w.into())).collect(),
                    true
                ));
            }
            for _ in 0..150 {
                if s == expected {
                    break;
                }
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
            ("klipy-caption", "Popisek (volitelný)"),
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
            events.extend(press(Modifiers::CTRL | Modifiers::COMMAND));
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
        for name in ["edit-message", "klipy-caption"] {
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
        assert!(!frame(&ctx, &mut value, opts, press(Modifiers::CTRL), true));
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
    fn plain_and_shift_enter_insert_newlines_only_ctrl_submits() {
        let ctx = Context::default();
        let mut value = String::new();
        let opt = Options::default();
        for events in [
            vec![E::Text("Řádek".into())],
            press(Modifiers::NONE),
            press(Modifiers::SHIFT),
            vec![E::Text("Další 😊".into())],
        ] {
            assert!(!frame(&ctx, &mut value, opt, events, true));
        }
        assert_eq!(value, "Řádek\n\nDalší 😊");
        assert!(frame(&ctx, &mut value, opt, press(Modifiers::CTRL), true));
        assert_eq!(value, "Řádek\n\nDalší 😊");
        assert!(!frame(&ctx, &mut value, opt, press(Modifiers::CTRL), false));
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
        assert!(frame(&ctx, &mut value, opt, press(Modifiers::CTRL), true));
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
            press(Modifiers::NONE),
            press(Modifiers::SHIFT),
            vec![E::Text("Druhý odstavec".into())],
        ] {
            render(&mut app, events);
        }
        assert_eq!(app.draft, text);
        assert!(app.chat.iter().all(|l| l.meta.is_none()));
        render(&mut app, press(Modifiers::CTRL));
        assert!(app.draft.is_empty());
        while !app.chat.iter().any(|l| l.body == text) {
            render(&mut app, vec![]);
            assert!(start.elapsed() < Duration::from_secs(10), "{}", app.error);
            std::thread::sleep(Duration::from_millis(8));
        }
        assert_eq!(app.chat.iter().filter(|l| l.meta.is_some()).count(), 1);
    }
}
