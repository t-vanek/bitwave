use super::*;
use crate::net::archive::Hash;

pub(in crate::app) fn download_notice(sharing: bool, original_only: bool) -> &'static str {
    if original_only {
        "Soubor můžeš stáhnout jen od odesílatele, dokud je připojený k této místnosti."
    } else if sharing {
        "V místnostech se sdílenou historií můžeš stahovat od více členů. Dokud jsi v takové místnosti připojený, BitWave automaticky nabízí ověřené části souboru jen jejím členům. Vypneš v Nastavení → Úložiště."
    } else {
        "V místnostech se sdílenou historií můžeš stahovat od více členů. Automatické sdílení stažených částí máš vypnuté v Nastavení → Úložiště."
    }
}

fn upload_notice(original_only: bool) -> &'static str {
    if original_only {
        "Soubor mohou členové stáhnout jen od tebe. Zůstaň připojený a původní soubor neměň ani nepřesouvej."
    } else {
        "Soubor si mohou stáhnout i noví členové s přístupem k historii. Připojení členové mohou ověřené části automaticky sdílet mezi sebou v této místnosti. Původní soubor neměň ani nepřesouvej, aby ho mohli dál stahovat i od tebe."
    }
}

// The panel, pending selection, draft and reply move together with their room tab.
pub(in crate::app) enum Selected {
    Image {
        item: Rendered,
        from_pixels: bool,
        name: String,
    },
    File {
        path: PathBuf,
        name: String,
        size: u64,
        lifetime: files::Lifetime,
        thumb: attachment_tile::Thumbnail,
    },
}

impl Selected {
    // The draft keeps the full encoded bytes, but only a small, bounded
    // animation for the composer. Thinning adds the omitted frame delays.
    pub(super) fn compact(mut self) -> Self {
        if let Self::Image { item, .. } = &mut self {
            while item.pic.as_ref().is_some_and(|p| p.frames.len() > 32) {
                item.reduce_frames();
            }
            if let Some(pic) = &mut item.pic {
                let [w, h] = pic.size;
                let side = if pic.frames.len() > 1 { 72 } else { 192 };
                if w > side || h > side {
                    for slide in &mut pic.frames {
                        let pixels = std::mem::take(&mut slide.pixels);
                        let rgba = image::RgbaImage::from_raw(w as u32, h as u32, pixels)
                            .expect("decoded RGBA dimensions");
                        let small = image::imageops::thumbnail(
                            &rgba,
                            (w * side / w.max(h)).max(1) as u32,
                            (h * side / w.max(h)).max(1) as u32,
                        );
                        pic.size = [small.width() as usize, small.height() as usize];
                        slide.pixels = small.into_raw();
                    }
                }
            }
        }
        self
    }

    pub(in crate::app) fn read(path: PathBuf) -> anyhow::Result<Self> {
        let (name, size) = files::inspect(&path)?;
        let inline = path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| {
                ["png", "jpg", "jpeg", "jfif", "gif", "webp", "bmp"]
                    .iter()
                    .any(|e| ext.eq_ignore_ascii_case(e))
            });
        // Keep original bytes if they fit. Try a bounded conversion before falling back to a file.
        if inline && size <= picture::IMPORT_LIMIT as u64 {
            let mut bytes = Vec::new();
            std::fs::File::open(&path)?
                .take(picture::IMPORT_LIMIT as u64 + 1)
                .read_to_end(&mut bytes)?;
            anyhow::ensure!(
                bytes.len() as u64 == size,
                "Soubor se změnil. Vyber ho znovu."
            );
            if let Ok(pic) = picture::decode(&bytes) {
                return Ok(Self::Image {
                    item: Rendered::new(Arc::new(bytes), Some(pic)),
                    from_pixels: false,
                    name,
                });
            }
            if let Ok(bytes) = picture::import(&bytes)
                && let Ok(pic) = picture::decode(&bytes)
            {
                return Ok(Self::Image {
                    item: Rendered::new(Arc::new(bytes), Some(pic)),
                    from_pixels: true,
                    name,
                });
            }
        }
        Ok(Self::File {
            path,
            name,
            size,
            lifetime: files::Lifetime::default(),
            thumb: attachment_tile::Thumbnail::default(),
        })
    }
}

