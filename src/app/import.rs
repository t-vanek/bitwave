//! Import a bounded clipboard fragment as editable Markdown. No browser, URLs
//! or embedded objects are loaded. Unsupported content falls back to Unicode.
use scraper::{ElementRef, Html};

pub(super) fn safe_url(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && url.len() <= 2048
        && !url.chars().any(|c| {
            c.is_control() || c.is_whitespace() || matches!(c, '<' | '>' | '\\' | '"' | '(' | ')')
        })
}

pub(super) fn fence(raw: &str, lang: &str) -> String {
    let mark = "`".repeat(3.max(raw.split(|c| c != '`').map(str::len).max().unwrap_or(0) + 1));
    format!("{mark}{lang}\n{raw}\n{mark}")
}

pub(super) fn language(raw: &str) -> &'static str {
    let s = raw.trim_start();
    if s.starts_with("```") || s.starts_with("~~~") {
        return "";
    }
    if s.starts_with("fn ")
        || s.starts_with("pub fn ")
        || s.starts_with("use std::")
        || s.starts_with("async fn ")
        || s.starts_with("let mut ")
        || s.starts_with("println!(")
    {
        "rust"
    } else if s.starts_with("def ")
        || s.starts_with("from ") && s.contains(" import ")
        || s.starts_with("import ") && s.contains("\ndef ")
    {
        "python"
    } else if s.starts_with("using System") || s.contains("Console.WriteLine(") {
        "csharp"
    } else if s.starts_with("#include ") {
        "cpp"
    } else if s.starts_with("#!/bin/") || s.starts_with("#!/usr/bin/env bash") {
        "bash"
    } else if s.starts_with("<!DOCTYPE html") || s.starts_with("<html") {
        "html"
    } else if s.starts_with("package ") && s.contains("func ") {
        "go"
    } else if s.starts_with("public class ") || s.starts_with("import java.") {
        "java"
    } else if s.starts_with("interface ") || s.starts_with("export type ") {
        "typescript"
    } else if s.starts_with("console.log(")
        || s.starts_with("function ")
        || s.starts_with("const ") && s.contains("=>")
    {
        "javascript"
    } else if s.starts_with("SELECT ") && s.contains("FROM ") {
        "sql"
    } else if s.starts_with("$env:") || s.starts_with("Get-ChildItem ") {
        "powershell"
    } else if (s.starts_with('{') || s.starts_with('['))
        && serde_json::from_str::<serde_json::Value>(s).is_ok()
    {
        "json"
    } else {
        ""
    }
}

fn table(rows: &[Vec<String>]) -> Option<String> {
    let n = rows.iter().map(Vec::len).max()?;
    if n == 0 || n > 32 || rows.len() * n > 1024 {
        return None;
    }
    let mut out = String::new();
    for (i, row) in rows.iter().enumerate() {
        out.push('|');
        for j in 0..n {
            out.push(' ');
            if let Some(cell) = row.get(j) {
                out.push_str(&cell.trim().replace('|', "\\|").replace(['\n', '\r'], " "));
            }
            out.push_str(" |");
        }
        out.push('\n');
        if i == 0 {
            out.push('|');
            out.push_str(&" --- |".repeat(n));
            out.push('\n');
        }
    }
    out.pop();
    Some(out)
}
pub(super) fn grid(raw: &str) -> Option<String> {
    if raw.lines().count() < 2 || raw.contains("```") {
        return None;
    }
    for sep in ['\t', ';', '|', ','] {
        let first = raw.lines().next()?;
        if !first.contains(sep) {
            continue;
        }
        let mut rows = Vec::new();
        let mut width = 0;
        for line in raw.lines() {
            let line = if sep == '|' {
                line.trim().trim_matches('|')
            } else {
                line
            };
            let mut cells = Vec::new();
            let mut s = String::new();
            let mut quoted = false;
            let mut chars = line.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '"' && quoted && chars.peek() == Some(&'"') {
                    chars.next();
                    s.push('"')
                } else if c == '"' && (quoted || s.is_empty()) {
                    quoted = !quoted
                } else if c == sep && !quoted {
                    cells.push(std::mem::take(&mut s))
                } else {
                    s.push(c)
                }
                if cells.len() > 32 {
                    return None;
                }
            }
            cells.push(s);
            if width == 0 {
                width = cells.len();
            }
            if quoted
                || !(2..=32).contains(&width)
                || cells.len() != width
                || rows.len() * width > 1024
                || cells[0].is_empty()
            {
                rows.clear();
                break;
            }
            if sep == '|'
                && cells
                    .iter()
                    .all(|c| c.trim().trim_matches(':').chars().all(|c| c == '-'))
            {
                return None;
            }
            rows.push(cells);
        }
        // Short prose with commas is ambiguous. Require structural evidence.
        if rows.len() >= 2
            && (matches!(sep, '\t' | '|')
                || rows
                    .iter()
                    .flatten()
                    .any(|c| c.trim().parse::<f64>().is_ok())
                || rows.len() >= 3 && width >= 3)
        {
            return table(&rows);
        }
    }
    None
}

