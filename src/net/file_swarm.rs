//! Only answer requests for an individual signed offer. Never broadcast file lists.
use super::*;
use crate::files::partial::Shared;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Default, Clone)]
pub(in crate::net::mesh) struct Swarm(Arc<Mutex<State>>);
#[derive(Default)]
struct State {
    revision: u64,
    live: HashMap<Hash, Arc<Live>>,
}
pub(super) struct Live {
    meta: Meta,
    hashes: Arc<[Hash]>,
    reader: Shared,
}
pub(super) struct Registration {
    swarm: Swarm,
    id: Hash,
    live: Arc<Live>,
}
impl Drop for Registration {
    fn drop(&mut self) {
        let mut state = self.swarm.0.lock().unwrap();
        if state
            .live
            .get(&self.id)
            .is_some_and(|s| Arc::ptr_eq(s, &self.live))
        {
            state.live.remove(&self.id);
            state.revision = state.revision.wrapping_add(1);
        }
    }
}
impl Swarm {
    pub(super) fn register(
        &self,
        id: Hash,
        meta: &Meta,
        hashes: Arc<[Hash]>,
        reader: Shared,
    ) -> Registration {
        let live = Arc::new(Live {
            meta: meta.clone(),
            hashes,
            reader,
        });
        let mut state = self.0.lock().unwrap();
        state.live.insert(id, live.clone());
        state.revision = state.revision.wrapping_add(1);
        Registration {
            swarm: self.clone(),
            id,
            live,
        }
    }
    pub(super) fn get(&self, id: &Hash) -> (u64, Option<Arc<Live>>) {
        let state = self.0.lock().unwrap();
        (state.revision, state.live.get(id).cloned())
    }
}
impl Live {
    pub(super) fn available(&self, meta: &Meta) -> u32 {
        if &self.meta == meta && !meta.original_only() && !meta.expired() {
            self.reader.available()
        } else {
            0
        }
    }

    pub(super) fn answer(&self, meta: &Meta, index: u32) -> Result<Vec<u8>> {
        ensure!(self.available(meta) > 0);
        match index {
            LIST => Ok(self.hashes.as_flattened().to_vec()),
            i => self
                .reader
                .read(i, *self.hashes.get(i as usize).context(OFFLINE)?),
        }
    }
}
