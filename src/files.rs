//! Signed file offers. Bytes are requested separately on low-priority streams.
mod downloads;
pub(crate) use downloads::Downloads;
use store::queue_store;
mod job;
mod validity;
pub use validity::{Lifetime, Validity};
pub mod partial;
pub mod store;
use anyhow::{Context, Result, ensure};
pub use job::Job;
pub(crate) use job::{Request, Work};
use ring::digest::{self, SHA256};
use serde::{Deserialize, Serialize};
use std::{
    os::windows::{ffi::OsStringExt, fs::MetadataExt},
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

// This controls only further distribution of files received from other members.
static SHARING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
pub fn sharing() -> bool {
    SHARING.load(std::sync::atomic::Ordering::Acquire)
}
pub fn set_sharing(on: bool) {
    SHARING.store(on, std::sync::atomic::Ordering::Release);
}

pub const CHUNK: usize = 1024 * 1024;
// Keep both the protected manifest and each in-flight download bounded.
// The block size is derived from the signed size, so existing offers retain
// exactly their original block offsets and checksums.
pub const WINDOW_BYTES: usize = 8 * CHUNK;
fn block_size(size: u64) -> usize {
    let chunks = size.div_ceil(CHUNK as u64);
    chunks.div_ceil(store::MAX_HASHES as u64).max(1) as usize * CHUNK
}
fn validate_size(size: u64) -> Result<()> {
    ensure!(
        block_size(size) <= WINDOW_BYTES,
        "Seznam bloků souboru se nevejde do chráněného úložiště."
    );
    Ok(())
}
type Hash = [u8; 32];

pub(crate) struct Probe {
    pub id: Hash,
    pub stamp: u64,
    pub token: Hash,
    pub reply: std::sync::mpsc::Sender<Result<Sources, String>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Sources {
    pub full: usize,
    pub partial: usize,
    // The local provider, when eligible, is already included in the counts.
    pub local: bool,
    pub unanswered: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meta {
    pub validity: Validity,
    pub name: String,
    pub size: u64,
    pub hash: Hash,
    pub token: Hash,
    pub root: Hash,
}
impl Meta {
    pub fn block_size(&self) -> usize {
        block_size(self.size)
    }
    pub fn blocks(&self) -> u32 {
        self.size.div_ceil(self.block_size() as u64).max(1) as u32
    }
    pub fn chunk_len(&self, index: u32) -> Option<usize> {
        if self.block_size() > WINDOW_BYTES || index >= self.blocks() {
            return None;
        }
        let block = self.block_size() as u64;
        Some((self.size - u64::from(index) * block).min(block) as usize)
    }
}
pub fn root(hashes: &[Hash]) -> Hash {
    let mut digest = digest::Context::new(&SHA256);
    digest.update(b"BitWave/file-list/1\0");
    digest.update(hashes.as_flattened());
    digest.finish().as_ref().try_into().unwrap()
}

pub fn validate_name(name: &str) -> Result<()> {
    let base = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    ensure!(!name.is_empty() && name.trim()==name && !name.ends_with('.')
        && name.encode_utf16().count()<=255
        && !name.chars().any(|c| c.is_control() || "<>:\"/\\|?*".contains(c) ||
            matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'))
        && !matches!(base.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CLOCK$"|"CONIN$"|"CONOUT$")
        && !base.strip_prefix("COM").or_else(||base.strip_prefix("LPT"))
            .is_some_and(|s|s.chars().count()==1 && "0123456789¹²³".contains(s)),
        "Neplatný název souboru.");
    Ok(())
}
pub fn inspect(path: &Path) -> Result<(String, u64)> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .context("Neplatný název souboru.")?;
    validate_name(name)?;
    let info = path.symlink_metadata().context("Soubor nelze otevřít.")?;
    ensure!(
        path.is_absolute()
            && info.is_file()
            && info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "Vyber běžný soubor bez odkazu."
    );
    validate_size(info.len())?;
    Ok((name.into(), info.len()))
}
pub fn size(bytes: u64) -> String {
    for (unit, scale) in [
        ("TiB", 1 << 40),
        ("GiB", 1 << 30),
        ("MiB", 1 << 20),
        ("KiB", 1024),
    ] {
        if bytes >= scale {
            return format!("{:.1} {unit}", bytes as f64 / scale as f64).replace('.', ",");
        }
    }
    format!("{bytes} B")
}
pub const MAX_ATTACHMENTS: usize = 16;
unsafe extern "C" {
    fn bw_chat_file(mode: i32, name: *const u16, out: *mut u16, capacity: i32) -> i32;
}

// Explorer returns either a single absolute path or a directory followed by leaf names.
fn selected_paths(buffer: &[u16]) -> Result<Vec<PathBuf>> {
    let end = buffer
        .windows(2)
        .position(|w| w == [0, 0])
        .context("Neúplný výběr souborů.")?;
    let mut parts = buffer[..end]
        .split(|c| *c == 0)
        .map(|p| PathBuf::from(std::ffi::OsString::from_wide(p)));
    let base = parts.next().context("Chybí cesta k souboru.")?;
    ensure!(base.is_absolute(), "Neplatná cesta k souboru.");
    let mut paths = Vec::new();
    for file in parts {
        ensure!(
            paths.len() < MAX_ATTACHMENTS,
            "Vyber nejvýše {MAX_ATTACHMENTS} příloh."
        );
        ensure!(
            file.file_name() == Some(file.as_os_str()),
            "Neplatný název souboru."
        );
        paths.push(base.join(file));
    }
    if paths.is_empty() {
        paths.push(base);
    }
    Ok(paths)
}

pub fn choose_many() -> Result<Vec<PathBuf>> {
    let mut buffer = vec![0u16; 65536];
    // SAFETY: mode 2 ignores the initial name and writes at most capacity UTF-16 units.
    match unsafe {
        bw_chat_file(
            2,
            std::ptr::null(),
            buffer.as_mut_ptr(),
            buffer.len() as i32,
        )
    } {
        1 => selected_paths(&buffer),
        0 => Ok(Vec::new()),
        _ => anyhow::bail!("Výběr je příliš velký. Vyber nejvýše {MAX_ATTACHMENTS} příloh."),
    }
}

#[test]
fn attachment_picker_multi_select() -> Result<()> {
    let parse = |s: &str| selected_paths(&s.encode_utf16().collect::<Vec<_>>());
    assert_eq!(parse("C:\\a b.txt\0\0")?, [PathBuf::from(r"C:\a b.txt")]);
    assert_eq!(
        parse("C:\\dir\0Čaj.png\0Klip 1.mp4\0\0")?,
        [
            PathBuf::from(r"C:\dir\Čaj.png"),
            PathBuf::from(r"C:\dir\Klip 1.mp4")
        ]
    );
    assert!(parse("C:\\dir\0..\\bad\0\0").is_err());
    assert!(parse("C:\\dir\0D:\\bad\0\0").is_err());
    assert!(parse(&format!("C:\\dir\0{}\0", "a\0".repeat(MAX_ATTACHMENTS + 1))).is_err());
    Ok(())
}

fn choose(name: Option<&str>) -> Option<PathBuf> {
    let initial: Vec<_> = name.unwrap_or("").encode_utf16().chain([0]).collect();
    let mut buffer = vec![0u16; 32768];
    // SAFETY: NUL-terminated input and a writable output of capacity UTF-16 units.
    if unsafe {
        bw_chat_file(
            i32::from(name.is_some()),
            initial.as_ptr(),
            buffer.as_mut_ptr(),
            buffer.len() as i32,
        )
    } != 1
    {
        return None;
    }
    let len = buffer.iter().position(|&n| n == 0)?;
    Some(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..len])))
}
pub fn choose_open() -> Option<PathBuf> {
    choose(None)
}
pub fn choose_save(name: &str) -> Option<PathBuf> {
    validate_name(name).ok()?;
    choose(Some(name))
}
pub(crate) const LEGACY_MAGIC: [u8; 4] = *b"BWF1";
pub(crate) const MAGIC: [u8; 4] = *b"BWF2";
pub(crate) const MARKDOWN_MAGIC: [u8; 4] = *b"BWF3";
impl Meta {
    // Older clients can still validate, archive and forward this V4 document.
    pub(crate) fn encode(&self, caption: &str) -> Result<String> {
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
        validate_name(&self.name)?;
        validate_size(self.size)?;
        let version = match self.validity {
            Validity::Legacy => "1".to_string(),
            Validity::Original => "2 original".to_string(),
            Validity::Until(end) => {
                ensure!(
                    (1_700_000_000_000..=253_402_300_799_999).contains(&end),
                    "Neplatná doba platnosti."
                );
                format!("2 until={end}")
            }
        };
        let mut text = format!(
            "📎 {}\nBitWave.File/{version} {} {} {} {}",
            self.name,
            self.size,
            B64.encode(self.hash),
            B64.encode(self.token),
            B64.encode(self.root)
        );
        if !caption.is_empty() {
            text.push('\n');
            text.push_str(caption);
        }
        ensure!(
            caption.chars().count() <= crate::room::CHAT_LIMIT,
            "Zkrať popisek souboru."
        );
        Ok(text)
    }
    pub(crate) fn decode(text: &str) -> Option<(Self, &str)> {
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
        let (name, data) = text.strip_prefix("📎 ")?.split_once('\n')?;
        let (head, caption) = data.split_once('\n').unwrap_or((data, ""));
        let mut parts = head.strip_prefix("BitWave.File/")?.split(' ');
        let validity = match parts.next()? {
            "1" => Validity::Legacy,
            "2" => match parts.next()? {
                "original" => Validity::Original,
                token => Validity::Until(token.strip_prefix("until=")?.parse().ok()?),
            },
            _ => return None,
        };
        let size = parts.next()?.parse().ok()?;
        let mut hash = || B64.decode(parts.next()?).ok()?.try_into().ok();
        let meta = Self {
            validity,
            name: name.into(),
            size,
            hash: hash()?,
            token: hash()?,
            root: hash()?,
        };
        (meta.encode(caption).ok()? == text).then_some((meta, caption))
    }
}
