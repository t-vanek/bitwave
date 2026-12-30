//! Each attachment belongs to the same pair as the draft and the private session.
use super::*;
use crate::files::{self, Job};
use crate::net::archive::{Change, Hash, Post};
use std::{collections::VecDeque, path::PathBuf};

use media::Selected;
use std::sync::mpsc;
pub(super) type Preparing = mpsc::Receiver<anyhow::Result<Vec<Selected>>>;

#[derive(Default)]
pub(super) enum Attachment {
    #[default]
    None,
    Pending {
        files: VecDeque<Selected>,
        page: usize,
    },
    SendingImage {
        done: mpsc::Receiver<Result<(), String>>,
        caption: String,
        files: VecDeque<Selected>,
    },
    Transfer {
        job: Job,
        caption: String,
        files: VecDeque<Selected>,
    },
}

impl Attachment {
    pub(super) fn height(&self) -> f32 {
        match self {
            Self::None => 0.,
            Self::Pending { .. } => 84.,
            Self::Transfer { .. } | Self::SendingImage { .. } => 50.,
        }
    }

    pub(super) fn count(&self) -> usize {
        match self {
            Self::Pending { files, .. } => files.len(),
            _ => 0,
        }
    }

    pub(super) fn image_only(&self) -> bool {
        matches!(self, Self::Pending{files,..} if !files.is_empty() && files.iter().all(|i|matches!(i,Selected::Image{..})))
    }
    pub(super) fn available(&self) -> bool {
        match self {
            Self::Transfer { files, .. } => files.is_empty(),
            Self::SendingImage { .. } => false,
            _ => true,
        }
    }
}

pub(super) fn can_stop(post: &Post) -> bool {
    post.details.stoppable_file(post.mine).is_some()
}

pub(super) fn offer(ui: &mut Ui, r: Rect, file: &files::Meta, available: bool) -> bool {
    file.repaint_at_expiry(ui.ctx());
    let expired = file.expired();
    let validity = file.validity_label();
    let mut detail = files::size(file.size);
    if !validity.is_empty() {
        detail.push_str(" · ");
        detail.push_str(&validity);
    }
    let hint = if expired {
        "Platnost nabídky vypršela. Požádej odesílatele o nové sdílení."
    } else {
        "Soubor poskytuje jen odesílatel. Po obnovení spojení bude stahování pokračovat."
    };
    file_row(
        ui,
        r,
        &file.name,
        &detail,
        if expired { ROSE } else { swatch().sub },
        hint,
        (available && !expired).then_some("Uložit jako…"),
    )
}

fn file_row(
    ui: &mut Ui,
    r: Rect,
    name: &str,
    detail: &str,
    color: Color32,
    hint: &str,
    action: Option<&str>,
) -> bool {
    let right = if action.is_some() { 124. } else { 4. };
    let label = rect(r.left() + 6., r.top() + 1., r.width() - right - 6., 22.);
    fit_text(ui.painter(), label, name, 15., swatch().text);
    ui.allocate_rect(label, Sense::hover()).on_hover_text(name);
    let sub = label.translate(vec2(0., 21.));
    fit_text(ui.painter(), sub, detail, 12., color);
    ui.allocate_rect(sub, Sense::hover())
        .on_hover_text(format!("{detail}\n{hint}"));
    action.is_some_and(|label| {
        button(
            ui,
            rect(r.right() - 116., r.top() + 5., 112., 34.),
            label,
            None,
            swatch().input,
            swatch().accent,
        )
    })
}

impl Chat {
    // Keep this separate from Attachment so stopping a previous offer never
    // cancels the current transfer or discards a pending caption.
    pub(super) fn confirm_stop(&mut self, ui: &mut Ui, r: Rect, id: Hash) -> bool {
        let Some(file) = self
            .messages
            .iter()
            .find(|m| m.details.id == id && can_stop(m))
            .and_then(|m| m.details.file.as_deref())
        else {
            return false;
        };
        file.repaint_at_expiry(ui.ctx());
        let line = |y| rect(r.left(), r.top() + y, r.width(), 24.);
        fit_text(
            ui.painter(),
            line(10.),
            "Ukončit sdílení souboru?",
            18.,
            swatch().text,
        );
        fit_text(ui.painter(), line(40.), &file.name, 15., swatch().accent);
        ui.allocate_rect(line(40.), Sense::hover())
            .on_hover_text(&file.name);
        fit_text(
            ui.painter(),
            line(76.),
            "Po synchronizaci už soubor nepůjde stáhnout.",
            14.,
            swatch().text,
        );
        fit_text(
            ui.painter(),
            line(98.),
            "Stažené kopie příjemci zůstanou.",
            14.,
            swatch().sub,
        );
        let y = r.top() + 142.;
        if button(
            ui,
            rect(r.left() + 140., y, 104., 36.),
            "Zpět",
            None,
            swatch().field,
            swatch().sub,
        ) {
            return false;
        }
        if button(
            ui,
            rect(r.left(), y, 128., 36.),
            "Ano, ukončit",
            None,
            swatch().field,
            ROSE,
        ) {
            if self
                .session
                .tx
                .try_send(Input::Change(Change::StopSharing(id)))
                .is_err()
            {
                self.problem = "Sdílení se nepodařilo ukončit. Zkus to znovu.".into();
            } else {
                self.problem.clear();
            }
            return false;
        }
        true
    }

