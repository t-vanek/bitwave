//! BUE2. The same parser and trust decisions run in the chat client and launcher.
use anyhow::{Context, Result, ensure};
use semver::Version;
#[path = "bue_guard.rs"]
pub mod guard;
#[path = "bue_policy.rs"]
pub mod policy;
#[path = "dpapi.rs"]
pub(crate) mod protection;
use policy::*;

pub const LIMIT: usize = 160 * 1024 * 1024;
pub const RESTART: i32 = 67;
pub const NEXT: &str = "next.bwupdate";
pub const STATE: &str = "current.json";
pub const PROFILE: u32 = 1;
pub struct Release<'a> {
    pub version: Version,
    pub package: &'a [u8],
}
pub struct Verified<'a> {
    pub release: Release<'a>,
    pub chain: Chain,
    pub digest: String,
}
pub fn stable(s: &str) -> Result<Version> {
    let v = Version::parse(s)?;
    ensure!(
        v.build.is_empty() && v.pre.is_empty() && v.to_string() == s,
        "Neplatná stabilní verze."
    );
    Ok(v)
}
pub fn anchor() -> &'static Keys {
    static INITIAL: std::sync::LazyLock<Keys> = std::sync::LazyLock::new(|| {
        serde_json::from_slice(include_bytes!("bue_roots.json")).expect("BUE root keys")
    });
    &INITIAL
}
pub fn verify(data: &[u8]) -> Result<Verified<'_>> {
    verify_with(data, anchor())
}
fn verify_with<'a>(data: &'a [u8], root: &Keys) -> Result<Verified<'a>> {
    ensure!(
        (12 + SIG + 4..=LIMIT).contains(&data.len()) && data.starts_with(MAGIC),
        "Vyžadována aktualizace BitWave se dvěma podpisy (BUE2)."
    );
    let n = u32::from_le_bytes(data[8..12].try_into()?) as usize;
    ensure!(
        n <= MAX_POLICY && n + 12 + SIG + 4 <= data.len(),
        "Poškozená délka hlavičky."
    );
    let (header, tail) = data[12..].split_at(n);
    let (sig, package) = tail.split_at(SIG);
    let meta: Header = serde_json::from_slice(header)?;
    ensure!(
        meta.format == "BitWave/2" && meta.platform == "win-x64" && meta.profile == PROFILE,
        "Nekompatibilní verze nebo platforma."
    );
    let version = stable(&meta.version)?;
    meta.chain.validate(root)?;
    let publisher = meta
        .chain
        .head()
        .publisher
        .as_ref()
        .context("Klíč vydavatele byl odvolán.")?;
    publisher.verify(&message(header), sig)?;
    ensure!(
        package.starts_with(b"PK\x03\x04") && hash(package) == meta.payload_sha384,
        "Nesouhlasí obsah podepsané aktualizace."
    );
    Ok(Verified {
        release: Release { version, package },
        chain: meta.chain,
        digest: meta.payload_sha384,
    })
}
#[cfg(test)]
#[path = "bue_tests.rs"]
mod tests;
