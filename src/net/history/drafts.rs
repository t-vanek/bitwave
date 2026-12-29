//! Device-local text only. Keep drafts out of room history, exports and media.json.
use super::*;
use archive::Hash;
use std::collections::BTreeMap;
use zeroize::{Zeroize, Zeroizing};
const MAGIC: &[u8] = b"BitWave/drafts/1\0";
const LIMIT: usize = 8 * 1024 * 1024;
#[derive(Default)]
struct Drafts(BTreeMap<Hash, String>);
impl Drop for Drafts {
    fn drop(&mut self) {
        for s in self.0.values_mut() {
            s.zeroize();
        }
    }
}
fn read(path: &Path) -> Result<Drafts> {
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Drafts::default()),
        Err(e) => return Err(e.into()),
    };
    use std::io::Read;
    let mut blob = Vec::new();
    file.take((LIMIT + 65537) as u64).read_to_end(&mut blob)?;
    ensure!(blob.len() <= LIMIT + 65536);
    let bytes = Zeroizing::new(protect(&blob, false)?);
    let data = bytes
        .strip_prefix(MAGIC)
        .ok_or_else(|| anyhow::anyhow!("Neznámý formát konceptů."))?;
    let (map, tail) = postcard::take_from_bytes::<BTreeMap<Hash, String>>(data)?;
    let drafts = Drafts(map);
    ensure!(
        tail.is_empty()
            && drafts
                .0
                .values()
                .all(|v| v.chars().count() <= crate::room::CHAT_LIMIT * 8)
    );
    Ok(drafts)
}
impl History {
    pub(crate) fn load_draft(&self, key: Hash) -> Result<Option<String>> {
        let Some(p) = self.path.as_ref() else {
            return Ok(None);
        };
        Ok(read(&p.with_extension("drafts"))?.0.remove(&key))
    }
    pub(crate) fn store_draft(&self, key: Hash, text: &str) -> Result<()> {
        let Some(p) = self.path.as_ref() else {
            return Ok(());
        };
        let path = p.with_extension("drafts");
        let mut drafts = read(&path)?;
        if let Some(mut old) = drafts.0.remove(&key) {
            old.zeroize()
        } else if text.is_empty() {
            return Ok(());
        }
        if !text.is_empty() {
            ensure!(text.chars().count() <= crate::room::CHAT_LIMIT * 8);
            drafts.0.insert(key, text.to_owned());
        }
        let mut plain = Zeroizing::new(MAGIC.to_vec());
        plain.extend_from_slice(&Zeroizing::new(postcard::to_allocvec(&drafts.0)?));
        ensure!(plain.len() <= LIMIT);
        durable::atomic(&path, &protect(&plain, true)?)
    }
}
#[test]
fn encrypted_drafts_survive_reopen_and_never_cross_rooms() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("rooms.dpapi");
    let h = History::open(path.clone());
    let a = "První\n\n**pokus** 🥳";
    h.store_draft([1; 32], a)?;
    h.store_draft([2; 32], "secret")?;
    let h = History::open(path.clone());
    assert_eq!(h.load_draft([1; 32])?.as_deref(), Some(a));
    h.store_draft([1; 32], "")?;
    assert_eq!(h.load_draft([1; 32])?, None);
    assert_eq!(h.load_draft([2; 32])?.as_deref(), Some("secret"));
    let file = path.with_extension("drafts");
    let mut data = std::fs::read(&file)?;
    assert!(!data.windows(6).any(|s| s == b"secret"));
    data.truncate(8);
    std::fs::write(&file, &data)?;
    assert!(h.store_draft([2; 32], "other").is_err());
    assert_eq!(std::fs::read(&file)?, data);
    Ok(())
}
