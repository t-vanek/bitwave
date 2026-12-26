//! Both identity signatures cover the same framed bytes, including both keys.
//! Device signatures remain an additional Ed25519 proof of the room device.
use super::*;
use archive::{Hash, digest};
use aws_lc_rs::signature::{
    KeyPair, ML_DSA_65, ML_DSA_65_SIGNING, PqdsaKeyPair, UnparsedPublicKey,
};
use iroh::{EndpointId, SecretKey, Signature};
use std::sync::{LazyLock, Mutex};

pub(super) const PK: usize = 1952;
pub(super) const ML: usize = 3309;
const KEY_TAG: &[u8] = b"\0BitWave/ML-DSA-65/key/1\0";
const PK_AT: usize = 64 + KEY_TAG.len() + 32;
pub(super) const PUBLIC_END: usize = PK_AT + PK;
pub(super) const LEN: usize = PUBLIC_END + ML;
const DOMAIN: &[u8] = b"BitWave/Ed25519+ML-DSA-65/v1\0";

#[derive(Clone)]
pub(super) struct Signer {
    ed: SecretKey,
    pq: Arc<PqdsaKeyPair>,
}
fn framed(id: &EndpointId, pk: &[u8], data: &[u8]) -> Vec<u8> {
    [DOMAIN, id.as_bytes(), pk, data].concat()
}
impl Signer {
    pub fn from_seeds(root: &Hash, seed: &Hash) -> Result<Self> {
        let pq = PqdsaKeyPair::from_seed(&ML_DSA_65_SIGNING, seed)
            .map_err(|_| anyhow::anyhow!("Chyba klíče ML-DSA-65."))?;
        let signer = Self {
            ed: SecretKey::from_bytes(root),
            pq: Arc::new(pq),
        };
        ensure!(signer.key().len() == PK);
        Ok(signer)
    }
    pub fn fresh() -> Self {
        Self::from_seeds(&rand::random(), &rand::random()).expect("ML-DSA-65")
    }
    pub fn public(&self) -> EndpointId {
        self.ed.public()
    }
    fn key(&self) -> &[u8] {
        self.pq.public_key().as_ref()
    }
    pub fn fingerprint(&self) -> Hash {
        digest(&framed(&self.public(), self.key(), &[]))
    }
    pub fn sign(&self, data: &[u8]) -> Result<Vec<u8>> {
        let body = framed(&self.public(), self.key(), data);
        let mut out = Vec::with_capacity(LEN);
        out.extend(self.ed.sign(&body).to_bytes());
        out.extend(KEY_TAG);
        out.extend(self.public().as_bytes());
        out.extend(self.key());
        out.resize(LEN, 0);
        let n = self
            .pq
            .sign(&body, &mut out[PUBLIC_END..])
            .map_err(|_| anyhow::anyhow!("Podpis ML-DSA-65 selhal."))?;
        ensure!(n == ML);
        Ok(out)
    }
    pub fn check_existing(&self) -> Result<()> {
        let id = self.public();
        if let Some(fp) = fingerprint(id.as_bytes()) {
            ensure!(
                self.fingerprint() == fp,
                "Odlišný klíč ML-DSA-65. Použij novou zálohu identity."
            );
        } else if !cfg!(test) && key_path(id.as_bytes())?.try_exists()? {
            self.remember()?;
        }
        Ok(())
    }
    pub fn remember(&self) -> Result<()> {
        pin(&self.public(), self.key())
    }
}

