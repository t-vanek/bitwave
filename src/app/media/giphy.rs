//! Only the explicit Windows paste path can construct a GIPHY request.
//! Never resolve received messages, Markdown, link previews or history.
use super::{gif_cache, picture};
use anyhow::{Context, Result, ensure};
use reqwest::Url;
use scraper::{ElementRef, Html};
use std::{io::Read, time::Duration};

const MAX: u64 = 16 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Gif(String);

fn token(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

// The optional tracking segment is never used in a request or cache key.
fn media_prefix(s: &str) -> bool {
    if let Some(value) = s.strip_prefix("v1.") {
        let unpadded = value.trim_end_matches('=');
        return (1..=512).contains(&unpadded.len())
            && value.len() - unpadded.len() <= 2
            && unpadded
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    }
    token(s)
}

pub(super) fn parse(text: &str) -> Option<Gif> {
    let s = text.trim();
    if s.len() > 4096
        || !s.is_ascii()
        || s.bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control() || b == b'\\')
    {
        return None;
    }
    let url = Url::parse(s).ok()?;
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let (authority, rest) = s.strip_prefix("https://")?.split_once('/')?;
    if !authority.eq_ignore_ascii_case(url.host_str()?)
        || rest
            .split('?')
            .next()?
            .split('/')
            .any(|p| matches!(p, "." | "..") || p.contains('%'))
    {
        return None;
    }
    let path = url.path().strip_prefix('/')?.trim_end_matches('/');
    let parts: Vec<_> = path.split('/').collect();
    let id = match url.host_str()? {
        "www.giphy.com" | "giphy.com" => match parts.as_slice() {
            ["gifs", slug] if token(slug) => slug.rsplit('-').next()?,
            ["embed", id] => *id,
            _ => return None,
        },
        "i.giphy.com" | "media.giphy.com" | "media0.giphy.com" | "media1.giphy.com"
        | "media2.giphy.com" | "media3.giphy.com" | "media4.giphy.com" => match parts.as_slice() {
            [file] if url.host_str() == Some("i.giphy.com") => file.strip_suffix(".gif")?,
            ["media", id, file] if rendition(file) => *id,
            ["media", prefix, id, file] if media_prefix(prefix) && rendition(file) => *id,
            _ => return None,
        },
        _ => return None,
    };
    (id.len() >= 3 && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then(|| Gif(id.to_owned()))
}

fn rendition(file: &str) -> bool {
    file.rsplit_once('.')
        .is_some_and(|(stem, ext)| token(stem) && matches!(ext, "gif" | "webp"))
}

// Parse inert markup, accepting only one image and simple layout wrappers.
fn image_in(el: ElementRef<'_>, depth: usize, found: &mut Option<Gif>) -> Option<()> {
    if depth > 6 {
        return None;
    }
    for node in el.children() {
        if let Some(text) = node.value().as_text() {
            if !text.trim().is_empty() {
                return None;
            }
        } else if let Some(child) = ElementRef::wrap(node) {
            if child.attr("hidden").is_some() {
                return None;
            }
            match child.value().name() {
                "img" if found.is_none() => *found = Some(parse(child.attr("src")?)?),
                "div" | "span" | "p" => image_in(child, depth + 1, found)?,
                "br" => (),
                _ => return None,
            }
        }
    }
    Some(())
}

pub(super) fn fragment(html: &str) -> Option<Gif> {
    let fragment = crate::app::import::html_fragment(html)?;
    if fragment.matches('<').count() > 24 {
        return None;
    }
    let tree = Html::parse_fragment(fragment);
    let mut found = None;
    image_in(tree.root_element(), 0, &mut found)?;
    found
}

fn animation(bytes: &[u8]) -> Result<picture::Picture> {
    let pic = picture::decode(bytes)?;
    ensure!(
        pic.frames.len() > 1,
        "GIPHY vrátilo jen statický obrázek. Zkus jiný GIF."
    );
    Ok(pic)
}

fn download(gif: &Gif) -> Result<Vec<u8>> {
    // Build the request from an ID only. No caller-supplied host, tracking
    // parameters, credentials or URLs from a redirect are ever forwarded.
    let response = reqwest::blocking::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(12))
        .build()?
        .get(format!("https://media.giphy.com/media/{}/giphy.gif", gif.0))
        .send()?;
    ensure!(
        response.status() == reqwest::StatusCode::OK
            && response.content_length().is_none_or(|n| n <= MAX),
        "GIF není dostupný."
    );
    let mut bytes = Vec::new();
    response.take(MAX + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX, "GIF je příliš velký.");
    Ok(bytes)
}

impl Gif {
    pub(super) fn load(self) -> Result<(Vec<u8>, picture::Picture)> {
        let root = crate::vault::root().ok();
        self.resolve(root.as_deref(), download)
    }

