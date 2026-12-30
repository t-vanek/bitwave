//! Account installations only. The editable destination field never supplies a
//! deletion path. Revalidate the registered location and receipt under the lock.
use super::*;
#[path = "setup_profile.rs"]
mod profile;
pub(crate) use profile::Outcome;

const CHANGED: &str = "Instalace se změnila. Vrať se zpět a zopakuj kontrolu. / Installation changed. Go back and check again.";
const BUSY: &str =
    "Ukonči BitWave i v oznamovací oblasti. / Exit BitWave from the notification area first.";

fn validate(root: &Path) -> Result<State> {
    ensure!(
        root.is_absolute()
            && root.components().count() > 2
            && !root
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir)),
        CHANGED
    );
    for parent in root.ancestors() {
        plain(parent, true)?;
    }
    ensure!(read_file(&root.join(MARKER), 32)? == b"BitWave/1", CHANGED);
    let state = State::read(root)?;
    ensure!(state.transition.is_none(), CHANGED);
    Ok(state)
}

pub(crate) fn detected() -> Option<(PathBuf, State)> {
    let root = registered_dir()?;
    let state = validate(&root).ok()?;
    Some((root, state))
}

pub(crate) fn confirmed(
    root: &Path,
    expected: &State,
    running_launcher: bool,
    erase: bool,
) -> Result<Outcome> {
    ensure!(registered_dir().as_deref() == Some(root), CHANGED);
    let lock = acquire(root, expected)?;
    let profile = if erase { profile::prepare()? } else { None };
    profile::finish(profile, || {
        remove_locked(root, expected, lock, running_launcher, || {
            // Do not touch the registration of a parallel installation.
            ensure!(registration_path().as_deref() == Some(root), CHANGED);
            register(root, true)
        })
    })
}

fn acquire(root: &Path, expected: &State) -> Result<fs::File> {
    ensure!(validate(root)? == *expected, CHANGED);
    ensure!(diagnostics::client(root, expected, false) == 0, BUSY);
    let path = root.join("engine.lock");
    let file = if present(&path, false)? {
        fs::OpenOptions::new().read(true).write(true).open(path)?
    } else {
        fs::File::create_new(path)?
    };
    file.try_lock().context(BUSY)?;
    Ok(file)
}

// A broken link must not count as a missing file.
fn present(path: &Path, dir: bool) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            plain(path, dir)?;
            if !dir {
                ensure!(
                    !meta.permissions().readonly(),
                    "Soubor je jen pro čtení. / A file is read-only. {}",
                    path.display()
                );
            }
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn installed_dirs(root: &Path, state: &State) -> Result<Vec<PathBuf>> {
    let mut dirs = vec![state.active_dir(root)];
    let versions = root.join("versions");
    if present(&versions, true)?
        && let Some(previous) = &state.previous
    {
        dirs.push(versions.join(&previous.version));
    }
    Ok(dirs)
}

fn manifest(root: &Path, state: &State) -> Result<Vec<PathBuf>> {
    let mut list = Vec::new();
    let mut add = |path: PathBuf| -> Result<()> {
        if present(&path, false)? {
            list.push(path);
        }
        Ok(())
    };
    add(root.join(APP))?;
    for dir in installed_dirs(root, state)? {
        if !present(&dir, true)? {
            continue;
        }
        let media = present(&dir.join("media"), true)?;
        for name in FILES {
            if media || !name.starts_with("media/") {
                add(dir.join(name))?;
            }
        }
    }
    for name in [
        "ready",
        NEXT,
        engine::QUEUE,
        engine::CACHE,
        engine::LOG,
        engine::FAILURES,
        STATE,
        MARKER,
    ] {
        add(root.join(name))?;
    }
    Ok(list)
}

// Both Windows and the external setup use the same allowlist. Files are
// renamed on the same volume before unregistering, so failures can be undone.
// Never recursively remove a user-selected directory, even if it looks empty.
pub(super) fn remove_locked(
    root: &Path,
    state: &State,
    lock: fs::File,
    running_launcher: bool,
    unregister: impl FnOnce() -> Result<()>,
) -> Result<bool> {
    ensure!(validate(root)? == *state, CHANGED);
    ensure!(diagnostics::client(root, state, false) == 0, BUSY);
    let files = manifest(root, state)?;
    let staging = root.join(format!(".uninstall-{:032x}", rand::random::<u128>()));
    fs::create_dir(&staging)?;
    let mut moved = Vec::new();
    let result = (|| -> Result<()> {
        for path in files {
            // The Windows control panel starts the installed launcher itself.
            // Its mapped image must remain outside the tree until process exit.
            let running = running_launcher && path == root.join(APP);
            let target = if running {
                root.parent()
                    .context(CHANGED)?
                    .join(format!(".BitWave-{:032x}.tmp", rand::random::<u128>()))
            } else {
                staging.join(
                    path.strip_prefix(root)?
                        .to_string_lossy()
                        .replace(['/', '\\'], "_"),
                )
            };
            plain(&path, false)?;
            publish(&path, &target, false).context(BUSY)?;
            moved.push((path, target, running));
        }
        unregister()
    })();
    if let Err(e) = result {
        let mut restored = true;
        for (original, backup, _) in moved.iter().rev() {
            restored &= publish(backup, original, false).is_ok();
        }
        if !restored {
            return Err(e.context(format!(
                "Obnova není úplná. Záloha / Incomplete recovery. Backup: {}",
                staging.display()
            )));
        }
        let _ = fs::remove_dir(&staging);
        return Err(e.context("Změny souborů byly vráceny. / File changes were rolled back."));
    }

    let mut clean = true;
    for (_, backup, running) in moved {
        if !running {
            clean &= fs::remove_file(backup).is_ok();
        }
    }
    let _ = fs::remove_dir(&staging);
    if let Ok(dirs) = installed_dirs(root, state) {
        for dir in dirs {
            if plain(&dir, true).is_ok() {
                let _ = fs::remove_dir(dir.join("media"));
                let _ = fs::remove_dir(dir);
            }
        }
        let _ = fs::remove_dir(root.join("versions"));
    }
    drop(lock);
    clean &= fs::remove_file(root.join("engine.lock")).is_ok();
    let empty = fs::remove_dir(root).is_ok();
    ensure!(
        clean,
        "Registrace byla odebrána. Některé soubory zůstaly ve složce. / Registration removed. Some files remain in the folder."
    );
    Ok(!empty)
}

