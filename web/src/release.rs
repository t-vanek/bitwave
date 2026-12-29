use std::fs;
use std::io::{self, Cursor, ErrorKind, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

pub const INSTALLER: &str = "BitWave-win-Setup.exe";
pub const PACKED_INSTALLER: &str = "BitWave-win-Setup.zip";
pub const PORTABLE: &str = "BitWave-Windows-x64.zip";
const SITES_LIMIT: usize = 25 * 1024 * 1024;
const STAGED_VERSION: &str = "0.85.9";
const STAGED_DIR: &str = "target/custom859/final";

pub fn source_dir(root: &Path, version: &str) -> PathBuf {
    let app = root.join("..");
    let release = app.join("Releases").join(version);
    if version == STAGED_VERSION && !release.exists() {
        let staged = app.join(STAGED_DIR);
        if staged.is_dir() {
            return staged;
        }
    }
    release
}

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

fn pack_file(name: &str, bytes: &[u8]) -> io::Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file(name, options)?;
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
    // Both a staged build and a Releases directory can contain a misplaced ZIP.
    {
        let version = crate::VERSION;
        let mut archive = zip::ZipArchive::new(Cursor::new(&portable))?;
        archive
            .by_name(&format!("versions/{version}/BitWave.exe"))
            .map_err(|_| {
                io::Error::new(
                    ErrorKind::InvalidData,
                    format!("V archivu {PORTABLE} chybí BitWave {version}."),
                )
            })?;
    }
    if sites {
        installer = pack_file(INSTALLER, &installer)?;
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
    let checksums = format!(
        "{:x}  {name}\n{:x}  {PORTABLE}\n",
        Sha256::digest(&installer),
        Sha256::digest(&portable)
    );
    fs::write(output.join(name), installer)?;
    fs::write(output.join(PORTABLE), portable)?;
    fs::write(output.join("SHA256SUMS.txt"), checksums)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn write_release(dir: &Path, portable: &[u8]) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let mut manifest = String::new();
        for (name, bytes) in [(INSTALLER, b"setup".as_slice()), (PORTABLE, portable)] {
            fs::write(dir.join(name), bytes)?;
            manifest.push_str(&format!("{:x}  {name}\r\n", Sha256::digest(bytes)));
        }
        fs::write(dir.join("SHA256SUMS.txt"), manifest)
    }

    fn release() -> io::Result<tempfile::TempDir> {
        let dir = tempfile::tempdir()?;
        write_release(
            dir.path(),
            &pack_file(&format!("versions/{}/BitWave.exe", crate::VERSION), b"app")?,
        )?;
        Ok(dir)
    }

    #[test]
    fn staging_is_only_a_fallback_for_its_matching_version() -> io::Result<()> {
        assert_eq!(STAGED_VERSION, crate::VERSION);
        let app = tempfile::tempdir()?;
        let web = app.path().join("web");
        fs::create_dir(&web)?;
        fs::create_dir_all(app.path().join(STAGED_DIR))?;
        assert!(source_dir(&web, STAGED_VERSION).ends_with(STAGED_DIR));
        assert!(source_dir(&web, "0.73.0").ends_with("Releases/0.73.0"));
        let release = app.path().join("Releases").join(STAGED_VERSION);
        fs::create_dir_all(&release)?;
        assert!(
            source_dir(&web, STAGED_VERSION).ends_with(Path::new("Releases").join(STAGED_VERSION))
        );
        Ok(())
    }

    #[test]
    fn payload_must_match_the_advertised_version_in_both_locations() -> io::Result<()> {
        let app = tempfile::tempdir()?;
        let source = app.path().join(STAGED_DIR);
        let output = app.path().join("downloads");
        write_release(&source, &pack_file("versions/0.73.0/BitWave.exe", b"app")?)?;
        let error = prepare(&source, &output, false).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert!(!output.exists());
        let archive = app.path().join("Releases").join(crate::VERSION);
        write_release(&archive, &pack_file("versions/0.75.0/BitWave.exe", b"app")?)?;
        let error = prepare(&archive, &output, false).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert!(!output.exists());
        write_release(
            &source,
            &pack_file(&format!("versions/{STAGED_VERSION}/BitWave.exe"), b"app")?,
        )?;
        prepare(&source, &output, false)
    }

    #[test]
    fn both_exports_preserve_the_release_bytes() -> io::Result<()> {
        let source = release()?;
        let local = source.path().join("local");
        let sites = source.path().join("sites");
        prepare(source.path(), &local, false)?;
        prepare(source.path(), &sites, true)?;
        assert_eq!(fs::read(local.join(INSTALLER))?, b"setup");
        let original = fs::read(source.path().join(PORTABLE))?;
        assert_eq!(fs::read(local.join(PORTABLE))?, original);
        assert_eq!(fs::read(sites.join(PORTABLE))?, original);
        assert!(!sites.join(INSTALLER).exists());
        let mut zip = zip::ZipArchive::new(fs::File::open(sites.join(PACKED_INSTALLER))?)?;
        assert_eq!(zip.len(), 1);
        let mut unpacked = Vec::new();
        zip.by_name(INSTALLER)?.read_to_end(&mut unpacked)?;
        assert_eq!(unpacked, b"setup");
        Ok(())
    }

    #[test]
    fn checksums_describe_the_actual_files_in_each_export() -> io::Result<()> {
        let source = release()?;
        for (sites, name) in [(false, INSTALLER), (true, PACKED_INSTALLER)] {
            let output = tempfile::tempdir()?;
            prepare(source.path(), output.path(), sites)?;
            let sums = fs::read_to_string(output.path().join("SHA256SUMS.txt"))?;
            assert_eq!(sums.lines().count(), 2);
            for file in [name, PORTABLE] {
                verified(output.path(), &sums, file)?;
            }
        }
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
