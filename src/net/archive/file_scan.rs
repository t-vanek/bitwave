//! Bounded, local-only offer discovery. A page may be empty even when
//! earlier offers remain. Only the UI can request the next batch.
use super::*;
use crate::files::{LEGACY_MAGIC, MAGIC};

pub(crate) struct FileScan {
    pub before: Option<Cursor>,
    pub reply: std::sync::mpsc::Sender<Result<FilePage, String>>,
}

pub(crate) struct FilePage {
    /// Newest first, regardless of the current chat viewport.
    pub posts: Vec<Post>,
    /// Exclusive boundary in the original history, including skipped rows.
    pub next: Option<Cursor>,
}

const SCAN_ROWS: usize = 128;

struct FileSelection {
    scope: Hash,
    me: EndpointId,
    legacy: Option<EndpointId>,
    rows: Snapshot,
    next: Option<Cursor>,
}

impl Archive {
    pub fn scan_files(&self, scan: FileScan,board:&custom::Board) {
        let mut selection = self.select_files(scan.before);
        selection.rows.retain(|e|!board.hidden(*e.author.as_bytes(),e.id));
        tokio::task::spawn_blocking(move || {
            let result = selection
                .read()
                .map_err(|e| format!("Nabídky souborů se nepodařilo ověřit. {e}"));
            if scan.reply.send(result).is_ok() {
                crate::wake_background();
            }
        });
    }

    fn select_files(&self, before: Option<Cursor>) -> FileSelection {
        let end = before.map_or(self.entries.len(), |cursor| {
            self.entries
                .partition_point(|entry| entry.cursor() < cursor)
        });
        let mut start = end;
        let mut rows = Vec::new();
        let mut bytes = 0;
        for entry in self.entries[..end].iter().rev().take(SCAN_ROWS) {
            // Offers always carry a V4 proof. Skip image bodies (including
            // detached images) in the index, before touching any disk object.
            if entry.deleted
                || entry.meta.node.is_none()
                || entry.meta.image != 0
                || entry.meta.missing
                || self.graph.stale(entry.author, entry.id, FILE_STOPPED - 1)
            {
                start -= 1;
                continue;
            }
            if !rows.is_empty() && bytes + entry.size > PAGE_BYTES {
                break;
            }
            start -= 1;
            bytes += entry.size;
            rows.push(entry.clone());
        }
        FileSelection {
            scope: self.scope,
            me: self.secret.public(),
            legacy: self.legacy.as_ref().map(hybrid::Signer::public),
            rows,
            next: (start > 0).then(|| self.entries[start].cursor()),
        }
    }
}

impl FileSelection {
    fn read(self) -> Result<FilePage> {
        let mut posts = Vec::new();
        let mut next = self.next;
        let mut rows = self.rows.into_iter().peekable();
        while let Some(entry) = rows.next() {
            let bytes = entry.bytes()?;
            // The nonce is stored verbatim in both versions, even in a
            // reaction bundle. This is only a negative prefilter. A match
            // always goes through normal signature and document checks.
            if !bytes
                .windows(MAGIC.len())
                .any(|w| w == MAGIC || w == LEGACY_MAGIC || w == crate::files::MARKDOWN_MAGIC)
            {
                continue;
            }
            let post = entry.post_from(&self.scope, self.me, self.legacy, &bytes)?;
            if post.details.file.is_none() {
                continue;
            }
            posts.push(post);
            if posts.len() == PAGE && rows.peek().is_some() {
                next = Some(entry.cursor());
                break;
            }
        }
        Ok(FilePage { posts, next })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::{Meta, Validity};

    fn offer(a: &mut Archive, validity: Validity, stamp: u64) -> Result<Frame> {
        let text = Meta {
            validity,
            name: "Soubory.zip".into(),
            size: 12,
            hash: [1; 32],
            token: rand::random(),
            root: [2; 32],
        }
        .encode("Popis")?;
        let mut nonce: [u8; 16] = rand::random();
        let magic = if validity == Validity::Legacy {
            LEGACY_MAGIC
        } else {
            MAGIC
        };
        nonce[..4].copy_from_slice(&magic);
        let message = Message {
            author: a.secret.public(),
            stamp,
            nonce,
            name: "Eva",
            text: &text,
            image: &[],
        };
        a.prepare_document(message, Revision::default())
    }

    #[test]
    fn file_pages_cross_chat_window_and_keep_distinct_offers_on_disk() -> Result<()> {
        let ticket = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&ticket);
        let stamp = now() - 1000;
        let mut expected = Vec::new();
        // Deliberately use the same filename and timestamp at the page boundary.
        for n in 0..PAGE + 3 {
            let validity = match n {
                0 => Validity::Legacy,
                1 => Validity::Until(stamp),
                _ => Validity::Original,
            };
            let raw = offer(&mut a, validity, stamp)?;
            let id = a.insert(raw, Origin::Local)?.unwrap().details.id;
            expected.push((id, validity));
        }
        let vote = a.toggle(expected[0].0, PIN)?;
        a.react(&vote, a.public())?;
        let photo = a.create("Eva", "BWF2", &crate::picture::fixture(true), None)?;
        a.insert(photo, Origin::Local)?;
        for _ in 0..PAGE {
            let text = a.create("Eva", "BWF1 BWF2", &[], None)?;
            a.insert(text, Origin::Local)?;
        }

        let dir = tempfile::tempdir()?;
        let path = dir.path().join("archive");
        segments::write_checkpoint(
            &path,
            &a.entries,
            a.graph.freeze(a.scope),
            &mut content::Files::default(),
            &a.secret,
        )?;
        let (_, entries, graph) = load(&path, &a.scope)?;
        a.graph = graph;
        let latest = a.install_records(entries)?;
        assert!(latest.iter().all(|p| p.details.file.is_none()));
        let selection = a.select_files(None);
        assert!(selection.rows.iter().all(|e| e.meta.image == 0));
        let first = selection.read()?;
        assert_eq!(first.posts.len(), PAGE);
        assert!(first.next.is_some());
        let second = a.select_files(first.next).read()?;
        assert!(second.next.is_none());
        let actual: Vec<_> = first
            .posts
            .into_iter()
            .chain(second.posts)
            .map(|p| {
                assert!(p.mine && p.image.is_none() && p.body == "Popis");
                let file = p.details.file.as_ref().unwrap();
                if file.validity == Validity::Legacy {
                    assert_eq!(p.details.pin(), Some(true));
                }
                (p.details.id, file.validity)
            })
            .collect();
        expected.sort_by_key(|row| std::cmp::Reverse(row.0));
        assert_eq!(actual, expected);
        Ok(())
    }

    #[test]
    fn file_scan_excludes_deletions_and_withdrawals_even_before_the_new_body() -> Result<()> {
        let ticket = Ticket(rand::random(), Route::Dht);
        let mut a = Archive::new(&ticket);
        let mut b = Archive::new(&ticket);
        for deleting in [false, true] {
            let raw = offer(&mut a, Validity::Original, now())?;
            let id = a.insert(raw.clone(), Origin::Local)?.unwrap().details.id;
            b.insert(raw, Origin::History)?;
            let update = if deleting {
                a.revise(id, None)?
            } else {
                a.stop_sharing(id)?
            };
            a.insert(update, Origin::Local)?;
        }
        assert!(a.select_files(None).read()?.posts.is_empty());
        assert_eq!(b.select_files(None).read()?.posts.len(), 2);
        for node in a.graph.snapshot() {
            b.graph.receive(&b.scope, (*node).clone())?;
        }
        assert!(b.select_files(None).read()?.posts.is_empty());
        Ok(())
    }
}