#[cfg(test)]
pub(crate) fn remove_test_copy(
    root: &Path,
    state: &State,
    unregister: impl FnOnce() -> Result<()>,
) -> Result<bool> {
    let lock = acquire(root, state)?;
    remove_locked(root, state, lock, false, unregister)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{fresh, stage};

    #[test]
    fn removes_only_known_files_in_both_slots_and_keeps_user_data() -> Result<()> {
        let (temp, root, bytes) = fresh()?;
        let state = stage(&root, &bytes)?;
        let current = state.checked_app(&root)?;
        let previous = state.previous.as_ref().unwrap().checked_app(&root)?;
        let keep = [
            root.join("notes.txt"),
            current.with_file_name("soubor.txt"),
            root.join("profil").join("identity"),
            temp.path().join("history"),
        ];
        fs::create_dir(root.join("profil"))?;
        for name in &keep {
            write_new(name, b"personal")?;
        }
        for name in [
            engine::QUEUE,
            NEXT,
            engine::CACHE,
            engine::LOG,
            engine::FAILURES,
            "ready",
        ] {
            write_new(&root.join(name), b"staged")?;
        }
        let leftovers = remove_test_copy(&root, &state, || {
            assert!(!root.join(APP).exists() && !current.exists() && !previous.exists());
            Ok(())
        })?;
        assert!(leftovers);
        for name in [
            APP,
            STATE,
            MARKER,
            "engine.lock",
            engine::CACHE,
            engine::QUEUE,
            engine::LOG,
            engine::FAILURES,
            NEXT,
            "ready",
        ] {
            assert!(!root.join(name).exists(), "{name}");
        }
        for name in &keep {
            assert_eq!(fs::read(name)?, b"personal");
        }
        Ok(())
    }

    #[test]
    fn refuses_unsafe_or_changed_targets_and_active_lock() -> Result<()> {
        let (_temp, root, bytes) = fresh()?;
        let state = State::read(&root)?;
        let refuse = |s: &State| {
            assert!(remove_test_copy(&root, s, || panic!("must not unregister")).is_err())
        };
        let lock = acquire(&root, &state)?;
        refuse(&state);
        drop(lock);
        let newer = stage(&root, &bytes)?;
        refuse(&state);
        fs::remove_file(root.join(MARKER))?;
        refuse(&newer);
        fs::write(root.join(MARKER), b"wrong")?;
        refuse(&newer);
        assert!(root.join(APP).is_file());
        state.current.checked_app(&root)?;
        newer.checked_app(&root)?;
        Ok(())
    }

    #[test]
    fn failed_registration_restores_every_file_and_allows_retry() -> Result<()> {
        let (_temp, root, _) = fresh()?;
        let state = State::read(&root)?;
        let files = manifest(&root, &state)?;
        let before = files
            .iter()
            .map(fs::read)
            .collect::<std::io::Result<Vec<_>>>()?;
        let error = remove_test_copy(&root, &state, || {
            assert!(!root.join(APP).exists());
            anyhow::bail!("registration denied")
        })
        .unwrap_err();
        assert!(format!("{error:#}").contains("registration denied"));
        for (file, bytes) in files.iter().zip(before) {
            assert_eq!(fs::read(file)?, bytes);
        }
        let app = state.checked_app(&root)?;
        fs::remove_file(app)?;
        assert!(!remove_test_copy(&root, &state, || Ok(()))?);
        assert!(!root.exists());
        Ok(())
    }

    #[test]
    fn locked_payload_rolls_back_before_registration() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let (_temp, root, _) = fresh()?;
        let state = State::read(&root)?;
        let app = state.checked_app(&root)?;
        let file = fs::OpenOptions::new().read(true).share_mode(1).open(app)?;
        assert!(remove_test_copy(&root, &state, || panic!("locked file")).is_err());
        drop(file);
        assert_eq!(fs::read(root.join(APP))?, b"MZ test launcher");
        state.checked_app(&root)?;
        assert_eq!(validate(&root)?, state);
        Ok(())
    }
}
