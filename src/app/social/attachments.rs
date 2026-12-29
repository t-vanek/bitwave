//! Each attachment belongs to the same pair as the draft and the private session.
use super::*;
use crate::files::{self, Job, Lifetime};
use crate::net::archive::{Change, Hash, Post};
use std::{collections::VecDeque, path::PathBuf};

pub(super) struct DraftFile {
    path: PathBuf,
    name: String,
    size: u64,
    pub(super) lifetime: Lifetime,
    thumb: attachment_tile::Thumbnail,
}

#[derive(Default)]
pub(super) enum Attachment {
    #[default]
    None,
    Pending {
        files: VecDeque<DraftFile>,
        page: usize,
    },
    Transfer {
        job: Job,
        caption: String,
        files: VecDeque<DraftFile>,
    },
}

impl Attachment {
    pub(super) fn height(&self) -> f32 {
        match self {
            Self::None => 0.,
            Self::Pending { .. } => 84.,
            Self::Transfer { .. } => 50.,
        }
    }

    pub(super) fn count(&self) -> usize {
        match self {
            Self::Pending { files, .. } => files.len(),
            _ => 0,
        }
    }

    pub(super) fn available(&self) -> bool {
        match self {
            Self::Transfer { files, .. } => files.is_empty(),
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

    pub(super) fn stage_files(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() || !self.attachment.available() {
            return;
        }
        if paths.len() + self.attachment.count() > files::MAX_ATTACHMENTS {
            self.problem = format!(
                "Najednou lze přiložit nejvýše {} položek.",
                files::MAX_ATTACHMENTS
            );
            return;
        }
        let mut batch = VecDeque::new();
        for path in paths {
            let (name, size) = match files::inspect(&path) {
                Ok(info) => info,
                Err(error) => {
                    self.problem = error.to_string();
                    return;
                }
            };
            batch.push_back(DraftFile {
                path,
                name,
                size,
                lifetime: Lifetime::default(),
                thumb: Default::default(),
            });
        }
        if let Attachment::Pending { files, page } = &mut self.attachment {
            *page = files.len();
            files.append(&mut batch);
        } else {
            self.attachment = Attachment::Pending {
                files: batch,
                page: 0,
            };
        }
        self.problem.clear();
    }

    pub(super) fn confirm_file(&mut self) {
        if !matches!(self.attachment, Attachment::Pending { .. }) {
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
        let current = files::inspect(&file.path);
        let invalid = match current {
            Ok((n, size)) if n == file.name && size == file.size => None,
            Ok(_) => Some("Soubor se změnil. Vyber ho prosím znovu.".to_owned()),
            Err(error) => Some(error.to_string()),
        };
        if let Some(error) = invalid {
            self.problem = format!("{} · {error}", file.name);
            files.pop_front();
        } else {
            match Job::upload_with(
                &self.session,
                file.path.clone(),
                caption.clone(),
                None,
                file.lifetime,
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
        if !files.is_empty() {
            self.attachment = Attachment::Pending { files, page };
        }
        if self.draft.is_empty() {
            self.draft = caption;
        }
    }

    pub(super) fn poll_attachment(&mut self, ctx: &Context) {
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

    pub(super) fn attachment_row(&mut self, ui: &mut Ui, r: Rect) {
        let close = match &mut self.attachment {
            Attachment::None => return,
            Attachment::Pending { files, page } => {
                let remove = attachment_tile::strip(ui, r, files.len(), page, |ui, tile, index| {
                    let file = &mut files[index];
                    file.thumb.file(
                        ui,
                        tile,
                        &file.path,
                        file.size,
                        &mut file.lifetime,
                        "V soukromém chatu jsi jediný zdroj souboru.",
                    )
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
