//! Each file gets a fresh salt and nonce. The authenticated context separates
//! data, recovery, online key wrapping and the commit record.
use super::*;
use ring::{aead, hkdf};
use zeroize::Zeroize;

pub(super) const PREFIX: &[u8; 8] = b"BWVLT01\0";
const HEADER: usize = 8 + 16 + 12;
pub(super) const OVERHEAD: usize = envelope::OVERHEAD;
const _: () = assert!(OVERHEAD == HEADER + 16);
pub(super) const DATA: &[u8] = b"BitWave/local-data/1";
pub(super) const DEVICE: &[u8] = b"BitWave/local-device/1";
pub(super) const RESCUE: &[u8] = b"BitWave/local-recovery/1";
pub(super) const COMMIT: &[u8] = b"BitWave/local-header/1";

fn cipher(key: &[u8; 32], purpose: &[u8], salt: &[u8]) -> Result<aead::LessSafeKey> {
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(key);
    let info = [purpose];
    let material = prk
        .expand(&info, &aead::AES_256_GCM)
        .map_err(|_| anyhow!("Nelze připravit klíč."))?;
    Ok(aead::LessSafeKey::new(aead::UnboundKey::from(material)))
}

pub(super) fn combine(id: &[u8; 16], tpm: &[u8; 32], hello: &[u8; 32]) -> Result<Key> {
    let mut both = Zeroizing::new([0u8; 64]);
    both[..32].copy_from_slice(tpm);
    both[32..].copy_from_slice(hello);
    let mut output = Key::default();
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, id).extract(&both[..]);
    prk.expand(&[b"BitWave/TPM+Hello/1"], &aead::AES_256_GCM)
        .and_then(|okm| okm.fill(&mut output[..]))
        .map_err(|_| anyhow!("Nelze spojit klíče zařízení."))?;
    Ok(output)
}

pub(super) fn seal(key: &[u8; 32], purpose: &[u8], aad: &[u8], input: &[u8]) -> Result<Vec<u8>> {
    let salt = rand::random::<[u8; 16]>();
    let nonce = rand::random::<[u8; 12]>();
    let mut data = Vec::with_capacity(input.len() + OVERHEAD);
    data.extend_from_slice(PREFIX);
    data.extend_from_slice(&salt);
    data.extend_from_slice(&nonce);
    data.extend_from_slice(input);
    let tag = cipher(key, purpose, &salt)?
        .seal_in_place_separate_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(aad),
            &mut data[HEADER..],
        )
        .map_err(|_| anyhow!("Šifrování se nezdařilo."))?;
    data.extend_from_slice(tag.as_ref());
    Ok(data)
}

pub(super) fn open(
    key: &[u8; 32],
    purpose: &[u8],
    aad: &[u8],
    bytes: &[u8],
) -> Result<Zeroizing<Vec<u8>>> {
    ensure!(
        bytes.len() >= OVERHEAD && bytes.starts_with(PREFIX),
        "Chybí šifrovaná data BitWave."
    );
    let mut data = Zeroizing::new(bytes[HEADER..].to_vec());
    let len = cipher(key, purpose, &bytes[8..24])?
        .open_in_place(
            aead::Nonce::try_assume_unique_for_key(&bytes[24..HEADER])
                .map_err(|_| anyhow!("Neplatná hlavička."))?,
            aead::Aad::from(aad),
            &mut data,
        )
        .map_err(|_| anyhow!("Ověření šifrovaných dat selhalo."))?
        .len();
    data[len..].zeroize();
    data.truncate(len);
    Ok(data)
}

pub(super) fn open_key(
    key: &[u8; 32],
    purpose: &[u8],
    id: &[u8; 16],
    sealed: &[u8],
) -> Result<Key> {
    let bytes = open(key, purpose, id, sealed)?;
    ensure!(bytes.len() == 32);
    let mut result = Key::default();
    result.copy_from_slice(&bytes);
    Ok(result)
}
