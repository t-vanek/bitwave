use std::fs;
use std::io::{self, Cursor, ErrorKind, Write};
use std::path::Path;

use sha2::{Digest, Sha256};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

pub const INSTALLER: &str = "BitWave-win-Setup.exe";
pub const PACKED_INSTALLER: &str = "BitWave-win-Setup.zip";
pub const PORTABLE: &str = "BitWave-Windows-x64.zip";
const SITES_LIMIT: usize = 25 * 1024 * 1024;

fn verified(source: &Path, manifest: &str, name: &str) -> io::Result<Vec<u8>> {
    let bytes = fs::read(source.join(name))?;
    let expected = format!("{:x}  {name}", Sha256::digest(&bytes));
    if !manifest
        .lines()
        .any(|line| line.eq_ignore_ascii_case(&expected))
    {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("Kontrolní součet souboru {name} nesouhlasí s SHA256SUMS.txt."),
        ));
    }
    Ok(bytes)
}

fn pack_installer(bytes: &[u8]) -> io::Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file(INSTALLER, options)?;
    zip.write_all(bytes)?;
    Ok(zip.finish()?.into_inner())
}

pub fn prepare(source: &Path, output: &Path, sites: bool) -> io::Result<()> {
    let (name, other) = if sites {
        (PACKED_INSTALLER, INSTALLER)
    } else {
        (INSTALLER, PACKED_INSTALLER)
    };
    if output.join(other).try_exists()? {
        return Err(io::Error::new(
            ErrorKind::AlreadyExists,
            format!("V cíli už je {other}. Pro jiný typ exportu zvol jinou složku."),
        ));
    }

    // Keep the verified bytes, so a failed check never replaces a previous download.
    let manifest = fs::read_to_string(source.join("SHA256SUMS.txt"))?;
    let mut installer = verified(source, &manifest, INSTALLER)?;
    let portable = verified(source, &manifest, PORTABLE)?;
    if sites {
        installer = pack_installer(&installer)?;
        for (file, size) in [(name, installer.len()), (PORTABLE, portable.len())] {
            if size > SITES_LIMIT {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    format!("Soubor {file} překračuje limit 25 MiB pro Sites."),
                ));
            }
        }
    }

    fs::create_dir_all(output)?;
    fs::write(output.join(name), installer)?;
    fs::write(output.join(PORTABLE), portable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn release() -> io::Result<tempfile::TempDir> {
        let dir = tempfile::tempdir()?;
        let mut manifest = String::new();
        for (name, bytes) in [(INSTALLER, b"setup"), (PORTABLE, b"files")] {
            fs::write(dir.path().join(name), bytes)?;
            manifest.push_str(&format!("{:x}  {name}\r\n", Sha256::digest(bytes)));
        }
        fs::write(dir.path().join("SHA256SUMS.txt"), manifest)?;
        Ok(dir)
    }

    #[test]
    fn both_exports_preserve_the_release_bytes() -> io::Result<()> {
        let source = release()?;
        let local = source.path().join("local");
        let sites = source.path().join("sites");
        prepare(source.path(), &local, false)?;
        prepare(source.path(), &sites, true)?;
        assert_eq!(fs::read(local.join(INSTALLER))?, b"setup");
        assert_eq!(fs::read(local.join(PORTABLE))?, b"files");
        assert_eq!(fs::read(sites.join(PORTABLE))?, b"files");
        assert!(!sites.join(INSTALLER).exists());
        let mut zip = zip::ZipArchive::new(fs::File::open(sites.join(PACKED_INSTALLER))?)?;
        assert_eq!(zip.len(), 1);
        let mut unpacked = Vec::new();
        zip.by_name(INSTALLER)?.read_to_end(&mut unpacked)?;
        assert_eq!(unpacked, b"setup");
        Ok(())
    }

    #[test]
    fn mismatched_checksum_leaves_existing_downloads_untouched() -> io::Result<()> {
        let source = release()?;
        let output = tempfile::tempdir()?;
        fs::write(output.path().join(INSTALLER), b"previous")?;
        fs::write(source.path().join(PORTABLE), b"changed")?;
        let error = prepare(source.path(), output.path(), false).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert_eq!(fs::read(output.path().join(INSTALLER))?, b"previous");
        assert!(!output.path().join(PORTABLE).exists());
        Ok(())
    }

    #[test]
    fn sites_rejects_an_existing_unpacked_installer() -> io::Result<()> {
        let source = release()?;
        let output = tempfile::tempdir()?;
        fs::write(output.path().join(INSTALLER), b"existing")?;
        let error = prepare(source.path(), output.path(), true).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read(output.path().join(INSTALLER))?, b"existing");
        Ok(())
    }
}