// One durable, immutable public-key binding per Ed25519 identity across rooms.
// Only an authenticated binding can establish first use. Never replace a pin.
struct Pin {
    fingerprint: Hash,
    pk: Arc<[u8]>,
}
static PINS: LazyLock<Mutex<BTreeMap<Hash, Pin>>> = LazyLock::new(Default::default);
pub(super) fn fingerprint(ed: &Hash) -> Option<Hash> {
    PINS.lock().ok()?.get(ed).map(|p| p.fingerprint)
}
#[cfg(test)]
thread_local! {static TEST_DIR:std::cell::RefCell<Option<tempfile::TempDir>>=const{std::cell::RefCell::new(None)};}
fn key_path(ed: &Hash) -> Result<std::path::PathBuf> {
    #[cfg(test)]
    if let Some(dir) = TEST_DIR.with(|d| d.borrow().as_ref().map(|t| t.path().to_owned())) {
        return Ok(dir.join(format!("{}.dpapi", B64.encode(ed))));
    }
    Ok(identity::location()?
        .with_file_name("identity-keys")
        .join(format!("{}.dpapi", B64.encode(ed))))
}
fn pin(id: &EndpointId, pk: &[u8]) -> Result<()> {
    let ed = *id.as_bytes();
    let fp = digest(&framed(id, pk, &[]));
    let mut pins = PINS
        .lock()
        .map_err(|_| anyhow::anyhow!("Chyba ověření identity."))?;
    if let Some(old) = pins.get(&ed) {
        ensure!(
            old.fingerprint == fp,
            "Změna klíče ML-DSA-65 byla odmítnuta."
        );
        return Ok(());
    }
    #[cfg(test)]
    let disk = TEST_DIR.with(|d| d.borrow().is_some());
    #[cfg(not(test))]
    let disk = true;
    if disk {
        let path = key_path(&ed)?;
        let dir = path.parent().context("Chybí složka.")?;
        if !path.try_exists()? {
            std::fs::create_dir_all(dir)?;
            let mut file = tempfile::NamedTempFile::new_in(dir)?;
            use std::io::Write;
            file.write_all(&history::protect(&[ed.as_slice(), pk].concat(), true)?)?;
            file.as_file().sync_all()?;
            let tmp = file.into_temp_path();
            if let Err(e) = durable::publish(&tmp, &path, false)
                && !path.try_exists()?
            {
                return Err(e);
            }
        }
        ensure!(path.metadata()?.len() < 8192);
        let bytes = history::protect(&std::fs::read(path)?, false)?;
        ensure!(
            bytes == [ed.as_slice(), pk].concat(),
            "Neshoda uložené dvojice veřejných klíčů."
        );
    }
    pins.insert(
        ed,
        Pin {
            fingerprint: fp,
            pk: Arc::from(pk),
        },
    );
    Ok(())
}
// Cache exact verified transcripts only. This lets the ordered per-peer
// worker preverify bulk signatures without touching the profile or its pins.
// Admission always checks the current key binding and graph dependencies.
static VERIFIED: LazyLock<Mutex<std::collections::BTreeSet<Hash>>> =
    LazyLock::new(Default::default);
// The original Ed25519 signature covers the same framed body as a live
// hybrid node. The group certificate authenticates the ML key and node ID.
pub(super) fn check_member_ed(id: EndpointId, data: &[u8], prefix: &[u8]) -> Result<()> {
    ensure!(
        prefix.len() == PUBLIC_END
            && prefix[64..].starts_with(KEY_TAG)
            && &prefix[PK_AT - 32..PK_AT] == id.as_bytes()
    );
    id.verify(
        &framed(&id, &prefix[PK_AT..], data),
        &Signature::from_bytes(prefix[..64].try_into()?),
    )?;
    Ok(())
}
pub(super) fn verify_binding(
    id: EndpointId,
    data: &[u8],
    signature: &[u8],
    expected: Hash,
) -> Result<()> {
    verify_pair(id, data, signature)?;
    ensure!(
        digest(&framed(&id, &signature[PK_AT..PUBLIC_END], &[])) == expected,
        "Neznámý hybridní klíč vlastníka."
    );
    Ok(())
}
pub(super) fn verify_pair(id: EndpointId, data: &[u8], signature: &[u8]) -> Result<()> {
    ensure!(signature.len() == LEN, "Chybí hybridní podpis.");
    ensure!(signature[64..].starts_with(KEY_TAG) && &signature[PK_AT - 32..PK_AT] == id.as_bytes());
    let pk = &signature[PK_AT..PUBLIC_END];
    let body = framed(&id, pk, data);
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    hash.update(signature);
    hash.update(&body);
    let exact: Hash = hash.finish().as_ref().try_into()?;
    if VERIFIED.lock().is_ok_and(|set| set.contains(&exact)) {
        return Ok(());
    }
    id.verify(&body, &Signature::from_bytes(signature[..64].try_into()?))?;
    UnparsedPublicKey::new(&ML_DSA_65, pk)
        .verify(&body, &signature[PUBLIC_END..])
        .map_err(|_| anyhow::anyhow!("Neplatný podpis ML-DSA-65."))?;
    if let Ok(mut set) = VERIFIED.lock() {
        if set.len() >= 2048 {
            set.clear();
        }
        set.insert(exact);
    }
    Ok(())
}
pub(super) fn verify(id: EndpointId, data: &[u8], signature: &[u8]) -> Result<()> {
    verify_pair(id, data, signature)?;
    pin(&id, &signature[PK_AT..PUBLIC_END])
}
pub(super) fn stored(id: EndpointId, data: &[u8], sig: &[u8]) -> Result<()> {
    if sig.len() == 64 {
        id.verify(data, &Signature::from_bytes(sig.try_into()?))?;
        return Ok(());
    }
    verify(id, data, sig)
}