impl Panel {
    pub(in crate::app) fn attachment_count(&self) -> usize {
        self.pending.len()
    }
    pub(in crate::app) fn transfer_height(&self) -> f32 {
        50. * (usize::from(!self.downloads.is_empty())
            + usize::from(self.upload_job.is_some() || self.image_result.is_some()))
            as f32
    }
    pub(in crate::app) fn send_hint(&self, options: composer::Options) -> String {
        let shortcut = if options.hint {
            format!("  ·  {}", options.shortcut())
        } else {
            String::new()
        };
        if self.opening.is_some() {
            "Připravuji přílohy…".into()
        } else if self.pending.len() > 1 {
            format!(
                "Odeslat vše ({}){shortcut}\nPopisek a odpověď patří k první příloze.",
                self.pending.len()
            )
        } else {
            format!("Odeslat zprávu{shortcut}")
        }
    }

    pub(in crate::app) fn file_bar(&mut self, ui: &mut Ui, r: Rect) -> f32 {
        let mut height = 0.;
        if !self.downloads.is_empty() {
            self.downloads.bar(ui, r);
            height = 50.;
        }
        let Some(job) = &mut self.upload_job else {
            if self.image_result.is_some() {
                let area = r.translate(vec2(0., -height));
                fit_text(
                    ui.painter(),
                    area,
                    &format!("Odesílám obrázek…  ·  Zbývá příloh: {}", self.outbox.len()),
                    13.,
                    swatch().accent,
                );
                return height + 50.;
            }
            return height;
        };
        let r = r.translate(vec2(0., -height));
        let mut row = ui.new_child(UiBuilder::new().id_salt("file-transfer").max_rect(r));
        row.set_clip_rect(r.intersect(ui.clip_rect()));
        if !job.ui(&mut row) && self.outbox.is_empty() {
            self.upload_job = None;
            ui.ctx().request_repaint();
        } else if job.active() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        height + 50.
    }

    pub(in crate::app) fn file_card(
        &mut self,
        ui: &Ui,
        r: Rect,
        id: Hash,
        file: &files::Meta,
        online: bool,
    ) {
        let busy = self.downloads.has(id);
        file.repaint_at_expiry(ui.ctx());
        let expired = file.expired();
        let mut validity = file.validity_label();
        if file.original_only() && r.width() >= 230. {
            validity.push_str(" · jen od odesílatele");
        }
        let enabled = ui.is_enabled() && online && !busy && !expired && !self.preview_open();
        let hit = ui.interact(
            r,
            ui.id().with(("save-file", id)),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let label = if busy {
            "Ve frontě"
        } else {
            "Uložit jako…"
        };
        let notice = if expired {
            "Platnost nabídky vypršela. Požádej odesílatele o nové sdílení souboru."
        } else {
            download_notice(files::sharing(), file.original_only())
        };
        hit.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                enabled,
                if validity.is_empty() {
                    format!("{} · {label} · {notice}", file.name)
                } else {
                    format!("{} · {validity} · {label} · {notice}", file.name)
                },
            )
        });
        let focus = enabled && (hit.hovered() || hit.has_focus());
        let p = ui.painter();
        let (fill, border) = if enabled {
            controls::interaction(&hit, swatch().bg, swatch().border)
        } else {
            (swatch().bg, swatch().border)
        };
        panel(p, r, 9, fill, border);
        if enabled {
            controls::reveal(p, &hit, r);
        }
        let inner = r.shrink2(vec2(9., if validity.is_empty() { 9. } else { 4. }));
        file_name(p, inner.with_max_y(inner.top() + 20.), &file.name);
        let small = r.width() < 188.;
        let save = if small {
            inner.with_min_y(inner.bottom() - 19.)
        } else {
            rect(inner.right() - 84., inner.top() + 20., 84., 18.)
        };
        let size = rect(
            inner.left(),
            inner.top() + 20.,
            if small {
                inner.width()
            } else {
                inner.width() - 86.
            },
            18.,
        );
        fit_text(p, size, &files::size(file.size), 13., swatch().sub);
        if !validity.is_empty() {
            fit_text(
                p,
                rect(inner.left(), size.bottom(), inner.width(), 14.),
                &validity,
                if inner.width() < 100. { 10. } else { 12. },
                if expired { AMBER } else { swatch().sub },
            );
        }
        center(
            p,
            save.center(),
            label,
            13.,
            if focus {
                swatch().text
            } else if enabled {
                swatch().accent
            } else {
                swatch().sub
            },
        );
        let hint = if !online {
            "Pro stažení se připoj k místnosti."
        } else if busy {
            "Nejdřív dokonči nebo zavři předchozí přenos."
        } else {
            "Stahuj jen od důvěryhodných lidí. Pro pokračování ve stahování zvol stejnou složku a název."
        };
        let hit = hit.on_hover_ui(|ui| {
            ui.label(format!("{} · {}", file.name, files::size(file.size)));
            if !validity.is_empty() {
                ui.label(&validity);
            }
            if expired || file.original_only() || (online && !busy) {
                ui.label(notice);
            }
            if !expired {
                settings_ui::hint(ui, hint);
            }
        });
        if enabled && hit.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.saving = Some(id);
        }
    }
}