fn boundary(out: &mut String, n: usize) {
    if out.is_empty() {
        return;
    }
    let count = out.chars().rev().take_while(|c| *c == '\n').count();
    for _ in count..n {
        out.push('\n')
    }
}

fn walk(
    el: ElementRef<'_>,
    out: &mut String,
    depth: usize,
    pre: bool,
    number: Option<usize>,
    tables: bool,
) -> Option<()> {
    if depth > 40 || out.len() > 512 * 1024 {
        return None;
    }
    let tag = el.value().name();
    if matches!(
        tag,
        "script"
            | "style"
            | "svg"
            | "object"
            | "iframe"
            | "head"
            | "template"
            | "noscript"
            | "img"
            | "embed"
            | "video"
            | "audio"
            | "link"
            | "meta"
            | "canvas"
    ) || el.attr("hidden").is_some()
    {
        return Some(());
    }
    if tag == "br" {
        out.push('\n');
        return Some(());
    }
    if tag == "table" {
        if !tables {
            return None;
        }
        let mut rows = Vec::new();
        // Direct table sections only. Reject nesting instead of duplicating cells.
        for section in el.child_elements() {
            if !matches!(section.value().name(), "thead" | "tbody" | "tfoot" | "tr") {
                continue;
            }
            let lines = if section.value().name() == "tr" {
                vec![section]
            } else {
                section.child_elements().collect()
            };
            for row in lines {
                let mut cells = Vec::new();
                for cell in row.child_elements() {
                    if !matches!(cell.value().name(), "td" | "th") {
                        continue;
                    }
                    if cell.attr("colspan").is_some_and(|s| s != "1")
                        || cell.attr("rowspan").is_some_and(|s| s != "1")
                    {
                        return None;
                    }
                    let mut tmp = String::new();
                    walk(cell, &mut tmp, depth + 1, false, None, false)?;
                    cells.push(tmp);
                }
                if !cells.is_empty() {
                    rows.push(cells)
                }
            }
        }
        boundary(out, 2);
        out.push_str(&table(&rows)?);
        boundary(out, 2);
        return Some(());
    }
    let raw = pre || matches!(tag, "pre" | "code");
    let mut body = String::new();
    let mut index = el
        .attr("start")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(1);
    for node in el.children() {
        if let Some(txt) = node.value().as_text() {
            if raw {
                body.push_str(txt)
            } else if !txt.trim().is_empty() || !txt.contains(['\n', '\r']) {
                for c in txt.chars() {
                    if matches!(c, '\\' | '*' | '_' | '[' | ']' | '`' | '~' | '|')
                        && !(tag == "td" || tag == "th")
                    {
                        body.push('\\')
                    }
                    body.push(match c {
                        '\r' | '\n' | '\u{a0}' => ' ',
                        _ => c,
                    });
                }
            }
        } else if let Some(child) = ElementRef::wrap(node) {
            let num = (tag == "ol").then_some(index);
            if child.value().name() == "li" {
                index = index.saturating_add(1)
            }
            walk(child, &mut body, depth + 1, raw, num, tables)?;
        }
    }
    if pre {
        out.push_str(&body);
        return Some(());
    }
    if body.is_empty() {
        return Some(());
    }
    let style = el
        .attr("style")
        .unwrap_or("")
        .replace(' ', "")
        .to_ascii_lowercase();
    let block = matches!(
        tag,
        "p" | "div"
            | "section"
            | "article"
            | "li"
            | "blockquote"
            | "ol"
            | "ul"
            | "pre"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "footer"
    );
    let sep = if matches!(tag, "li" | "div") { 1 } else { 2 };
    if block {
        boundary(out, sep)
    }
    let inner = body.trim_matches('\n');
    match tag {
        "pre" => {
            let lang = el
                .child_elements()
                .next()
                .and_then(|child| child.attr("class"))
                .and_then(|s| s.strip_prefix("language-"))
                .filter(|s| {
                    s.len() <= 24
                        && s.chars()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '#' | '+'))
                })
                .unwrap_or_else(|| language(&body));
            out.push_str(&fence(body.strip_suffix('\n').unwrap_or(&body), lang));
        }
        "code" => {
            let delim = "`".repeat(body.split(|c| c != '`').map(str::len).max().unwrap_or(0) + 1);
            out.push_str(&format!("{delim} {body} {delim}"))
        }
        "a" if el.attr("href").is_some_and(safe_url) => {
            out.push_str(&format!("[{inner}]({})", el.attr("href")?))
        }
        "li" => {
            out.push_str(
                &number
                    .map(|i| format!("{i}. "))
                    .unwrap_or_else(|| "- ".into()),
            );
            out.push_str(&inner.replace('\n', "\n    "))
        }
        "blockquote" => {
            out.push_str("> ");
            out.push_str(&inner.replace('\n', "\n> "))
        }
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            out.push_str(&"#".repeat((tag.as_bytes()[1] - b'0') as usize));
            out.push(' ');
            out.push_str(inner)
        }
        _ => {
            let bold = matches!(tag, "b" | "strong")
                || style.contains("font-weight:bold")
                || style.contains("font-weight:700");
            let italic = matches!(tag, "i" | "em") || style.contains("font-style:italic");
            let strike = matches!(tag, "s" | "del" | "strike") || style.contains("line-through");
            let (a, b, c) = (
                if bold { "**" } else { "" },
                if italic { "*" } else { "" },
                if strike { "~~" } else { "" },
            );
            let value = if block { inner } else { &body };
            out.push_str(&format!("{a}{b}{c}{value}{c}{b}{a}"));
        }
    }
    if block {
        boundary(out, sep)
    }
    Some(())
}

