//! Setup-only device and file checks, independent of the user's chat profile.
use super::*;
use std::os::windows::ffi::OsStrExt;
#[path = "../../bue_windows.rs"]
mod platform;

unsafe extern "C" {
    fn bw_tpm_available() -> i32;
    fn bue_device(model: *mut u16, capacity: u32) -> i32;
    fn bue_client(path: *const u16, request: i32) -> i32;
}
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const MODES: [(u32, u32, u32); 4] = [
    (1920, 1080, 0),
    (2560, 1440, 0),
    (3840, 2160, 0),
    (3840, 2160, 2),
];
pub const LABELS: [&str; 4] = ["1080p SDR", "1440p SDR", "4K SDR", "4K HDR10"];

#[derive(Clone, Default)]
pub struct Report {
    pub space: u64,
    pub can_upgrade: bool,
    pub features: [bool; 7],
    pub model: String,
    pub rates: [[u32; 2]; 4],
    pub measured: bool,
    pub hashes: Vec<(&'static str, String)>,
    pub slot: Option<Slot>,
}

pub fn inspect(bundle: &setup::Bundle) -> Result<Report> {
    ensure!(
        cfg!(target_arch = "x86_64") && platform::supported_windows(),
        "BitWave vyžaduje Windows 11 24H2 x64. / Windows 11 24H2 x64 required."
    );
    let v = bundle.check()?;
    let mut snapshot = guard::snapshot()?;
    snapshot.admit(&v, false)?;
    let can_upgrade = snapshot.admit(&v, true).is_ok();
    let space = setup::required(bundle, &v)?;
    let tmp = tempfile::tempdir()?;
    let slot = unpack(tmp.path(), VERSION, v.release.package)?;
    let app = slot.checked_app(tmp.path())?;
    let dir = app.parent().context("Versions")?;
    let mut hashes = Vec::new();
    for name in FILES {
        hashes.push((name, sha(&read_file(&dir.join(name), LIMIT as u64)?)));
    }
    hashes.push(("launcher", sha(bundle.parts().0)));
    hashes.push((engine::CACHE, sha(bundle.parts().1)));
    let mut gpu = [0u16; 128];
    let mask = unsafe { bue_device(gpu.as_mut_ptr(), gpu.len() as u32) };
    let model =
        String::from_utf16_lossy(&gpu[..gpu.iter().position(|v| *v == 0).unwrap_or(gpu.len())]);
    let mut report = Report {
        space,
        can_upgrade,
        model,
        hashes,
        slot: Some(slot),
        features: [
            mask & 1 != 0,
            false,
            false,
            false,
            false,
            unsafe { bw_tpm_available() == 0 },
            mask & 2 != 0,
        ],
        ..Default::default()
    };
    type Rates = unsafe extern "C" fn(u32, u32, u32, u32) -> u32;
    type Hdr = unsafe extern "C" fn() -> u32;
    // Load only the library unpacked from this authenticated bundle.
    unsafe {
        if let Ok(lib) =
            libloading::os::windows::Library::load_with_flags(dir.join(MEDIA), 0x100 | 0x800)
            && lib
                .get::<Hdr>(b"bw_ffmpeg_av1")
                .is_ok_and(|version| version() != 0)
            && let Ok(rates) = lib.get::<Rates>(b"oz_rates18")
            && let Ok(hdr) = lib.get::<Hdr>(b"oz_hdr_active")
        {
            for ((w, h, mode), pair) in MODES.into_iter().zip(&mut report.rates) {
                *pair = [rates(w, h, mode, 1), rates(w, h, mode, 0)];
            }
            report.measured = true;
            report.features[1] = report.rates[0][0] != 0;
            report.features[2] = report.rates[0][1] != 0;
            report.features[3] = report.rates[3].iter().all(|n| n & 16 != 0);
            report.features[4] = hdr() != 0;
        }
    }
    Ok(report)
}

pub fn fps(mask: u32) -> String {
    [15, 24, 30, 45, 60]
        .into_iter()
        .enumerate()
        .rev()
        .find(|(i, _)| mask & (1 << i) != 0)
        .map_or_else(|| "—".into(), |(_, f)| format!("{f} FPS"))
}

impl Report {
    pub fn advice(&self, en: bool) -> &'static str {
        let text = if !self.features[0] {
            (
                "DirectX 12 není dostupný. Zkontroluj ovladač grafiky.",
                "DirectX 12 unavailable. Check your GPU driver.",
            )
        } else if !self.measured {
            (
                "AV1 se nepodařilo ověřit. Zkontroluj ovladač a zopakuj test.",
                "AV1 check failed. Check your driver and retry.",
            )
        } else if !self.features[1] && !self.features[2] {
            (
                "AV1 nelze vysílat ani přijímat. Zkontroluj grafiku a ovladač.",
                "AV1 unavailable in both directions. Check GPU and driver.",
            )
        } else if !self.features[1] {
            (
                "AV1 lze jen přijímat. Pro sdílení potřebuješ AV1 enkodér.",
                "Receive only. Sharing requires an AV1 encoder.",
            )
        } else if !self.features[2] {
            (
                "AV1 lze jen vysílat. Pro sledování potřebuješ AV1 dekodér.",
                "Send only. Watching requires an AV1 decoder.",
            )
        } else if !self.features[3] {
            (
                "4K HDR při 60 FPS není obousměrně dostupné. Zvol nižší režim.",
                "4K HDR at 60 FPS is unavailable in both directions. Choose a lower mode.",
            )
        } else if !self.features[4] {
            (
                "HDR na hlavním monitoru není aktivní. Sdílet můžeš v SDR.",
                "HDR is off on the main display. You can share in SDR.",
            )
        } else if !self.features[5] {
            (
                "TPM 2.0 není dostupné. Ochrana vázaná na TPM nebude k dispozici.",
                "TPM 2.0 unavailable. TPM protection is unavailable.",
            )
        } else if !self.features[6] {
            (
                "Windows Hello není dostupné. Zkontroluj možnosti přihlášení.",
                "Windows Hello unavailable. Check Windows sign-in options.",
            )
        } else {
            (
                "Kontroly zařízení proběhly v pořádku.",
                "Device checks passed.",
            )
        };
        if en { text.1 } else { text.0 }
    }
    // Explicit allowlist. No target, user, driver IDs, error strings or filenames.
    pub fn export(&self, scan: Option<&Scan>) -> Result<Vec<u8>> {
        let f = self.features;
        Ok(serde_json::to_vec_pretty(&serde_json::json!({
            "version":VERSION,"platform":"Windows 11 24H2+ x64","verified_package":true,
            "dx12":f[0],"tpm2":f[5],"hello":f[6],"probe":self.measured,
            "primary_hdr":self.measured.then_some(f[4]),
            "av1":LABELS.into_iter().zip(self.rates).map(|(label,[send,receive])|
                serde_json::json!({"mode":label,"encode_max":fps(send),"decode_max":fps(receive)})).collect::<Vec<_>>(),
            "checked_files":scan.map(|s|s.checked),"mismatches":scan.map(|s|s.issues.len())
        }))?)
    }
}