// Keep the final extension visible even when the name is too long for the bubble.
fn file_name(p: &Painter, r: Rect, name: &str) {
    let font = FontId::proportional(15.);
    if let Some((stem, ext)) = name.rsplit_once('.')
        && p.layout_no_wrap(name.into(), font.clone(), swatch().text)
            .size()
            .x
            > r.width()
    {
        let suffix = p.layout_no_wrap(format!(".{ext}"), font, swatch().text);
        let x = r.right() - suffix.size().x;
        if x > r.left() + 14. {
            fit_text(p, r.with_max_x(x), stem, 15., swatch().text);
            p.galley(
                pos2(x, r.center().y - suffix.size().y / 2.),
                suffix,
                swatch().text,
            );
            return;
        }
    }
    fit_text(p, r, name, 15., swatch().text);
}

impl BitWave {
    pub(in crate::app) fn show_shared_files(&mut self, ctx: &Context) {
        use crate::app::shared_files::Selection;
        let available =
            self.session.is_some() && !self.media_locked() && !self.media.preview_open();
        let Some(action) = self.media.files.show(
            ctx,
            &self.media.names,
            &self.find.title,
            self.session.as_ref(),
            &mut self.media.downloads,
            available,
        ) else {
            return;
        };
        match action {
            Selection::Jump(cursor) => self.media.seek = Some(cursor),
            Selection::Download(id, file) => {
                if let Err(message) = self.save_offer(id, &file) {
                    self.media.files.download_error(message);
                }
            }
        }
        ctx.request_repaint();
    }

    pub(in crate::app) fn save_file(&mut self) {
        let Some(id) = self.media.saving.take() else {
            return;
        };
        let Some(file) = message_actions::find(&self.chat, id)
            .and_then(|line| line.meta.as_ref())
            .filter(|m| !m.details.deleted)
            .and_then(|m| m.details.file.clone())
        else {
            return;
        };
        if let Err(message) = self.save_offer(id, &file) {
            self.error = message;
        }
    }

    fn save_offer(&mut self, id: Hash, file: &files::Meta) -> Result<(), String> {
        if self.media.downloads.has(id)
            || self.media_locked()
            || self.media.preview_open()
            || self.session.is_none()
        {
            return Ok(());
        }
        if file.expired() {
            return Err("Platnost nabídky vypršela.".into());
        }
        #[cfg(not(test))]
        let Some(path) = files::choose_save(&file.name) else {
            return Ok(());
        };
        #[cfg(test)]
        let Some((path, hold)) = self.media.test_destination.take() else {
            return Ok(());
        };
        if crate::net::media_blocked() || self.media_locked() {
            return Ok(());
        }
        // The native save dialog can stay open beyond the signed deadline.
        if file.expired() {
            return Err("Během výběru umístění vypršela platnost nabídky.".into());
        }
        self.media.downloads.enqueue(id, file, path)?;
        #[cfg(test)]
        self.media.downloads.hold_after(id, hold);
        Ok(())
    }