// CF_HTML offsets refer to bytes from the beginning of the original header.
pub(super) fn html_fragment(input: &str) -> Option<&str> {
    if input.len() > 256 * 1024 || input.matches('<').count() > 6000 {
        return None;
    }
    let fragment = if let Some((_, tail)) = input
        .split_once("<!--StartFragment-->")
        .or_else(|| input.split_once("<!--StartFragment -->"))
    {
        tail.split_once("<!--EndFragment-->")
            .or_else(|| tail.split_once("<!--EndFragment -->"))?
            .0
    } else {
        let offset = |key: &str| {
            input
                .lines()
                .take(12)
                .find_map(|s| s.strip_prefix(key))?
                .trim()
                .parse::<usize>()
                .ok()
        };
        match (offset("StartFragment:"), offset("EndFragment:")) {
            (Some(a), Some(b)) => input.get(a..b)?,
            _ => input.get(input.find('<')?..)?,
        }
    };
    Some(fragment)
}

pub(super) fn html(input: &str, tables: bool) -> Option<String> {
    let fragment = html_fragment(input)?;
    let tree = Html::parse_fragment(fragment);
    let mut out = String::new();
    walk(tree.root_element(), &mut out, 0, false, None, tables)?;
    let out = out.trim_matches('\n');
    (!out.trim().is_empty()).then(|| out.to_owned())
}