// Local DPAPI objects only. Wire objects and portable backups stay self-contained.
// Strip exact, already pinned keys, NEVER signatures. Offsets refer to the
// shortened byte string. Restore before verifying logical hashes/signatures.
const PACKED: &[u8] = b"BitWave/interned/1\0";
fn cached(ed: &Hash) -> Option<Arc<[u8]>> {
    PINS.lock().ok()?.get(ed).map(|p| p.pk.clone())
}
fn lookup(ed: &Hash) -> Result<Arc<[u8]>> {
    if let Some(pk) = cached(ed) {
        return Ok(pk);
    }
    let path = key_path(ed)?;
    ensure!(path.metadata()?.len() < 8192);
    let bytes = history::protect(&std::fs::read(path)?, false)?;
    ensure!(bytes.len() == 32 + PK && &bytes[..32] == ed);
    pin(&EndpointId::from_bytes(ed)?, &bytes[32..])?;
    cached(ed).context("Chybí ověřený klíč.")
}
pub(super) fn pack(data: &[u8]) -> Result<Vec<u8>> {
    let mut offsets = Vec::<u32>::new();
    let mut out = vec![];
    let mut last = 0;
    for (i, _) in data
        .windows(KEY_TAG.len())
        .enumerate()
        .filter(|(_, part)| *part == KEY_TAG)
    {
        let start = i + KEY_TAG.len();
        let end = start + 32;
        if i < last || data.len() < end + PK {
            continue;
        }
        let ed: Hash = data[start..end].try_into()?;
        if cached(&ed).is_some_and(|pk| pk.as_ref() == &data[end..end + PK]) {
            out.extend_from_slice(&data[last..end]);
            offsets.push(u32::try_from(out.len())?);
            last = end + PK;
        }
    }
    if offsets.is_empty() {
        return Ok(data.to_vec());
    }
    out.extend_from_slice(&data[last..]);
    let mut bytes = PACKED.to_vec();
    bytes.extend(postcard::to_allocvec(&offsets)?);
    bytes.extend(out);
    Ok(bytes)
}
pub(super) fn unpack(data: Vec<u8>, limit: usize) -> Result<Vec<u8>> {
    let Some(rest) = data.strip_prefix(PACKED) else {
        return Ok(data);
    };
    let (offsets, tail) = postcard::take_from_bytes::<Vec<u32>>(rest)?;
    let len = tail
        .len()
        .checked_add(offsets.len().saturating_mul(PK))
        .context("Chyba velikosti.")?;
    ensure!(!offsets.is_empty() && len <= limit);
    let mut out = Vec::with_capacity(len);
    let mut last = 0;
    for offset in offsets {
        let i = offset as usize;
        ensure!(
            i >= last + KEY_TAG.len() + 32
                && i <= tail.len()
                && tail[last..i - 32].ends_with(KEY_TAG)
        );
        out.extend_from_slice(&tail[last..i]);
        out.extend_from_slice(&lookup(tail[i - 32..i].try_into()?)?);
        last = i;
    }
    out.extend_from_slice(&tail[last..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dpapi_pin_survives_cold_reads_and_fails_closed() -> Result<()> {
        TEST_DIR.with(|d| d.replace(Some(tempfile::tempdir().unwrap())));
        let key = Signer::fresh();
        let ed = *key.public().as_bytes();
        let sig = key.sign(b"cold")?;
        verify(key.public(), b"cold", &sig)?;
        let packed = pack(&sig)?;
        assert!(packed.len() < sig.len());
        PINS.lock().unwrap().remove(&ed);
        assert_eq!(unpack(packed.clone(), LEN)?, sig);
        assert_eq!(fingerprint(&ed), Some(key.fingerprint()));
        PINS.lock().unwrap().remove(&ed);
        std::fs::write(key_path(&ed)?, b"torn")?;
        assert!(unpack(packed, LEN).is_err());
        assert!(verify(key.public(), b"cold", &sig).is_err());
        TEST_DIR.with(|d| d.take());
        Ok(())
    }
    #[test]
    fn both_required_and_substitution_is_rejected() -> Result<()> {
        let root = rand::random();
        let k = Signer::from_seeds(&root, &rand::random())?;
        let id = k.public();
        let data = b"BitWave/test";
        let sig = k.sign(data)?;
        verify(id, data, &sig)?;
        assert_eq!(fingerprint(id.as_bytes()), Some(k.fingerprint()));
        let repeated = sig.repeat(5);
        let packed = pack(&repeated)?;
        assert!(packed.len() < repeated.len() - 4 * PK);
        assert!(unpack(packed.clone(), repeated.len() - 1).is_err());
        assert_eq!(unpack(packed, repeated.len())?, repeated);
        for index in [0, 64, LEN - 1] {
            let mut bad = sig.clone();
            bad[index] ^= 1;
            assert!(verify(id, data, &bad).is_err());
        }
        assert!(verify(id, b"other", &sig).is_err());
        assert!(verify(id, data, &sig[..64]).is_err());
        let other = Signer::from_seeds(&root, &rand::random())?;
        assert!(verify(id, data, &other.sign(data)?).is_err());
        assert!(verify(id, data, &k.ed.sign(data).to_bytes()).is_err());
        Ok(())
    }
}