    pub(in crate::app) fn attachment_bar(&mut self, ui: &mut Ui, r: Rect) -> f32 {
        if !self.media.has_attachment() {
            return 0.;
        }
        let active = self.chat_exposed();
        let media = &mut self.media;
        let count = media.pending.len() + usize::from(media.opening.is_some());
        let r = if count == 1 {
            let width = if matches!(media.pending.front(), Some(Selected::File { .. })) {
                390.
            } else {
                326.
            };
            r.with_max_x(r.right().min(r.left() + width))
        } else {
            r
        };
        let live_only = crate::net::live_only(&self.ticket);
        let remove = attachment_tile::strip(ui, r, count, &mut media.page, |ui, r, index| {
            match media.pending.get_mut(index) {
                Some(Selected::Image {
                    item,
                    from_pixels,
                    name,
                }) => {
                    let info = if *from_pixels {
                        "Obrázek odešleš společně se zprávou."
                    } else {
                        "Originál může obsahovat polohu a další metadata. Ve sdílené historii ho uvidí i noví členové."
                    };
                    let (thumb, remove) = attachment_tile::card(
                        ui,
                        r,
                        name,
                        &files::size(item.bytes.len() as u64),
                        info,
                    );
                    let handled = item.paint_draft(ui, thumb, active);
                    if !handled
                        && ui
                            .interact(thumb, ui.id().with("draft-zoom"), Sense::click())
                            .on_hover_cursor(CursorIcon::ZoomIn)
                            .on_hover_text("Zvětšit náhled")
                            .clicked()
                    {
                        media.zoom = Some(item.bytes.clone());
                    }
                    let x = thumb.right() + 10.;
                    fit_text(
                        ui.painter(),
                        rect(x, r.bottom() - 29., r.right() - x - 8., 22.),
                        if *from_pixels {
                            "Kliknutím zvětšíš náhled"
                        } else {
                            "Originál včetně metadat"
                        },
                        12.,
                        swatch().sub,
                    );
                    remove
                }
                Some(Selected::File {
                    path,
                    size,
                    lifetime,
                    thumb,
                    ..
                }) => {
                    let tip = upload_notice(lifetime.original_only() || live_only);
                    thumb.file(ui, r, path, *size, lifetime, tip)
                }
                None => {
                    attachment_tile::card(
                        ui,
                        r,
                        "Načítám přílohy…",
                        "Přípravu můžeš zrušit.",
                        "Čekám na načtení přílohy.",
                    )
                    .1
                }
            }
        });
        if let Some(index) = remove {
            if index == media.pending.len() {
                // A late result belongs to this receiver only.
                media.opening = None;
            } else {
                media.pending.remove(index);
            }
            media.focus = true;
            ui.ctx().request_repaint();
        }
        r.height() + 7.
    }

    pub(in crate::app) fn send_attachment(&mut self, ctx: &Context) {
        if self.media_locked()
            || crate::net::media_blocked()
            || !self.media.can_append()
            || self.media.pending.is_empty()
        {
            return;
        }
        self.media.outbox = std::mem::take(&mut self.media.pending);
        self.media.page = 0;
        self.media.file_caption = Some((std::mem::take(&mut self.draft), self.media.reply.take()));
        self.media.upload_job = None;
        self.advance_attachments(ctx);
        ctx.request_repaint();
    }

    // One in-flight post per room. Only committed items leave the queue.
    pub(in crate::app) fn advance_attachments(&mut self, ctx: &Context) {
        if !self.media.sending_attachments() || self.media_locked() || crate::net::media_blocked() {
            return;
        }
        if let Err(error) = self.next_attachment() {
            crate::app::Category::Chat.error("Odesílání příloh se zastavilo");
            let media = &mut self.media;
            self.error = format!("Odesílání příloh se zastavilo. {error}");
            media.pending = std::mem::take(&mut media.outbox);
            media.upload_job = None;
            media.image_result = None;
            if let Some((caption, reply)) = media.file_caption.take() {
                if self.draft.is_empty() {
                    self.draft = caption;
                }
                if media.reply.is_none() {
                    media.reply = reply;
                }
            }
            media.focus = true;
            ctx.request_repaint();
        } else if self.media.sending_attachments() {
            ctx.request_repaint_after(Duration::from_millis(75));
        }
    }