// Small fail-closed RTF subset. The clipboard's Unicode representation is
// authoritative. Any unsupported character mapping keeps the Unicode text.
pub(super) fn rtf(raw: &str, plain: &str) -> Option<String> {
    if !raw.starts_with("{\\rtf") || raw.len() > 256 * 1024 {
        return None;
    }
    let mut stack = Vec::new();
    let mut it = raw.chars().peekable();
    let (mut style, mut active) = (0u8, 0u8);
    let mut text = String::new();
    let mut md = String::new();
    let marks = |n: u8| match n & 3 {
        1 => "**",
        2 => "*",
        3 => "***",
        _ => "",
    };
    while let Some(c) = it.next() {
        let ch = match c {
            '{' => {
                if stack.len() >= 32 {
                    return None;
                }
                stack.push(style);
                continue;
            }
            '}' => {
                style = stack.pop()?;
                continue;
            }
            '\r' | '\n' => continue,
            '\\' => match it.peek()? {
                '\\' | '{' | '}' => it.next()?,
                '*' => {
                    it.next();
                    style |= 8;
                    continue;
                }
                _ => {
                    let mut word = String::new();
                    while it.peek().is_some_and(char::is_ascii_alphabetic) {
                        word.push(it.next()?)
                    }
                    let mut param = String::new();
                    if it.peek() == Some(&'-') {
                        param.push(it.next()?)
                    }
                    while it.peek().is_some_and(char::is_ascii_digit) {
                        param.push(it.next()?)
                    }
                    if it.peek() == Some(&' ') {
                        it.next();
                    }
                    match word.as_str() {
                        "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict" | "object"
                        | "fldinst" => {
                            style |= 8;
                            continue;
                        }
                        "bin" | "" => return None,
                        "plain" => {
                            style &= 8;
                            continue;
                        }
                        "b" | "i" | "strike" => {
                            let flag = match word.as_str() {
                                "b" => 1,
                                "i" => 2,
                                _ => 4,
                            };
                            if param == "0" {
                                style &= !flag
                            } else {
                                style |= flag
                            }
                            continue;
                        }
                        "u" => {
                            if it.peek() == Some(&'?') {
                                it.next();
                            }
                            char::from_u32(param.parse::<i32>().ok()? as u16 as u32)?
                        }
                        "par" | "line" => '\n',
                        "tab" => '\t',
                        _ => continue,
                    }
                }
            },
            c => c,
        };
        if style & 8 != 0 {
            continue;
        }
        if style != active {
            if active & 4 != 0 {
                md.push_str("~~")
            }
            md.push_str(marks(active));
            md.push_str(marks(style));
            if style & 4 != 0 {
                md.push_str("~~")
            }
            active = style;
        }
        text.push(ch);
        md.push(ch)
    }
    if active & 4 != 0 {
        md.push_str("~~")
    }
    md.push_str(marks(active));
    (stack.is_empty() && text.trim_end_matches('\n') == plain.trim_end_matches('\n')).then_some(md)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tables_from_multiple_sources() {
        for raw in [
            "A\tB\nTom\t2",
            "A;B\nTom;2",
            "A,B\n\"To,m\",2",
            "A | B\nTom | 2",
        ] {
            assert!(grid(raw).unwrap().contains("| --- | --- |"))
        }
        assert!(grid("Ano, děkuji\nNe, díky").is_none());
        assert!(grid("| A | B |\n|---|---|\n| 1 | 2 |").is_none());
        let source = "<table><tr><th>A</th><th>B</th></tr><tr><td>ž</td><td>2</td></tr></table>";
        assert!(html(source, true).unwrap().contains("| ž | 2 |"));
        assert!(html(source, false).is_none());
    }
    #[test]
    fn safe_conversion() {
        let md=html("<p>A <b>test</b> <i>č</i></p><script>hidden</script><img src='http://x'><a href='javascript:x'>B</a><pre><code>  a\tb</code></pre>",true).unwrap();
        assert!(
            md.contains("**test**")
                && md.contains("*č*")
                && md.contains("  a\tb")
                && !md.contains("hidden")
                && !md.contains("javascript")
                && !md.contains("http")
        );
        assert_eq!(
            rtf(r"{\rtf1 Hello {\b World}}", "Hello World").as_deref(),
            Some("Hello **World**")
        );
        assert!(rtf(r"{\rtf1 different}", "plain").is_none());
    }
}
