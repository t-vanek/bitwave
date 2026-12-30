use super::*;
#[path = "setup_remove.rs"]
pub(super) mod removal;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::ffi::OsStrExt;
const TRAILER: &[u8; 8] = b"BUESET02";
const MARKER: &str = "installed.bue";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
unsafe extern "C" {
    fn bue_options(exe: *const u16, desktop: i32, startup: i32) -> i32;
    fn bue_dest(out: *mut u16, len: u32) -> i32;
    fn bue_registration(exe: *const u16, remove: i32, version: *const u16) -> i32;
}
fn register(dir: &Path, remove: bool) -> Result<()> {
    let path: Vec<_> = dir.join(APP).as_os_str().encode_wide().chain([0]).collect();
    ensure!(
        unsafe {
            bue_registration(
                path.as_ptr(),
                remove.into(),
                CURRENT
                    .encode_utf16()
                    .chain([0])
                    .collect::<Vec<_>>()
                    .as_ptr(),
            )
        } != 0,
        "Windows nemohl změnit zástupce a záznam instalace."
    );
    Ok(())
}
fn registration_path() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut buf = vec![0u16; 32768];
    let len = unsafe { bue_dest(buf.as_mut_ptr(), buf.len() as u32) };
    if len > 0 {
        let dir = PathBuf::from(std::ffi::OsString::from_wide(&buf[..len as usize]));
        return dir.is_absolute().then_some(dir);
    }
    None
}
fn registered_dir() -> Option<PathBuf> {
    registration_path()
        .filter(|dir| read_file(&dir.join(MARKER), 32).is_ok_and(|bytes| bytes == b"BitWave/1"))
}
fn destination() -> Result<PathBuf> {
    if let Some(dir) = registered_dir() {
        return Ok(dir);
    }
    let base =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Chybí složka účtu Windows.")?);
    ensure!(base.is_absolute());
    Ok(base.join("Programs").join("BitWave"))
}
pub fn start_if_installer(exe: &Path) -> Result<bool> {
    let mut f = fs::File::open(exe)?;
    f.seek(SeekFrom::End(-48))?;
    let mut footer = [0; 48];
    f.read_exact(&mut footer)?;
    if &footer[40..] != TRAILER {
        return Ok(false);
    }
    let image = read_file(exe, LIMIT as u64)?;
    let len = usize::try_from(u64::from_le_bytes(footer[..8].try_into()?))?;
    let body = &image[..image.len() - 48];
    let (launcher, zip) = body.split_at(
        body.len()
            .checked_sub(len)
            .context("Chybná velikost instalačních dat.")?,
    );
    ensure!(
        launcher.starts_with(b"MZ")
            && ring::digest::digest(&ring::digest::SHA256, zip).as_ref() == &footer[8..40],
        "Instalátor je poškozený."
    );
    let split = launcher.len();
    let mut image = image;
    image.truncate(image.len() - 48);
    let normal = destination()?;
    // Only inspect the directory containing setup and the known portable default.
    let portable = exe
        .parent()
        .filter(|dir| {
            dir.join(STATE).is_file() && !dir.join(MARKER).exists() && State::read(dir).is_ok()
        })
        .map(Path::to_owned)
        .unwrap_or_else(|| normal.with_file_name("BitWave-Portable"));
    wizard::show(Bundle { image, split }, normal, portable)?;
    Ok(true)
}
pub struct Bundle {
    pub image: Vec<u8>,
    pub split: usize,
}
impl Bundle {
    pub fn parts(&self) -> (&[u8], &[u8]) {
        self.image.split_at(self.split)
    }
    pub fn check(&self) -> Result<Verified<'_>> {
        let v = verify(self.parts().1)?;
        ensure!(
            v.release.version == stable(CURRENT)?,
            "Instalátor je pro jinou verzi."
        );
        Ok(v)
    }
}
pub struct Options {
    pub path: PathBuf,
    pub portable: bool,
    pub desktop: bool,
    pub startup: bool,
}
// Only infer a mode for an actual BUE layout. Deployment still validates the full state.
pub fn detect_mode(root: &Path) -> Option<bool> {
    plain(root, true).ok()?;
    State::read(root).ok()?;
    let marker = root.join(MARKER);
    if !marker.try_exists().ok()? {
        return Some(true);
    }
    (read_file(&marker, 32).ok()? == b"BitWave/1").then_some(false)
}
pub fn existing(root: &Path, portable: bool) -> Result<Option<State>> {
    if !root.try_exists()? {
        return Ok(None);
    }
    plain(root, true)?;
    if fs::read_dir(root)?.next().is_none() {
        return Ok(None);
    }
    let marker = root.join(MARKER);
    if portable {
        ensure!(
            !marker.try_exists()?,
            "Tady už je instalovaná verze. / Installed copy found."
        );
    } else {
        ensure!(
            read_file(&marker, 32).is_ok_and(|b| b == b"BitWave/1"),
            "Vyber prázdnou složku BitWave. / Choose an empty folder."
        );
    }
    let s =
        State::read(root).context("Nelze načíst stav instalace. / Invalid installation state.")?;
    ensure!(
        s.transition.is_none()
            && !s.trial
            && stable(&s.highest)? <= stable(CURRENT)?
            && (s.highest == s.current.version || stable(&s.highest)? < stable(CURRENT)?),
        "Dokonči předchozí spuštění nebo použij novější instalátor. / Complete the previous launch or use a newer installer."
    );
    if s.layout == Layout::Legacy {
        ensure!(
            !root.join("current").try_exists()?,
            "Složka current je obsazená. / The current directory is occupied."
        );
    }
    Ok(Some(s))
}
pub fn check_path(root: &Path, portable: bool, bytes: u64) -> Result<Option<State>> {
    ensure!(
        root.is_absolute()
            && root.components().count() > 2
            && root.as_os_str().encode_wide().count() < 205
            && !root
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir)),
        "Zvol úplnou cestu včetně složky aplikace. / Select an absolute app directory."
    );
    let current = existing(root, portable)?;
    let mut parent = root;
    while !parent.try_exists()? {
        parent = parent.parent().context("Chybí disk. / Drive missing.")?;
    }
    plain(parent, true)?;
    let _probe = tempfile::NamedTempFile::new_in(parent)
        .context("Složka není zapisovatelná. / Folder not writable.")?;
    space(parent, bytes)?;
    Ok(current)
}
#[cfg(test)]
pub(super) fn restore_files(root: &Path, state: &State, bytes: &[u8]) -> Result<()> {
    let mut batch = replacement::Batch::new(root)?;
    batch.prepare_repair(root, state, bytes)?;
    let result = batch
        .apply()
        .and_then(|_| state.checked_app(root).map(|_| ()));
    batch.finish(result)
}
fn repaired(root: &Path, state: &State) {
    let _ = engine::record_exit(root, &state.current, false);
    engine::event(root, &state.current.version, "Opraveny soubory aplikace");
}
pub fn repair_cached(root: &Path, state: &State) -> Result<()> {
    ensure!(!state.trial && state.current.version == state.highest);
    let data = read_file(&root.join(engine::CACHE), LIMIT as u64)
        .context("Chybí balíček pro opravu. Spusť instalátor stejné verze.")?;
    let verified = verify(&data)?;
    ensure!(verified.release.version == stable(&state.current.version)?);
    let mut batch = replacement::Batch::new(root)?;
    let result = guard::transact(|t| {
        let changed = t.admit(&verified, false)?;
        batch.prepare_repair(root, state, verified.release.package)?;
        batch.apply()?;
        state.checked_app(root)?;
        Ok(((), changed))
    });
    batch.finish(result)?;
    repaired(root, state);
    Ok(())
}
#[cfg(test)]
pub fn deploy(bundle: &Bundle, opts: &Options, step: impl Fn(u8)) -> Result<()> {
    deploy_checked(bundle, opts, existing(&opts.path, opts.portable)?, step)
}
pub fn deploy_checked(
    bundle: &Bundle,
    opts: &Options,
    expected: Option<State>,
    step: impl Fn(u8),
) -> Result<()> {
    step(1);
    let v = bundle.check()?;
    let (launcher, bytes) = bundle.parts();
    let dest = &opts.path;
    step(2);
    let size = required(bundle, &v)?;
    let installed = check_path(dest, opts.portable, size)?;
    ensure!(
        installed == expected,
        "Instalace se změnila. / Installation changed."
    );
    if let Some(state) = &installed {
        ensure!(
            diagnostics::client(dest, state, false) == 0,
            "Ukonči BitWave. / Exit BitWave first."
        );
    }
    let _lock = if installed.is_some() {
        let f = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dest.join("engine.lock"))?;
        f.try_lock()
            .context("Ukonči BitWave včetně tray. / Exit BitWave first.")?;
        Some(f)
    } else {
        None
    };
    step(3);
    let mut changes = installed
        .as_ref()
        .map(|_| replacement::Batch::new(dest))
        .transpose()?;
    let result = guard::transact(|t| {
        let changed = t.admit(&v, false)?;
        if let (Some(state), Some(batch)) = (&installed, &mut changes) {
            ensure!(
                &State::read(dest)? == state,
                "Instalace se změnila. / Installation changed."
            );
            if state.current.version == CURRENT {
                batch.prepare_repair(dest, state, v.release.package)?;
                batch.add(dest, engine::CACHE, bytes)?;
                batch.add(dest, APP, launcher)?;
                batch.apply()?;
                state.checked_app(dest)?;
            } else {
                t.admit(&v, true)?;
                state.checked_app(dest)?;
                batch.add(dest, APP, launcher)?;
                batch.add(dest, engine::QUEUE, bytes)?;
                batch.apply()?;
                return Ok(((), changed));
            }
        } else {
            install_tree(
                dest,
                launcher,
                v.release.package,
                Some(bytes),
                opts.portable,
            )?;
        }
        let recorded = t.record_install(&v.release.version)?;
        Ok(((), changed || recorded))
    });
    if let Some(batch) = changes {
        batch.finish(result)?;
    } else {
        result?;
    }
    if let Some(mut state) = installed {
        if state.current.version == CURRENT {
            state.promote(dest)?;
            repaired(dest, &state);
        } else {
            engine::event(dest, CURRENT, "Připraveno při příštím spuštění");
        }
    }
    step(4);
    if !opts.portable {
        register(dest, false).context("Soubory jsou připravené. Zopakuj registraci pomocí instalátoru. / Files are ready. Retry Windows registration with setup.")?;
        let path: Vec<_> = dest
            .join(APP)
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        ensure!(
            unsafe { bue_options(path.as_ptr(), opts.desktop.into(), opts.startup.into()) } != 0,
            "Zkontroluj zástupce a automatický start. / Check shortcut and startup settings."
        );
    }
    step(5);
    Ok(())
}
pub fn required(bundle: &Bundle, v: &Verified<'_>) -> Result<u64> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(v.release.package))?;
    let mut total = bundle.image.len() as u64;
    for i in 0..zip.len() {
        total = total
            .checked_add(zip.by_index(i)?.size())
            .context("Package size")?;
    }
    ensure!(total < 550 << 20);
    Ok(total)
}

