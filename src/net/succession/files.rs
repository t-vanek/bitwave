//! Offline kit files are encrypted with independent salts. Only public
//! certificates and requests for signatures may travel without encryption.
use super::*;
use ring::aead;
use std::io::Write;
const SECRET: &[u8] = b"BitWave/recovery-key/1\0";
const STATE: &[u8] = b"BitWave/recovery-snapshot/1\0";
const LIMIT: u64 = 5 * 1024 * 1024;
pub(in crate::net) fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    ensure!(bytes.len() <= LIMIT as usize);
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context("Chybí složka.")?)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(path)
        .context("Zvol nový soubor. Původní zálohy se nepřepisují.")?;
    Ok(())
}
pub(in crate::net) fn read(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut raw = Vec::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut raw)?;
    ensure!(raw.len() <= LIMIT as usize, "Soubor je příliš velký.");
    Ok(raw)
}
pub(in crate::net) fn encrypt(kind: &[u8], plain: &[u8], pass: &str) -> Result<Vec<u8>> {
    let salt = rand::random::<[u8; 16]>();
    let nonce = rand::random::<[u8; 12]>();
    let cipher = identity::key(pass, &[kind, &salt].concat())?;
    let header = [kind, &salt, &nonce].concat();
    let mut data = Zeroizing::new(plain.to_vec());
    cipher
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(&header),
            &mut *data,
        )
        .map_err(|_| anyhow::anyhow!("Šifrování se nezdařilo."))?;
    Ok([&header[..], &data[..]].concat())
}
pub(in crate::net) fn decrypt(kind: &[u8], path: &Path, pass: &str) -> Result<Zeroizing<Vec<u8>>> {
    let mut data = Zeroizing::new(read(path)?);
    let n = kind.len();
    ensure!(
        data.starts_with(kind) && data.len() >= n + 44,
        "Nesprávný typ souboru."
    );
    let (header, bytes) = data.split_at_mut(n + 28);
    let cipher = identity::key(pass, &header[..n + 16])?;
    let plain = cipher
        .open_in_place(
            aead::Nonce::assume_unique_for_key(header[n + 16..].try_into()?),
            aead::Aad::from(&*header),
            bytes,
        )
        .map_err(|_| anyhow::anyhow!("Nesprávné heslo nebo poškozený soubor."))?;
    Ok(Zeroizing::new(plain.to_vec()))
}
pub(super) fn write_key(path: &Path, pass: &str, room: Hash, seed: &Hash) -> Result<()> {
    let mut plain = Zeroizing::new(room.to_vec());
    plain.extend(seed);
    write(path, &encrypt(SECRET, &plain, pass)?)?;
    ensure!(*key(path, pass, room)? == *seed);
    Ok(())
}
pub(super) fn key(path: &Path, pass: &str, room: Hash) -> Result<Zeroizing<Hash>> {
    let plain = decrypt(SECRET, path, pass)?;
    ensure!(plain.len() == 64 && plain[..32] == room, "Jiná místnost.");
    Ok(Zeroizing::new(plain[32..].try_into()?))
}
pub(super) fn write_state(path: &Path, pass: &str, bytes: &[u8]) -> Result<()> {
    write(path, &encrypt(STATE, bytes, pass)?)
}
pub(super) fn read_state(path: &Path, pass: &str) -> Result<Snapshot> {
    let bytes = decrypt(STATE, path, pass)?;
    Ok(postcard::from_bytes(&bytes)?)
}
