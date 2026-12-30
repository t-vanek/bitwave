//! Profile layout shared by vault migration and the per-user uninstaller.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Item {
    Root,
    Keys,
    Membership,
    Attachments,
    GifCache,
    FileRoom,
    Chat,
    Import,
    Scratch,
    Dag,
    Posts,
    Blob,
    WriterLock,
}

fn attachment_key(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Item {
    pub(super) fn child(self, name: &str, directory: bool) -> Option<Self> {
        use Item::*;
        let name = name.to_ascii_lowercase();
        let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, ""));
        match self {
            Root => match name.as_str() {
                "wallet.dpapi" | "rooms.dpapi" | "rooms.drafts" | "rooms.tabs"
                | "rooms.ambience" | "rooms.folders" | "rooms.favorites" | "rooms.read"
                | "tcp-relays.dpapi" | "klipy.dpapi" | "spelling.dpapi" | "compose.dpapi" => {
                    Some(Blob)
                }
                "epochs" | "identity-keys" | "friends" => Some(Keys),
                "attachments" => Some(Attachments),
                "gif-cache" if directory => Some(GifCache),
                "chat" => Some(Chat),
                "membership" if directory => Some(Membership),
                _ => None,
            },
            GifCache
                if !directory
                    && ext == "dpapi"
                    && (stem == "index"
                        || (stem.len() == 2
                            && stem.bytes().all(|c| c.is_ascii_digit())
                            && stem < "16")) =>
            {
                Some(Blob)
            }
            Keys if ext == "dpapi" => Some(Blob),
            Membership if !directory && matches!(ext,"members"|"authority"|"quorum-pending"|"register-pending") && stem.len()==43
                && stem.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c,b'-'|b'_')) => Some(Blob),
            Membership if !directory && ext=="owner-lock" && stem.len()==43 => Some(WriterLock),
            Attachments if attachment_key(&name) => Some(FileRoom),
            FileRoom if ext == "dpapi" && attachment_key(stem) => Some(Blob),
            Dag if matches!(ext, "idx" | "seg" | "ml32") => Some(Blob),
            Posts if matches!(ext, "body" | "ref" | "list") => Some(Blob),
            Chat if ext == "importing" => Some(Import),
            // Backup restore stages files in a private tempfile directory
            // before publishing the durable *.importing journal.
            Chat if directory && name.starts_with(".tmp") => Some(Import),
            Chat if ext.starts_with("work-") => Some(Scratch),
            Import if name == "manifest" => Some(Blob),
            Import if stem != "restore" => None,
            Scratch if stem != "next" => None,
            Chat | Scratch | Import => match ext {
                "dpapi" | "mirror" | "pin" | "pin2" | "resume" | "prune" | "scratch"
                | "savings" | "custom" | "moderation" => Some(Blob),
                "dag" => Some(Dag),
                "posts" => Some(Posts),
                "dirty" => Some(WriterLock),
                _ => None,
            },
            _ => None,
        }
    }
}