#[cfg(test)]
pub fn install(dest: &Path, launcher: &[u8], payload: &[u8]) -> Result<()> {
    install_tree(dest, launcher, payload, None, false)
}
pub(super) fn install_tree(
    dest: &Path,
    launcher: &[u8],
    payload: &[u8],
    signed: Option<&[u8]>,
    portable: bool,
) -> Result<()> {
    let parent = dest.parent().context("Chybí složka aplikace.")?;
    fs::create_dir_all(parent)?;
    let was_empty = dest.try_exists()?;
    if was_empty {
        plain(dest, true)?;
        ensure!(
            fs::read_dir(dest)?.next().is_none(),
            "Složka už není prázdná. / Destination is no longer empty."
        );
    }
    let tmp = tempfile::Builder::new()
        .prefix("BitWave-setup-")
        .tempdir_in(parent)?;
    let slot = unpack(tmp.path(), CURRENT, payload)?;
    let app = slot.checked_app(tmp.path())?;
    publish(app.parent().unwrap(), &tmp.path().join("current"), false)?;
    write_new(&tmp.path().join(APP), launcher)?;
    if !portable {
        write_new(&tmp.path().join(MARKER), b"BitWave/1")?;
    }
    if let Some(data) = signed {
        write_new(&tmp.path().join(engine::CACHE), data)?;
    }
    State {
        current: slot,
        layout: Layout::Current,
        transition: None,
        highest: CURRENT.into(),
        previous: None,
        trial: false,
    }
    .save(tmp.path())?;
    if was_empty {
        // Remove only an empty directory and only once staging is complete.
        plain(dest, true)?;
        fs::remove_dir(dest)?;
    }
    let result = publish(tmp.path(), dest, false);
    if was_empty && result.is_err() {
        let _ = fs::create_dir(dest);
    }
    result
}

pub fn uninstall(root: &Path, state: &State, lock: fs::File) -> Result<()> {
    ensure!(
        removal::detected()
            .as_ref()
            .is_some_and(|(path, known)| path == root && known == state),
        "Odinstalaci lze spustit jen v instalované verzi."
    );
    // Both entry points re-acquire the lock and validate the receipt at commit.
    drop(lock);
    wizard::uninstall(root.to_owned(), state.clone())
}
