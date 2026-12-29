//! The app and setup read the same versioned, DPAPI-protected vault header.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

pub(super) const FORMAT: &[u8] = b"BitWave/vault/1\0";
pub(super) const OVERHEAD: usize = 8 + 16 + 12 + 16;

#[derive(Serialize, Deserialize)]
pub(super) struct Header {
    pub(super) id: [u8; 16],
    pub(super) tpm: Vec<u8>,
    pub(super) hello: Vec<u8>,
    pub(super) device: Vec<u8>,
    pub(super) recovery: Vec<u8>,
    pub(super) pending: bool,
    pub(super) auth: Vec<u8>,
}

pub(super) fn decode(bytes: &[u8]) -> Result<Header> {
    let bytes = bytes
        .strip_prefix(FORMAT)
        .context("Neznámá verze ochrany dat.")?;
    let (h, rest) = postcard::take_from_bytes::<Header>(bytes)?;
    ensure!(
        rest.is_empty()
            && h.tpm.len() == 256
            && h.hello.len() == 256
            && h.device.len() == 32 + OVERHEAD
            && h.recovery.len() == 32 + OVERHEAD
            && h.auth.len() == OVERHEAD,
        "Poškozené nastavení šifrování."
    );
    Ok(h)
}
