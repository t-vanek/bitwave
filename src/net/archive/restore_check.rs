//! Test a portable backup with a fresh application profile and empty key cache.
use super::*;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub records: usize,
    pub events: usize,
    pub permanent: usize,
    pub fingerprint: String,
}

pub(super) fn receipt(room: Hash, entries: &[Entry], graph: &dag::Graph) -> Result<Receipt> {
    let mut sha = ring::digest::Context::new(&ring::digest::SHA256);
    sha.update(b"BitWave/room-receipt/1\0");
    let frozen = graph.freeze(room);
    sha.update(&digest(&postcard::to_allocvec(&frozen.state)?));
    sha.update(&digest(&graph.names.encode()?));
    for n in frozen.proof {
        sha.update(&n.id());
    }
    sha.update(&(entries.len() as u64).to_le_bytes());
    for e in entries {
        let bytes = e.bytes()?;
        let b = Bundle::parse(&room, &bytes)?;
        ensure!(
            e.id == b.doc.id
                && e.hash == digest(&bytes)
                && e.document == digest(b.raw)
                && e.stamp == b.doc.message.stamp
                && e.author == b.doc.message.author
                && e.deleted == b.doc.revision.deleted,
            "Nesouhlasí obsah zprávy."
        );
        sha.update(&e.id);
        sha.update(&e.hash);
    }
    Ok(Receipt {
        records: entries.len(),
        events: graph.len(),
        permanent: graph.groups.permanent(),
        fingerprint: B64.encode(sha.finish().as_ref()),
    })
}

impl Receipt {
    pub(super) fn with_settings(mut self, data: &[u8]) -> Self {
        if !data.is_empty() {
            self.fingerprint = B64.encode(digest(
                &[
                    b"BitWave/room-receipt/2\0".as_slice(),
                    self.fingerprint.as_bytes(),
                    &digest(data),
                ]
                .concat(),
            ));
        }
        self
    }
}
pub(super) fn inspect(file: &Path, ticket: &Ticket) -> Result<Receipt> {
    let room = scope(ticket);
    let data = custom::snapshot(ticket, &custom::alongside(ticket, file))?;
    let (_, rows, graph) = load(file, &room)?;
    Ok(receipt(room, &rows, &graph)?.with_settings(&data))
}

const PREFIX: &str = "bitwave-check-";
pub fn verify(file: &Path, password: &str) -> Result<Receipt> {
    verify_with(&std::env::current_exe()?, file, password)
}
pub(super) fn verify_with(exe: &Path, file: &Path, password: &str) -> Result<Receipt> {
    ensure!((12..=256).contains(&password.chars().count()));
    let temp = tempfile::Builder::new().prefix(PREFIX).tempdir()?;
    let file = file.canonicalize()?;
    let run = |reopen: bool| -> Result<Receipt> {
        let mut cmd = Command::new(exe);
        cmd.arg("--verify-room-copy");
        if !reopen {
            cmd.arg(&file);
        }
        let mut child = cmd
            .current_dir(temp.path())
            .env("LOCALAPPDATA", temp.path())
            .creation_flags(0x0800_0000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut pipe = child.stdin.take().context("Chybí vstup ověření.")?;
        let write = if reopen {
            Ok(())
        } else {
            pipe.write_all(password.as_bytes())
        };
        drop(pipe);
        let output = child.wait_with_output()?;
        write?;
        ensure!(output.status.success(), "Zkušební obnova byla přerušena.");
        let result = postcard::from_bytes::<std::result::Result<Receipt, String>>(&output.stdout)
            .context("Chybí výsledek zkušební obnovy.")?;
        result.map_err(anyhow::Error::msg)
    };
    let restored = run(false)?;
    let checked = run(true)?;
    ensure!(restored == checked, "Po restartu se změnil otisk historie.");
    temp.close().context("Nelze odstranit dočasnou kopii.")?;
    Ok(checked)
}

fn child() -> Result<Receipt> {
    let root = std::env::current_dir()?;
    ensure!(
        root.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|s| s.starts_with(PREFIX))
            && std::env::var_os("LOCALAPPDATA").map(PathBuf::from).as_ref() == Some(&root)
    );
    if let Some(file) = std::env::args_os().nth(2) {
        ensure!(!crate::vault::root()?.try_exists()?);
        let mut password = Zeroizing::new(Vec::new());
        std::io::stdin().take(1025).read_to_end(&mut password)?;
        ensure!(password.len() <= 1024);
        return import(
            Path::new(&file),
            std::str::from_utf8(&password)?,
            &mut history::History::load(),
        );
    }
    let h = history::History::load();
    ensure!(
        h.error.is_none() && h.entries.len() == 1 && h.entries[0].auto.is_none(),
        "Seznam místností nelze znovu načíst."
    );
    let ticket = parse_ticket(&h.entries[0].code)?;
    inspect(&path(&ticket).context("Chybí cesta k místnosti.")?, &ticket)
}

pub fn verify_child() -> i32 {
    let result = child().map_err(|e| format!("{e:#}"));
    if let Ok(bytes) = postcard::to_allocvec(&result)
        && std::io::stdout().write_all(&bytes).is_ok()
    {
        0
    } else {
        1
    }
}