    #[cfg(test)]
    pub(super) fn stage_file(&mut self, path: PathBuf) {
        self.stage_files(vec![path]);
    }

    // Synchronous only for an already materialized .txt overflow draft and tests.
    pub(super) fn stage_files(&mut self, paths: Vec<PathBuf>) {
        let capacity = files::MAX_ATTACHMENTS.saturating_sub(self.attachment.count());
        self.add_items(media::prepare_many(paths, capacity, Selected::read));
    }

    pub(super) fn prepare_files(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.prepare(ctx, move |cap| {
                media::prepare_many(paths, cap, Selected::read)
            })
        }
    }

    pub(super) fn prepare(
        &mut self,
        ctx: &Context,
        read: impl FnOnce(usize) -> anyhow::Result<Vec<Selected>> + Send + 'static,
    ) {
        if !self.attachment.available() || self.opening.is_some() || crate::net::media_blocked() {
            return;
        }
        let capacity = files::MAX_ATTACHMENTS.saturating_sub(self.attachment.count());
        let (tx, rx) = mpsc::channel();
        self.opening = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(read(capacity));
            ctx.request_repaint();
        });
    }

    fn add_items(&mut self, result: anyhow::Result<Vec<Selected>>) {
        let items = match result {
            Ok(items) if !items.is_empty() => items,
            Ok(_) => return,
            Err(e) => {
                self.problem = e.to_string();
                return;
            }
        };
        if !self.attachment.available()
            || items.len() + self.attachment.count() > files::MAX_ATTACHMENTS
        {
            self.problem = "Další přílohy teď nelze přidat.".into();
            return;
        }
        if let Attachment::Pending { files, page } = &mut self.attachment {
            *page = files.len();
            files.extend(items);
        } else {
            self.attachment = Attachment::Pending {
                files: items.into(),
                page: 0,
            };
        }
        self.problem.clear();
    }

    pub(super) fn confirm_file(&mut self) {
        if self.opening.is_some()
            || crate::net::media_blocked()
            || !matches!(self.attachment, Attachment::Pending { .. })
        {
            return;
        }
        let caption = std::mem::take(&mut self.draft);
        self.start_file(caption);
    }

    fn start_file(&mut self, caption: String) {
        let Attachment::Pending { mut files, page } = std::mem::take(&mut self.attachment) else {
            return;
        };
        let Some(file) = files.front() else {
            return;
        };
        match file {
            Selected::Image { item, .. } => {
                let (done, rx) = mpsc::channel();
                let input = Input::DraftImage {
                    text: caption.clone(),
                    bytes: item.bytes.clone(),
                    reply: None,
                    done,
                };
                if self.session.tx.try_send(input).is_ok() {
                    self.attachment = Attachment::SendingImage {
                        done: rx,
                        caption,
                        files,
                    };
                    self.problem.clear();
                    return;
                }
                self.problem = "Obrázek se nepodařilo odeslat.".into();
            }
            Selected::File {
                path,
                name,
                size,
                lifetime,
                ..
            } => {
                let invalid = match files::inspect(path) {
                    Ok((n, s)) if n == *name && s == *size => None,
                    Ok(_) => Some("Soubor se změnil. Vyber ho prosím znovu.".to_owned()),
                    Err(error) => Some(error.to_string()),
                };
                if let Some(error) = invalid {
                    self.problem = format!("{name} · {error}");
                    files.pop_front();
                } else {
                    match Job::upload_with(
                        &self.session,
                        path.clone(),
                        caption.clone(),
                        None,
                        *lifetime,
                    ) {
                        Ok(job) => {
                            self.attachment = Attachment::Transfer {
                                job,
                                caption,
                                files,
                            };
                            self.problem.clear();
                            return;
                        }
                        Err(error) => self.problem = error.to_string(),
                    }
                }
            }
        }
        if !files.is_empty() {
            self.attachment = Attachment::Pending { files, page };
        }
        if self.draft.is_empty() {
            self.draft = caption;
        }
    }

    pub(super) fn poll_attachment(&mut self, ctx: &Context) {
        if crate::net::media_blocked() {
            self.opening = None;
            return;
        }
        if let Some(rx) = &self.opening {
            match rx.try_recv() {
                Ok(result) => {
                    self.opening = None;
                    self.add_items(result);
                    ctx.request_repaint();
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.opening = None;
                    self.problem = "Čtení přílohy se přerušilo.".into();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Attachment::SendingImage {
            done,
            files,
            caption,
        } = &mut self.attachment
        {
            let result = match done.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err("Odeslání obrázku se přerušilo.".into())
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(75));
                    return;
                }
            };
            let success = result.is_ok();
            if let Err(message) = result {
                self.problem = message;
                if self.draft.is_empty() {
                    self.draft = std::mem::take(caption)
                }
            } else {
                files.pop_front();
            }
            self.attachment = if files.is_empty() {
                Attachment::None
            } else {
                Attachment::Pending {
                    files: std::mem::take(files),
                    page: 0,
                }
            };
            if success && self.attachment.count() > 0 {
                self.start_file(String::new())
            }
            ctx.request_repaint();
            return;
        }
        let Attachment::Transfer {
            files,
            job,
            caption,
        } = &mut self.attachment
        else {
            return;
        };
        if files.is_empty() || crate::net::media_blocked() {
            return;
        }
        if job.active() {
            ctx.request_repaint_after(Duration::from_millis(75));
            return;
        }
        let failed = job.failed();
        if failed {
            self.problem = job.message().unwrap_or("Přenos se nezdařil.").to_owned();
            if self.draft.is_empty() {
                self.draft = std::mem::take(caption);
            }
        } else {
            files.pop_front();
            caption.clear();
            if files.is_empty() {
                return;
            }
        }
        self.attachment = Attachment::Pending {
            files: std::mem::take(files),
            page: 0,
        };
        if !failed {
            self.start_file(String::new());
        }
        ctx.request_repaint();
    }

    pub(super) fn save_file(&mut self, id: Hash, meta: &files::Meta) {
        if !self.downloads_bound {
            self.problem = "Počkej na načtení soukromé konverzace a zkus to znovu.".into();
            return;
        }
        if meta.expired() {
            self.problem = "Platnost nabídky vypršela.".into();
            return;
        }
        if let Some(path) = files::choose_save(&meta.name)
            && !crate::net::media_blocked()
        {
            if meta.expired() {
                self.problem = "Platnost nabídky vypršela.".into();
                return;
            }
            match self.downloads.enqueue(id, meta, path) {
                Ok(()) => self.problem.clear(),
                Err(error) => self.problem = error,
            }
        }
    }

    pub(super) fn attachment_row(&mut self, ui: &mut Ui, r: Rect, exposed: bool) {
        let close = match &mut self.attachment {
            Attachment::None => return,
            Attachment::SendingImage { .. } => {
                center(
                    ui.painter(),
                    r.center(),
                    "Odesílám obrázek…",
                    14.,
                    swatch().sub,
                );
                false
            }
            Attachment::Pending { files, page } => {
                let remove = attachment_tile::strip(ui, r, files.len(), page, |ui, tile, index| {
                    match &mut files[index] {
                        Selected::Image {
                            item,
                            name,
                            from_pixels,
                        } => {
                            let info = if *from_pixels {
                                "Obrázek se odešle přímo v chatu."
                            } else {
                                "Původní obrázek může obsahovat metadata."
                            };
                            let (thumb, remove) = attachment_tile::card(
                                ui,
                                tile,
                                name,
                                &files::size(item.bytes.len() as u64),
                                info,
                            );
                            item.paint_draft(ui, thumb, exposed);
                            remove
                        }
                        Selected::File {
                            path,
                            size,
                            lifetime,
                            thumb,
                            ..
                        } => thumb.file(
                            ui,
                            tile,
                            path,
                            *size,
                            lifetime,
                            "V soukromém chatu jsi jediný zdroj souboru.",
                        ),
                    }
                });
                if let Some(index) = remove {
                    files.remove(index);
                    ui.ctx().request_repaint();
                }
                files.is_empty()
            }
            Attachment::Transfer { job, files, .. } => {
                let mut row = ui.new_child(UiBuilder::new().max_rect(r));
                !job.ui(&mut row) && files.is_empty()
            }
        };
        if close {
            self.attachment = Attachment::None;
        }
    }
}
