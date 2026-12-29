//! Detect text that the spelling engine should leave alone. All offsets are
//! bytes of the original draft, including decomposed accents and emoji.
use super::*;

fn command(line: &str) -> bool {
    let trimmed = line.trim_start();
    let first = trimmed
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        first.as_str(),
        "git"
            | "let"
            | "const"
            | "var"
            | "fn"
            | "def"
            | "struct"
            | "enum"
            | "class"
            | "impl"
            | "function"
            | "import"
            | "export"
            | "interface"
            | "public"
            | "private"
            | "static"
            | "pub"
            | "cargo"
            | "rustc"
            | "npm"
            | "npx"
            | "pnpm"
            | "yarn"
            | "pip"
            | "python"
            | "python3"
            | "node"
            | "dotnet"
            | "docker"
            | "kubectl"
            | "curl"
            | "wget"
            | "pwsh"
            | "powershell"
            | "cmd"
            | "cmd.exe"
            | "ssh"
            | "sudo"
            | "bash"
            | "cd"
            | "mkdir"
            | "winget"
            | "ssh-keygen"
            | "choco"
            | "cmake"
            | "make"
            | "rm"
            | "cp"
            | "mv"
            | "sh"
            | "dir"
            | "echo"
            | "pip3"
            | "ffmpeg"
    ) || trimmed.starts_with("$ ")
        || trimmed.starts_with("PS ")
        || trimmed.starts_with("./")
        || trimmed.starts_with(".\\")
        || first.split_once('-').is_some_and(|(verb, object)| {
            matches!(
                verb,
                "get"
                    | "set"
                    | "remove"
                    | "new"
                    | "test"
                    | "start"
                    | "stop"
                    | "invoke"
                    | "add"
                    | "copy"
                    | "move"
                    | "write"
                    | "read"
                    | "import"
                    | "export"
                    | "install"
                    | "update"
                    | "select"
            ) && !object.is_empty()
        })
}

fn address(s: &str) -> bool {
    // A bare relative file path (src/name) is just as sensitive to edits
    // as a URL. Never rewrite a slash-separated token.
    if s.contains(['/', '\\']) || s.starts_with("mailto:") || s.contains('@') && !s.starts_with('@')
    {
        return true;
    }
    let host = s
        .split(['/', '?', '#', ':'])
        .next()
        .unwrap_or("")
        .trim_end_matches(['.', ',', ';', ')', ']', '!', '>']);
    if host.eq_ignore_ascii_case("localhost") && host.len() < s.len() {
        return true;
    }
    let Some((head, tld)) = host.rsplit_once('.') else {
        return false;
    };
    head.split('.').all(|label| {
        !label.is_empty()
            && label
                .chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
    }) && (tld.len() >= 2 && (tld.chars().all(char::is_alphabetic) || tld.starts_with("xn--"))
        || host.parse::<std::net::Ipv4Addr>().is_ok())
}

pub(super) fn protected(text: &str, opt: Options) -> Vec<bool> {
    let mut skip = vec![false; text.len()];
    let code = opt.skip_code;
    let links = opt.skip_links;
    if (code || links)
        && (text.contains(['`', '~', '<'])
            || text.contains("](")
            || text.contains("    ")
            || text.contains('\t'))
    {
        use pulldown_cmark::{Event as Md, Tag};
        for (event, span) in rich::parse(text).into_offset_iter() {
            match event {
                Md::Code(_) | Md::Start(Tag::CodeBlock(_)) | Md::Html(_) | Md::InlineHtml(_)
                    if code =>
                {
                    skip[span].fill(true)
                }
                Md::Start(Tag::Link { .. } | Tag::Image { .. }) if links => {
                    if let Some(i) = text[span.clone()].rfind("](") {
                        skip[span.start + i + 1..span.end].fill(true);
                    }
                }
                _ => {}
            }
        }
    }
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let end = start + line.len();
        if code {
            if command(line) || !import::language(line).is_empty() {
                skip[start..end].fill(true);
            } else if let Some((i, _)) = line
                .match_indices('`')
                .find(|(i, _)| !skip[start + *i] && !line[..*i].ends_with('\\'))
            {
                skip[start + i..end].fill(true);
            }
        }
        if links {
            // Quoted Windows paths can contain spaces. Also cover unfinished
            // paths and link destinations while the user is still typing.
            for quote in ['"', '\''] {
                if !line.contains(quote) {
                    continue;
                }
                let mut inside = None;
                for (i, _) in line.match_indices(quote) {
                    if let Some(left) = inside.take() {
                        let part = &line[left..i];
                        if address(part) {
                            skip[start + left..start + i].fill(true);
                        }
                    } else {
                        inside = Some(i + 1)
                    }
                }
                if let Some(left) = inside
                    && address(&line[left..])
                {
                    skip[start + left..end].fill(true);
                }
            }
            if let Some((i, tail)) = line.rsplit_once("](")
                && !tail.contains(')')
            {
                skip[start + i.len() + 2..end].fill(true);
            }
        }
        start = end;
    }
    let mut start = 0;
    for part in text.split_inclusive(char::is_whitespace) {
        let s = part.trim_matches(|c: char| c.is_whitespace() || "(<[{\"'„*".contains(c));
        // Preserve the label in [text](url), bypass only the destination.
        let s = s.split_once("](").map_or(s, |(label, _)| label);
        if (links && address(s)) || (opt.skip_names && s.starts_with('@')) {
            skip[start..start + part.len()].fill(true);
        }
        start += part.len();
    }
    skip
}
