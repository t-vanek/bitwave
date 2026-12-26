use super::*;
use crypto::{COMMIT, DEVICE, RESCUE, combine, open_key};

const FORMAT: &[u8] = b"BitWave/vault/1\0";

#[derive(Serialize, Deserialize)]
pub(super) struct Header {
    id: [u8; 16],
    tpm: Vec<u8>,
    hello: Vec<u8>,
    device: Vec<u8>,
    recovery: Vec<u8>,
    pub(super) pending: bool,
    auth: Vec<u8>,
}

impl Header {
    pub(super) fn load(dir: &Path) -> Result<Self> {
        let file = dir.join(HEADER);
        ensure!(
            file.metadata()?.len() <= 8192,
            "Neplatná velikost hlavičky úložiště."
        );
        let bytes = dpapi(&fs::read(file)?, false)?;
        let bytes = bytes
            .strip_prefix(FORMAT)
            .context("Neznámá verze ochrany dat.")?;
        let (h, rest) = postcard::take_from_bytes::<Self>(bytes)?;
        ensure!(
            rest.is_empty()
                && h.tpm.len() == 256
                && h.hello.len() == 256
                && h.device.len() == 32 + OVERHEAD
                && h.recovery.len() == 32 + OVERHEAD
                && h.auth.len() == OVERHEAD,
            "Poškozené nastavení šifrování."
        );
        Ok(h)
    }
    fn auth_data(&self) -> Result<Vec<u8>> {
        Ok(postcard::to_allocvec(&(
            FORMAT,
            self.id,
            &self.tpm,
            &self.hello,
            &self.device,
            &self.recovery,
            self.pending,
        ))?)
    }
    fn authenticate(&mut self, master: &Key) -> Result<()> {
        self.auth = seal(master, COMMIT, &self.auth_data()?, &[])?;
        Ok(())
    }
    fn validate(&self, key: &Key) -> Result<()> {
        ensure!(open(key, COMMIT, &self.auth_data()?, &self.auth)?.is_empty());
        Ok(())
    }
    pub(super) fn recover(&self, code: &Key) -> Result<Key> {
        let key = open_key(code, RESCUE, &self.id, &self.recovery)?;
        self.validate(&key)?;
        Ok(key)
    }
    pub(super) fn unlock(&self, owner: isize, progress: &Progress) -> Result<Key> {
        let t = tpm::unwrap(&self.id, &self.tpm)?;
        progress.check()?;
        let h = hello::unwrap(owner, &self.id, &self.hello)?;
        progress.check()?;
        self.unseal(&t, &h)
    }
    fn unseal(&self, t: &Key, h: &Key) -> Result<Key> {
        let combined = combine(&self.id, t, h)?;
        let key = open_key(&combined, DEVICE, &self.id, &self.device)?;
        self.validate(&key)?;
        Ok(key)
    }
    fn store(&self, dir: &Path) -> Result<()> {
        let mut data = FORMAT.to_vec();
        data.extend(postcard::to_allocvec(self)?);
        save_bootstrap(&dir.join(HEADER), &data)
    }
    pub(super) fn complete(&mut self, dir: &Path, key: &Key) -> Result<()> {
        self.pending = false;
        self.authenticate(key)?;
        self.store(dir)?;
        Self::load(dir)?.validate(key)
    }
    pub(super) fn retire(&self) {
        let _ = hello::remove(&self.id);
        let _ = tpm::remove(&self.id);
    }
    pub(super) fn pair(
        dir: &Path,
        owner: isize,
        code: &Key,
        key: &Key,
        pending: bool,
        progress: &Progress,
    ) -> Result<Self> {
        let id = rand::random();
        let t = Zeroizing::new(rand::random());
        let h = Zeroizing::new(rand::random());
        progress.check()?;
        let tpm = tpm::create(&id, &t)?;
        let hello = progress
            .check()
            .and_then(|_| hello::create(owner, &id, &h))
            .inspect_err(|_| {
                let _ = tpm::remove(&id);
            })?;
        let mut header = Self {
            id,
            tpm,
            hello,
            device: vec![],
            recovery: vec![],
            pending,
            auth: vec![],
        };
        let mut commit = || -> Result<()> {
            progress.check()?;
            header.wrap(key, code, &t, &h)?;
            header.store(dir)
        };
        // Clean up ONLY before publication. A read-back error may leave the
        // new header as the sole valid on-disk binding.
        if let Err(e) = commit() {
            header.retire();
            return Err(e);
        }
        let saved = Self::load(dir)?;
        saved.validate(key)?;
        ensure!(saved.id == id && saved.pending == pending);
        Ok(saved)
    }
    fn wrap(&mut self, key: &Key, code: &Key, t: &Key, h: &Key) -> Result<()> {
        self.device = seal(&*combine(&self.id, t, h)?, DEVICE, &self.id, &key[..])?;
        self.recovery = seal(code, RESCUE, &self.id, &key[..])?;
        self.authenticate(key)?;
        ensure!(self.unseal(t, h)? == *key && self.recover(code)? == *key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rebind_preserves_files_and_replaces_the_device_keys_atomically() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let data = root.join("rooms.dpapi");
        fs::write(&data, dpapi(b"test room", true)?)?;
        let code = Zeroizing::new(rand::random());
        let master = Zeroizing::new(rand::random());
        let t1 = Zeroizing::new(rand::random());
        let h1 = Zeroizing::new(rand::random());
        let mut old = Header {
            id: rand::random(),
            tpm: vec![1; 256],
            hello: vec![2; 256],
            device: vec![],
            recovery: vec![],
            pending: true,
            auth: vec![],
        };
        old.wrap(&master, &code, &t1, &h1)?;
        old.store(root)?;
        assert_eq!(inspect(root)?, Status::Migrating);
        save_bootstrap(&root.join(MARKER), ENABLED)?;
        convert(root, &master, &Progress::default())?;
        old.complete(root, &master)?;
        let prior = fs::read(&data)?;
        let restored = Header::load(root)?.recover(&code)?;
        let new_t = Zeroizing::new(rand::random());
        let new_h = Zeroizing::new(rand::random());
        let mut new = Header {
            id: rand::random(),
            tpm: vec![3; 256],
            hello: vec![4; 256],
            device: vec![],
            recovery: vec![],
            pending: false,
            auth: vec![],
        };
        new.wrap(&restored, &code, &new_t, &new_h)?;
        durable::FAIL_RENAME.set(Some("dpapi"));
        assert!(new.store(root).is_err());
        assert!(Header::load(root)?.unseal(&t1, &h1)? == master);
        new.store(root)?;
        let active = Header::load(root)?;
        assert_eq!(inspect(root)?, Status::Active);
        assert!(active.unseal(&t1, &h1).is_err());
        assert!(active.recover(&code)? == master);
        activate(active.unseal(&new_t, &new_h)?);
        assert_eq!(fs::read(&data)?, prior);
        assert_eq!(protect(&prior, false)?, b"test room");
        lock();
        Ok(())
    }
    #[test]
    fn both_device_shares_or_exact_recovery_code_and_authenticated_header() -> Result<()> {
        let mut h = Header {
            id: [1; 16],
            tpm: vec![2; 256],
            hello: vec![3; 256],
            device: vec![],
            recovery: vec![],
            pending: true,
            auth: vec![],
        };
        let (master, code, t, p) = (
            Zeroizing::new([1; 32]),
            Zeroizing::new([2; 32]),
            Zeroizing::new([3; 32]),
            Zeroizing::new([4; 32]),
        );
        h.wrap(&master, &code, &t, &p)?;
        let tmp = tempfile::tempdir()?;
        h.store(tmp.path())?;
        let mut saved = Header::load(tmp.path())?;
        assert!(saved.unseal(&t, &Key::default()).is_err());
        assert!(saved.unseal(&Key::default(), &p).is_err());
        assert!(saved.recover(&Key::default()).is_err());
        assert!(saved.recover(&code)? == master);
        saved.pending = false;
        assert!(saved.unseal(&t, &p).is_err());
        saved.pending = true;
        saved.complete(tmp.path(), &master)?;
        let mut saved = Header::load(tmp.path())?;
        assert!(!saved.pending && saved.unseal(&t, &p)? == master);
        saved.tpm[2] ^= 1;
        assert!(saved.recover(&code).is_err());
        Ok(())
    }
}

#[cfg(test)]
#[test]
#[ignore = "interactive Windows Hello enrollment in an isolated profile, requires a human"]
fn interactive_device_enrollment() -> Result<()> {
    use std::{ptr, thread, time::Duration};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    ensure!(std::env::var("BITWAVE_INTERACTIVE_TEST").as_deref() == Ok("1"));
    let owner = unsafe {
        CreateWindowExW(
            0,
            windows_sys::w!("Static"),
            windows_sys::w!("BitWave     ·     Test TPM 2.0 a Windows Hello"),
            WS_VISIBLE | WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            480,
            100,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        )
    };
    ensure!(!owner.is_null());
    let hwnd = owner as isize;
    let worker = thread::spawn(move || -> Result<()> {
        let dir = tempfile::tempdir()?;
        let key = Zeroizing::new(rand::random());
        let code = Zeroizing::new(rand::random());
        let h = Header::pair(dir.path(), hwnd, &code, &key, true, &Progress::default())?;
        let outcome = (|| -> Result<()> {
            let read = Header::load(dir.path())?;
            ensure!(read.recover(&code)? == key);
            ensure!(tpm::unwrap(&h.id, &h.tpm).is_ok());
            println!("TPM and Hello enrollment verified, temporary header recovered.");
            Ok(())
        })();
        let hello = hello::remove(&h.id);
        let tpm = tpm::remove(&h.id);
        hello?;
        tpm?;
        println!("Both temporary keys removed.");
        outcome
    });
    while !worker.is_finished() {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        thread::sleep(Duration::from_millis(12));
    }
    unsafe { DestroyWindow(owner) };
    worker
        .join()
        .map_err(|_| anyhow!("Test ověření byl přerušen."))?
}
