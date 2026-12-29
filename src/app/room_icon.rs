//! Room pictures stay in the local appearance preferences. Never place
//! them in the signed user-avatar path, room invitation or shared history.
use super::*;
use crate::net::{
    archive::Hash,
    history::{History, Saved},
    identity::room_id,
};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{Arc, Weak},
};

type IconTexture = (Weak<[u8]>, TextureHandle);

#[derive(Default)]
pub(super) struct Cache {
    keys: RefCell<HashMap<Id, Option<Hash>>>,
    textures: RefCell<VecDeque<IconTexture>>,
}

impl Cache {
    pub fn draw_saved(
        &self,
        ui: &Ui,
        r: Rect,
        history: Option<&History>,
        saved: Option<&Saved>,
    ) -> bool {
        let Some((history, saved)) = history.zip(saved) else {
            return false;
        };
        let mut keys = self.keys.borrow_mut();
        if keys.len() > history.entries.len().saturating_mul(2) {
            keys.clear();
        }
        let key = *keys
            .entry(Id::new(&saved.code))
            .or_insert_with(|| room_id(&saved.code));
        self.draw(ui, r, key.and_then(|k| history.ambiences.room_image(k)))
    }

    fn draw(&self, ui: &Ui, r: Rect, image: Option<&Arc<[u8]>>) -> bool {
        let Some(image) = image else {
            return false;
        };
        if !ui.is_rect_visible(r) {
            return true;
        }
        let mut cache = self.textures.borrow_mut();
        let weak = Arc::downgrade(image);
        if let Some(i) = cache.iter().position(|(k, _)| Weak::ptr_eq(&weak, k)) {
            let item = cache.remove(i).unwrap();
            cache.push_front(item);
        } else {
            let Some(handle) = portraits::texture(ui.ctx(), image) else {
                return false;
            };
            cache.retain(|(old, _)| old.strong_count() > 0);
            cache.push_front((weak, handle));
            cache.truncate(32);
        }
        portraits::paint(ui, r.center(), r.width().min(r.height()), &cache[0].1);
        true
    }
}

impl BitWave {
    fn room_image(&self, room: Option<Hash>) -> Option<&Arc<[u8]>> {
        match room {
            Some(id) => self.find.history.as_ref()?.ambiences.room_image(id),
            None => self.find.rooms.temporary_icon.as_ref(),
        }
    }

    pub(super) fn draw_room_icon(&self, ui: &Ui, r: Rect) -> bool {
        self.media
            .room_icons
            .draw(ui, r, self.room_image(self.effects.room_key))
            || self.shared_style().is_some_and(|s| {
                self.media
                    .art
                    .draw(ui, r, &s.icon, false, self.effects.moving, 255)
            })
    }

    pub(super) fn edit_room_icon(
        &self,
        ui: &mut Ui,
        image: &mut portraits::Editor,
        detached: Option<Hash>,
    ) {
        let key = detached.or(self.effects.room_key);
        let current = self.room_image(key);
        let hint = if key.is_some() {
            "Po uložení se změní v záhlaví i v seznamu místností."
        } else {
            "Změna v záhlaví platí jen do opuštění místnosti."
        };
        image.picker(
            ui,
            "Obrázek místnosti · Jen pro tebe",
            hint,
            current.is_some(),
            |ui, at, removed| {
                let tile = Rect::from_center_size(at, vec2(60., 60.));
                if removed || !self.media.room_icons.draw(ui, tile, current) {
                    ui.painter()
                        .rect_filled(tile, radius(16), swatch().selected);
                    icon(ui.painter(), at, Icon::Chat, swatch().accent);
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detached_room_image_does_not_change_active_room_or_avatar() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("rooms.dpapi");
        let (active, detached) = ([1; 32], [2; 32]);
        let mut app = BitWave::default();
        app.find.history = Some(History::open(path.clone()));
        app.effects.room_key = Some(active);
        app.preferences.editor.detached = Some((detached, "Klub".into()));
        app.prepare_personal();
        let pixels = crate::picture::avatar(&crate::picture::fixture(false))?;
        app.preferences.editor.image.change = Some(pixels.clone());
        app.commit_personal()?;
        app.find.history = Some(History::open(path));
        assert_eq!(
            app.room_image(Some(detached)).map(|image| image.as_ref()),
            Some(pixels.as_slice())
        );
        assert!(app.room_image(Some(active)).is_none());
        assert!(app.find.rooms.portrait.change.is_none());
        assert!(app.session.is_none());
        Ok(())
    }

    #[test]
    fn temporary_room_image_requires_save_and_reuses_texture() -> anyhow::Result<()> {
        let ctx = Context::default();
        let mut app = BitWave::default();
        app.find.ephemeral = true;
        let pixels = vec![40; crate::picture::AVATAR_BYTES];
        app.preferences.editor.image.change = Some(pixels.clone());
        app.prepare_personal();
        assert!(app.preferences.editor.image.change.is_none());
        assert!(app.room_image(None).is_none());
        app.preferences.editor.image.change = Some(pixels);
        app.commit_personal()?;
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let r = rect(24., 24., 32., 32.);
                assert!(app.draw_room_icon(ui, r));
                assert!(app.draw_room_icon(ui, r));
                assert_eq!(app.media.room_icons.textures.borrow().len(), 1);
            });
        });
        app.preferences.editor.image.change = Some(Vec::new());
        app.commit_personal()?;
        assert!(app.room_image(None).is_none());
        assert!(app.find.history.is_none());
        Ok(())
    }
}