    fn resolve(
        self,
        root: Option<&std::path::Path>,
        get: impl FnOnce(&Self) -> Result<Vec<u8>>,
    ) -> Result<(Vec<u8>, picture::Picture)> {
        ensure!(!crate::net::media_blocked(), "Zařízení je uzamčeno.");
        let ticket = gif_cache::begin();
        if let Some(bytes) = root.and_then(|r| gif_cache::get(r, &self.0))
            && let Ok(pic) = animation(&bytes)
        {
            return Ok((bytes, pic));
        }
        let bytes =
            get(&self).context("GIF z GIPHY se nepodařilo načíst. Zkus ho vložit znovu.")?;
        ensure!(
            matches!(
                image::guess_format(&bytes),
                Ok(image::ImageFormat::Gif | image::ImageFormat::WebP)
            ),
            "GIPHY nevrátilo GIF ani WebP."
        );
        let data = picture::import(&bytes)?;
        let pic = animation(&data)?;
        ensure!(!crate::net::media_blocked(), "Zařízení je uzamčeno.");
        if let Some(path) = root {
            gif_cache::put(path, &self.0, &data, ticket);
        }
        Ok((data, pic))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_single_giphy_link_or_image_is_recognized() {
        let gif = Gif("A90bcD".into());
        for input in [
            "https://giphy.com/gifs/dancing-A90bcD",
            "https://i.giphy.com/A90bcD.gif",
            "https://media3.giphy.com/media/v1_abc-xyz/A90bcD/200w.webp?cid=1",
            "https://media0.giphy.com/media/v1.Y2lkPTc5MGI3NjExc124/A90bcD/giphy.gif?cid=1",
            "https://media.giphy.com/media/A90bcD/giphy.gif",
        ] {
            assert_eq!(parse(input).unwrap(), gif);
            let one = format!("<img alt=\"Dance\" src='{input}' />");
            assert_eq!(
                fragment(&format!("<!--StartFragment-->{one}<!--EndFragment-->")).unwrap(),
                gif
            );
            assert!(
                fragment(&format!("<!--StartFragment-->{one}{one}<!--EndFragment-->")).is_none()
            );
        }
        for bad in [
            "http://media.giphy.com/media/abc/giphy.gif",
            "https://giphy.com.evil.example/gifs/abc",
            "https://foo@giphy.com/gifs/abc",
            "https://giphy.com:9000/gifs/abc",
            "https://media.giphy.com/media/abc%2Fevil/giphy.gif",
            "https://example.org/a.gif",
            "https://tenor.com/view/abc",
            "text https://giphy.com/gifs/abc",
            "https://giphy.com/gifs/abc\njiný text",
            "https://giphy.com/gifs/abc/../../gifs/def",
            "https://giphy.com/gifs/abc#fragment",
            "https://giphy.com/gifs/xyz?tag=test more",
        ] {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn windows_panel_without_exact_fragment_comments_loads_an_animation() -> Result<()> {
        // Recreate the observed structure with a fictitious ID and no user data.
        let id = "Demo0123456789test";
        let html = format!(
            "<html><body><!--StartFragment --><img src=\"https://media2.giphy.com/media/v1.{}/{id}/giphy.gif\" /><!--EndFragment --></body></html>",
            "x".repeat(91)
        );
        let gif = fragment(&html).unwrap();
        let (bytes, pic) = gif.resolve(None, |request| {
            assert_eq!(request.0, id);
            Ok(picture::fixture(true))
        })?;
        assert_eq!(pic.frames.len(), 2);
        assert_eq!(picture::decode(&bytes)?.frames.len(), 2);
        Ok(())
    }

    #[test]
    fn repeat_paste_works_offline_and_never_caches_failed_downloads() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let load = |s: &str| parse(s).unwrap();
        let url = "https://media.giphy.com/media/ABC123/giphy.gif";
        let result = load(url).resolve(Some(dir.path()), |_| Ok(b"html".to_vec()));
        assert!(result.is_err());
        let mut still = Vec::new();
        image::codecs::gif::GifEncoder::new(&mut still)
            .encode_frame(image::Frame::new(image::RgbaImage::new(8, 8)))?;
        assert!(
            load(url)
                .resolve(Some(dir.path()), |_| Ok(still.clone()))
                .is_err()
        );
        assert!(gif_cache::get(dir.path(), "ABC123").is_none());
        gif_cache::put(dir.path(), "ABC123", &still, gif_cache::begin());
        let (first, pic) = load(url).resolve(Some(dir.path()), |_| Ok(picture::fixture(true)))?;
        assert_eq!(pic.frames.len(), 2);
        let (again, cached) = load("https://giphy.com/gifs/a-gif-ABC123")
            .resolve(Some(dir.path()), |_| panic!("repeated network request"))?;
        assert_eq!(first, again);
        assert_eq!(cached.frames.len(), 2);
        assert_eq!(picture::decode(&again)?.frames.len(), 2);
        Ok(())
    }
}