#[derive(Default)]
pub struct Scan {
    pub state: Option<State>,
    pub checked: usize,
    pub issues: Vec<(&'static str, bool)>,
}
impl Scan {
    pub fn check(root: &Path, portable: bool, report: &Report) -> Result<Self> {
        let Some(state) = setup::check_path(root, portable, report.space)? else {
            return Ok(Self::default());
        };
        let mut scan = Self::default();
        if state.current.version == VERSION {
            ensure!(
                report
                    .slot
                    .as_ref()
                    .is_some_and(|s| s.same_files(&state.current)),
                "Verze má jiný obsah. Použij původní instalátor. / Different build. Use the original installer."
            );
            let version = state.active_dir(root);
            for dir in [
                root.join("versions"),
                version.clone(),
                version.join("media"),
            ] {
                if dir.try_exists()? {
                    plain(&dir, true)?;
                }
            }
            for (name, hash) in &report.hashes {
                let file = match *name {
                    "launcher" => root.join(APP),
                    engine::CACHE => root.join(engine::CACHE),
                    _ => version.join(name),
                };
                let missing = !file.try_exists()?;
                if !missing {
                    plain(&file, false)?;
                }
                if missing || !read_file(&file, LIMIT as u64).is_ok_and(|data| sha(&data) == *hash)
                {
                    scan.issues.push((name, missing));
                }
                scan.checked += 1;
            }
        } else {
            ensure!(
                report.can_upgrade,
                "Tato verze již byla na účtu nainstalována. / Version already installed for this account."
            );
            state.checked_app(root).context("Nejprve oprav stávající verzi jejím instalátorem. / Repair the current version first.")?;
        }
        scan.state = Some(state);
        Ok(scan)
    }
}

pub fn client(root: &Path, state: &State, request: bool) -> i32 {
    let path = state.active_dir(root).join(APP);
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe { bue_client(wide.as_ptr(), request.into()) }
}
pub fn busy(root: &Path, state: &State) -> bool {
    check_busy(root, state).unwrap_or(true)
}
pub fn check_busy(root: &Path, state: &State) -> Result<bool> {
    if client(root, state, false) != 0 {
        return Ok(true);
    }
    let lock = root.join("engine.lock");
    if !lock.try_exists()? {
        return Ok(false);
    }
    plain(&lock, false)?;
    let handle = fs::OpenOptions::new().read(true).write(true).open(lock)?;
    match handle.try_lock() {
        Ok(()) => Ok(false),
        Err(fs::TryLockError::WouldBlock) => Ok(true),
        Err(fs::TryLockError::Error(e)) => Err(e.into()),
    }
}
