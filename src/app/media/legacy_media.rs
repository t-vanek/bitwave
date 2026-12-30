//! Read-only compatibility with old signed references. Nothing is fetched.
use super::Line;

pub(in crate::app) struct Legacy<'a> {
    header: &'a str,
    label: &'static str,
}

impl Legacy<'_> {
    pub(in crate::app) fn label(&self) -> &'static str {
        self.label
    }

    // Only an explicit edit changes the caption. Preserve the signed reference
    // exactly, including its type and ID, in the new revision.
    pub(in crate::app) fn message(&self, caption: &str) -> String {
        if caption.trim().is_empty() {
            self.header.to_owned()
        } else {
            format!("{}\n{caption}", self.header)
        }
    }
}

pub(in crate::app) fn parse(text: &str) -> Option<(Legacy<'_>, &str)> {
    let (header, caption) = text.split_once('\n').unwrap_or((text, ""));
    let (kind, slug) = header.strip_prefix("KLIPY · ")?.split_once(" · ")?;
    if !(1..=256).contains(&slug.len())
        || !slug
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        return None;
    }
    let label = match kind {
        "GIF" => "GIF · původní zpráva",
        "Mem" => "Mem · původní zpráva",
        "Samolepka" => "Samolepka · původní zpráva",
        _ => return None,
    };
    Some((Legacy { header, label }, caption))
}

impl Line {
    pub(in crate::app) fn legacy_media(&self) -> Option<(Legacy<'_>, &str)> {
        let m = self.meta.as_ref()?;
        if m.details.deleted
            || m.details.file.is_some()
            || m.details.missing_image
            || m.image.is_some()
        {
            return None;
        }
        parse(&self.body)
    }
}

#[test]
fn old_media_never_exposes_the_slug_in_the_label_or_rewrites_history() {
    for kind in ["GIF", "Mem", "Samolepka"] {
        let text = format!("KLIPY · {kind} · old--123\nDobrý den!\nAhoj");
        let (old, caption) = parse(&text).unwrap();
        assert_eq!(caption, "Dobrý den!\nAhoj");
        assert!(!old.label().contains("123"));
        assert_eq!(old.message(caption), text);
        assert_eq!(old.message(""), format!("KLIPY · {kind} · old--123"));
    }
    assert!(parse("KLIPY · GIF · https://example.com").is_none());
}
