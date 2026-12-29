//! Group replacements for an existing installation. No paths come from a journal
//! or archive member names. Keep the originals until the trust transaction ends.
use super::*;
use std::io::Read;

fn equal_files(a: &Path, b: &Path) -> Result<bool> {
    let mut left = fs::File::open(a)?;
    let mut right = fs::File::open(b)?;
    let len = left.metadata()?.len();
    if len != right.metadata()?.len() || len > LIMIT as u64 {
        return Ok(false);
    }
    let mut buffers = [[0u8; 16384]; 2];
    loop {
        let n = left.read(&mut buffers[0])?;
        if n == 0 {
            return Ok(true);
        }
        right.read_exact(&mut buffers[1][..n])?;
        if buffers[0][..n] != buffers[1][..n] {
            return Ok(false);
        }
    }
}

struct Entry {
    to: PathBuf,
    from: PathBuf,
    old: Option<PathBuf>,
}
pub struct Batch {
    temp: tempfile::TempDir,
    files: Vec<Entry>,
    applied: usize,
}

impl Batch {
    pub fn new(root: &Path) -> Result<Self> {
        Ok(Self {
            temp: tempfile::Builder::new()
                .prefix(".repair-")
                .tempdir_in(root)?,
            files: Vec::new(),
            applied: 0,
        })
    }

    pub fn add(&mut self, root: &Path, name: &str, bytes: &[u8]) -> Result<()> {
        ensure!([APP, engine::CACHE, engine::QUEUE].contains(&name));
        let path = self.temp.path().join(name);
        write_new(&path, bytes)?;
        self.queue(path, root.join(name))
    }

    fn queue(&mut self, from: PathBuf, to: PathBuf) -> Result<()> {
        plain(&from, false)?;
        let old = if to.try_exists()? {
            plain(&to, false)?;
            // Leave intact files alone, including user-selected read-only files.
            if equal_files(&to, &from)? {
                return Ok(());
            }
            let backup = self.temp.path().join(format!("old-{}", self.files.len()));
            // The product also supports removable media without hard links.
            if fs::hard_link(&to, &backup).is_err() {
                ensure!(fs::metadata(&to)?.len() <= LIMIT as u64);
                write_new(&backup, &read_file(&to, LIMIT as u64)?)?;
            }
            Some(backup)
        } else {
            None
        };
        self.files.push(Entry { from, to, old });
        Ok(())
    }

    pub fn prepare_repair(&mut self, root: &Path, state: &State, bytes: &[u8]) -> Result<()> {
        let restored = unpack(self.temp.path(), &state.current.version, bytes)?;
        ensure!(
            restored.same_files(&state.current),
            "Zdroj opravy se liší od nainstalovaného vydání. / Repair version mismatch."
        );
        let target = root.join("versions").join(&restored.version);
        let source = self.temp.path().join("versions").join(&restored.version);
        for dir in [root.join("versions"), target.clone(), target.join("media")] {
            if !dir.try_exists()? {
                fs::create_dir(&dir)?;
            }
            plain(&dir, true)?;
        }
        for name in FILES {
            self.queue(source.join(name), target.join(name))?;
        }
        Ok(())
    }

    pub fn apply(&mut self) -> Result<()> {
        for entry in &self.files {
            if entry.old.is_some() {
                plain(&entry.to, false)?;
            }
            publish(&entry.from, &entry.to, entry.old.is_some())?;
            self.applied += 1;
        }
        Ok(())
    }

    pub fn finish(self, result: Result<()>) -> Result<()> {
        let Err(error) = result else { return Ok(()) };
        if self.applied == 0 {
            return Err(error);
        }
        let mut complete = true;
        for entry in self.files[..self.applied].iter().rev() {
            let undo = if let Some(old) = &entry.old {
                publish(old, &entry.to, true)
            } else {
                fs::remove_file(&entry.to).map_err(Into::into)
            };
            complete &= undo.is_ok();
        }
        if !complete {
            let path = self.temp.keep();
            return Err(error.context(format!("Obnova není úplná. Nespouštěj aplikaci. Záloha / Incomplete recovery. Do not start the app. Backup: {}",path.display())));
        }
        Err(error.context("Změny souborů byly vráceny. / File changes were rolled back."))
    }
}