    fn next_attachment(&mut self) -> anyhow::Result<()> {
        let media = &mut self.media;
        if media.image_result.is_some() || media.upload_job.is_some() {
            if let Some(result) = &media.image_result {
                match result.try_recv() {
                    Ok(Ok(())) => media.image_result = None,
                    Ok(Err(message)) => anyhow::bail!("{message}"),
                    Err(mpsc::TryRecvError::Empty) => return Ok(()),
                    Err(mpsc::TryRecvError::Disconnected) => {
                        anyhow::bail!("Chybí potvrzení obrázku. Zkontroluj historii.")
                    }
                }
            } else if let Some(job) = &media.upload_job {
                if job.active() {
                    return Ok(());
                }
                if job.failed() {
                    anyhow::bail!("{}", job.message().unwrap_or("Přenos se nezdařil."));
                }
            }
            media.outbox.pop_front();
            media.file_caption = None;
            if media.outbox.is_empty() {
                return Ok(());
            }
            media.upload_job = None;
        }
        let session = self
            .session
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Připoj se k místnosti."))?;
        let (text, reply) = media.file_caption.clone().unwrap_or_default();
        match media.outbox.front() {
            Some(Selected::Image { item, .. }) => {
                let (done, result) = mpsc::channel();
                let input = Input::DraftImage {
                    text,
                    bytes: item.bytes.clone(),
                    reply,
                    done,
                };
                anyhow::ensure!(
                    session.tx.try_send(input).is_ok(),
                    "Obrázek se nepodařilo odeslat."
                );
                media.image_result = Some(result);
            }
            Some(Selected::File {
                path,
                name,
                size,
                lifetime,
                ..
            }) => {
                let current = files::inspect(path)?;
                anyhow::ensure!(
                    current.0 == *name && current.1 == *size,
                    "Soubor {name} se změnil. Vyber ho znovu."
                );
                media.upload_job = Some(files::Job::upload_with(
                    session,
                    path.clone(),
                    text,
                    reply,
                    *lifetime,
                )?);
            }
            None => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sharing_notices_distinguish_sender_only_and_recipient_opt_out() {
        assert!(upload_notice(true).contains("jen od tebe"));
        assert!(!upload_notice(true).contains("automaticky"));
        assert!(upload_notice(false).contains("v této místnosti"));
        assert!(download_notice(true, false).contains("jen jejím členům"));
        assert!(download_notice(false, false).contains("vypnuté"));
        for enabled in [false, true] {
            assert!(download_notice(enabled, false).contains("Nastavení → Úložiště"));
            assert!(download_notice(enabled, true).contains("jen od odesílatele"));
        }
    }

    #[test]
    fn update_packages_alone_or_in_mixed_drops_are_not_attachments() {
        let ctx = Context::default();
        let mut app = BitWave::default();
        for paths in [
            &["BitWave.BWUPDATE"][..],
            &["keys.bwkeys"],
            &["a.txt", "keys.bwkeys"],
        ] {
            let _ = ctx.run(
                RawInput {
                    dropped_files: paths
                        .iter()
                        .map(|name| DroppedFile {
                            path: Some(PathBuf::from(*name)),
                            ..Default::default()
                        })
                        .collect(),
                    ..Default::default()
                },
                |ctx| app.drop_attachment(ctx),
            );
            assert!(!app.media.preview_open());
            assert_eq!(app.error.is_empty(), paths.len() == 1);
        }
    }

    #[test]
    fn selection_keeps_inline_previews_and_only_inspects_other_files() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        for (name, gif) in [("snímek.PNG", false), ("animace.gif", true)] {
            let path = dir.path().join(name);
            std::fs::write(&path, picture::fixture(gif))?;
            assert!(matches!(
                Selected::read(path)?,
                Selected::Image {
                    from_pixels: false,
                    ..
                }
            ));
        }
        let path = dir.path().join("poznámky.txt");
        let data = picture::fixture(false);
        std::fs::write(&path, &data)?;
        assert!(
            matches!(Selected::read(path)?, Selected::File { name, size, .. }
            if name == "poznámky.txt" && size == data.len() as u64)
        );

        let path = dir.path().join("velký.jpg");
        let len = picture::LIMIT as u64 + 1;
        std::fs::File::create(&path)?.set_len(len)?;
        assert!(matches!(Selected::read(path)?, Selected::File { size, .. } if size == len));
        Ok(())
    }

    #[test]
    fn mixed_drop_appends_and_middle_close_preserves_other_items_and_text() -> anyhow::Result<()> {
        use eframe::egui::Event;
        let temp = tempfile::tempdir()?;
        let image = temp.path().join("A.png");
        let video = temp.path().join("B.mp4");
        let doc = temp.path().join("C.pdf");
        std::fs::write(&image, picture::fixture(false))?;
        std::fs::write(&video, b"video")?;
        std::fs::write(&doc, b"document")?;
        let ctx = Context::default();
        let mut app = BitWave {
            draft: "Výlet".into(),
            ..Default::default()
        };
        app.media.reply = Some([7; 32]);
        let frame = |app: &mut BitWave, events, paths: Vec<PathBuf>| {
            ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 930., 520.)),
                    events,
                    dropped_files: paths
                        .into_iter()
                        .map(|path| DroppedFile {
                            path: Some(path),
                            ..Default::default()
                        })
                        .collect(),
                    ..Default::default()
                },
                |ctx| {
                    app.drop_attachment(ctx);
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        app.attachment_bar(ui, rect(10., 300., 900., 78.));
                    });
                    app.media_dialogs(ctx);
                },
            )
        };
        let wait = |app: &mut BitWave| {
            let start = Instant::now();
            while app.media.opening.is_some() {
                frame(app, vec![], vec![]);
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        frame(&mut app, vec![], vec![image, video]);
        wait(&mut app);
        frame(&mut app, vec![], vec![doc]);
        wait(&mut app);
        assert!(app.error.is_empty(), "{}", app.error);
        assert_eq!(app.media.pending.len(), 3);
        let out = frame(&mut app, vec![], vec![]);
        for name in ["A.png", "B.mp4", "C.pdf"] {
            assert!(
                out.shapes
                    .iter()
                    .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text()==name)),
                "{name}"
            );
        }
        let pos = pos2(588., 320.);
        frame(&mut app, vec![Event::PointerMoved(pos)], vec![]);
        for pressed in [true, false] {
            frame(
                &mut app,
                vec![Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                }],
                vec![],
            );
        }
        assert_eq!(app.media.pending.len(), 2);
        assert!(
            matches!(app.media.pending.front(), Some(Selected::Image {name,..}) if name=="A.png")
        );
        assert!(
            matches!(app.media.pending.back(), Some(Selected::File {name,..}) if name=="C.pdf")
        );
        assert_eq!(app.draft, "Výlet");
        assert_eq!(app.media.reply, Some([7; 32]));
        assert!(!app.media.sending_attachments());
        frame(
            &mut app,
            vec![],
            vec![temp.path().join("missing.txt"); files::MAX_ATTACHMENTS - 1],
        );
        wait(&mut app);
        assert!(app.error.contains("nejvýše"));
        assert_eq!(app.media.pending.len(), 2);
        Ok(())
    }

    #[test]
    fn mixed_queue_stops_on_changed_file_and_retry_never_reposts_first_image() -> anyhow::Result<()>
    {
        let temp = tempfile::tempdir()?;
        let image = temp.path().join("Snímek.png");
        let doc = temp.path().join("List.pdf");
        let gif = temp.path().join("Smích.gif");
        std::fs::write(&image, picture::fixture(false))?;
        std::fs::write(&doc, b"example")?;
        std::fs::write(&gif, picture::fixture(true))?;
        let ctx = Context::default();
        let mut app = BitWave {
            name: "Eva".into(),
            session: Some(Session::start("Eva".into(), None)),
            ..Default::default()
        };
        app.find.ephemeral = true;
        let wait = |app: &mut BitWave, ready: fn(&BitWave) -> bool| {
            let start = Instant::now();
            while !ready(app) {
                app.poll(&ctx);
                assert!(
                    start.elapsed() < Duration::from_secs(10),
                    "timeout: {}",
                    app.error
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        wait(&mut app, |a| a.me.is_some());
        app.media.pending.extend(prepare_many(
            vec![image, doc.clone(), gif],
            3,
            Selected::read,
        )?);
        app.draft = "Jeden popisek".into();
        std::fs::write(&doc, b"changed size")?;
        app.send_attachment(&ctx);
        app.send_attachment(&ctx);
        wait(&mut app, |a| {
            !a.media.sending_attachments() && a.chat.iter().any(|line| line.body == "Jeden popisek")
        });
        assert!(app.error.contains("se změnil"), "{}", app.error);
        assert_eq!(app.media.pending.len(), 2);
        assert!(app.draft.is_empty());
        assert!(
            matches!(app.media.pending.front(), Some(Selected::File { name,.. }) if name=="List.pdf")
        );
        std::fs::write(&doc, b"example")?;
        app.error.clear();
        app.send_attachment(&ctx);
        wait(&mut app, |a| {
            !a.media.sending_attachments()
                && a.chat
                    .iter()
                    .filter_map(|line| line.meta.as_ref())
                    .filter(|m| m.mine)
                    .count()
                    >= 3
        });
        let own: Vec<_> = app
            .chat
            .iter()
            .filter_map(|line| line.meta.as_ref())
            .filter(|m| m.mine)
            .collect();
        assert_eq!(own.len(), 3);
        assert_eq!(own.iter().filter(|m| m.image.is_some()).count(), 2);
        assert_eq!(own.iter().filter(|m| m.details.file.is_some()).count(), 1);
        assert_eq!(
            app.chat
                .iter()
                .filter(|line| line.body == "Jeden popisek")
                .count(),
            1
        );
        assert!(app.media.pending.is_empty() && app.error.is_empty());
        Ok(())
    }

    #[test]
    fn inline_card_is_non_modal_and_cancel_keeps_caption_and_reply() -> anyhow::Result<()> {
        use eframe::egui::Event;
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("náhled.PNG");
        let bytes = picture::fixture(true);
        std::fs::write(&path, &bytes)?;
        let ctx = Context::default();
        let mut app = BitWave {
            draft: "Rozepsaný text".into(),
            ..Default::default()
        };
        app.media.reply = Some([5; 32]);
        let frame = |app: &mut BitWave, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 296., 500.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        app.conversation(ui, ui.max_rect());
                    });
                    app.media_dialogs(ctx);
                },
            )
        };
        let (tx, rx) = mpsc::channel();
        app.media.opening = Some(rx);
        let cancel = |app: &mut BitWave| {
            // At this width even the short caption wraps. Locate the card at its
            // actual height rather than assuming a single-line text edit.
            let output = frame(app, vec![]);
            let card = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Rect(shape)
                        if (shape.rect.height() - attachment_tile::HEIGHT).abs() < 1.
                            && shape.rect.width() > 200. =>
                    {
                        Some(shape.rect)
                    }
                    _ => None,
                })
                .expect("visible attachment above draft");
            assert!(card.bottom() <= 417.);
            let pos = card.right_top() + vec2(-20., 20.);
            frame(app, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    app,
                    vec![Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
            assert!(!app.media.has_attachment());
            assert_eq!(app.draft, "Rozepsaný text");
            assert_eq!(app.media.reply, Some([5; 32]));
            assert!(app.media.upload_job.is_none());
        };
        cancel(&mut app);
        assert!(
            tx.send(Selected::read(path.clone()).map(|item| vec![item]))
                .is_err()
        );
        app.media
            .pending
            .push_back(Selected::read(path.clone())?.compact());
        let Some(Selected::Image { item, .. }) = app.media.pending.front() else {
            panic!()
        };
        assert_eq!(&*item.bytes, &bytes);
        // The GIF signature wins even though this fixture has a PNG extension.
        assert_eq!(item.pic.as_ref().unwrap().frames.len(), 2);
        assert!(!app.room_dialog_open());
        let out = frame(&mut app, vec![]);
        assert!(out.shapes.iter().any(|entry| matches!(&entry.shape,Shape::Text(t) if t.galley.text()=="náhled.PNG" && t.pos.y < 400.)));
        assert!(ctx.memory(|m| m.top_modal_layer().is_none()));
        let Some(Selected::Image { item, .. }) = app.media.pending.front_mut() else {
            panic!()
        };
        assert_eq!(item.frame, 0);
        item.next = Instant::now();
        frame(&mut app, vec![]);
        let Some(Selected::Image { item, .. }) = app.media.pending.front() else {
            panic!()
        };
        assert_eq!(item.frame, 1);
        assert_eq!(&*item.bytes, &bytes);
        cancel(&mut app);
        let doc = temp.path().join("Dokument.txt");
        std::fs::write(&doc, b"example")?;
        app.media.pending.push_back(Selected::read(doc)?);
        cancel(&mut app);
        Ok(())
    }

    #[test]
    fn ctrl_enter_sends_the_staged_image_once_with_its_caption() -> anyhow::Result<()> {
        use eframe::egui::Event;
        let ctx = Context::default();
        let mut app = BitWave {
            name: "Eva".into(),
            session: Some(Session::start("Eva".into(), None)),
            ..Default::default()
        };
        app.find.ephemeral = true;
        app.preferences.chat.enter_sends = false;
        let frame = |app: &mut BitWave, events| {
            app.poll(&ctx);
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 800., 600.)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        app.conversation(ui, ui.max_rect());
                    });
                    app.media_dialogs(ctx);
                },
            );
        };
        let until = |app: &mut BitWave, ready: fn(&BitWave) -> bool| {
            let start = Instant::now();
            while !ready(app) {
                frame(app, vec![]);
                assert!(
                    start.elapsed() < Duration::from_secs(8),
                    "timeout: {}",
                    app.error
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        until(&mut app, |a| a.me.is_some());
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("obrázek.png");
        std::fs::write(&path, picture::fixture(false))?;
        app.media.open(&ctx, vec![path]);
        until(&mut app, |a| !a.media.pending.is_empty());
        frame(&mut app, vec![Event::Text("Snímek".into())]);
        assert_eq!(app.draft, "Snímek");
        assert!(!app.chat.iter().any(|m| m.body == "Snímek"));
        frame(
            &mut app,
            [true, false]
                .into_iter()
                .map(|pressed| Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .collect(),
        );
        assert_eq!(app.draft, "Snímek\n");
        assert!(app.media.has_attachment() && !app.media.sending_attachments());
        frame(
            &mut app,
            vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::CTRL,
            }],
        );
        assert!(
            !app.media.has_attachment() && app.draft.is_empty(),
            "{}",
            app.error
        );
        until(&mut app, |a| a.chat.iter().any(|m| m.body == "Snímek\n"));
        let sent = app
            .chat
            .iter()
            .filter(|m| m.body == "Snímek\n")
            .collect::<Vec<_>>();
        assert_eq!(sent.len(), 1);
        assert!(
            sent[0]
                .meta
                .as_ref()
                .is_some_and(|m| m.mine && m.image.is_some())
        );
        Ok(())
    }

    #[test]
    fn new_file_previews_get_the_default_lifetime_and_wait_for_confirmation() -> anyhow::Result<()>
    {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("návrh.pdf");
        std::fs::write(&path, b"example")?;
        let ctx = Context::default();
        let mut app = BitWave::default();
        app.media.pending.push_back(Selected::read(path)?);
        let render = |app: &mut BitWave| {
            ctx.run(
                RawInput {
                    screen_rect: Some(rect(0., 0., 800., 600.)),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        app.attachment_bar(ui, rect(16., 380., 670., attachment_tile::HEIGHT));
                    });
                },
            )
        };
        let _ = render(&mut app);
        let out = render(&mut app);
        for label in ["Platnost", "24 hodin"] {
            assert!(
                out.shapes
                    .iter()
                    .any(|s| { matches!(&s.shape, Shape::Text(t) if t.galley.text() == label) }),
                "Missing selector label {label}"
            );
        }
        assert!(
            matches!(app.media.pending.front(), Some(Selected::File { lifetime, .. })
            if *lifetime == files::Lifetime::Day)
        );
        assert!(app.media.upload_job.is_none());
        Ok(())
    }

    #[test]
    fn lock_discards_pending_preview_and_save_request_without_losing_the_draft() {
        let mut app = BitWave {
            draft: "Rozepsaný popisek".into(),
            ..Default::default()
        };
        app.media.reply = Some([5; 32]);
        let (tx, rx) = mpsc::channel();
        app.media.opening = Some(rx);
        app.media.saving = Some([7; 32]);
        assert!(app.media.preview_open());
        app.media.cancel_files();
        assert!(tx.send(Err(anyhow::anyhow!("cancelled"))).is_err());
        assert!(!app.media.preview_open() && app.media.saving.is_none());
        assert_eq!(app.draft, "Rozepsaný popisek");
        assert_eq!(app.media.reply, Some([5; 32]));
    }

    #[test]
    fn file_card_requires_a_click_in_a_connected_room_and_an_active_offer() {
        use eframe::egui::Event;
        let mut file = files::Meta {
            name: format!("{}.pdf", "dokument".repeat(7)),
            size: 12_345,
            token: Default::default(),
            hash: [8; 32],
            root: [0; 32],
            validity: Default::default(),
        };
        let ctx = Context::default();
        let mut panel = Panel::default();
        let id = [1; 32];
        let r = rect(20., 20., 120., 78.);
        for (online, validity, allowed) in [
            (false, files::Validity::Legacy, false),
            (true, files::Validity::Legacy, true),
            (true, files::Validity::Until(1), false),
            (true, files::Lifetime::Day.start(), true),
            (true, files::Validity::Original, true),
        ] {
            file.validity = validity;
            panel.saving = None;
            for pressed in [None, Some(true), Some(false)] {
                let mut events = vec![Event::PointerMoved(r.center())];
                if let Some(pressed) = pressed {
                    events.push(Event::PointerButton {
                        pos: r.center(),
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
                        CentralPanel::default().show(ctx, |ui| {
                            panel.file_card(ui, r, id, &file, online);
                        });
                    },
                );
                assert!(
                    out.shapes
                        .iter()
                        .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == ".pdf"))
                );
                let expected = file.validity_label();
                if !expected.is_empty() {
                    assert!(
                        out.shapes.iter().any(|s| {
                            matches!(&s.shape, Shape::Text(t) if t.galley.text() == expected)
                        }),
                        "Missing status {expected}"
                    );
                }
                assert_eq!(
                    panel.saving,
                    (allowed && pressed == Some(false)).then_some(id)
                );
            }
        }
    }
}
