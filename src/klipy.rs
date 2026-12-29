//! KLIPY's direct, ad-free API. Only an Id belongs in chat or favorites.
//! All HTTP and image work runs on workers, never on egui's paint thread.
use reqwest::{Url, blocking, redirect};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{io::Read, sync::Arc, time::Duration};
use zeroize::Zeroizing;

// Search requires at least eight results per page. Keep provider order intact.
pub const PER_PAGE: usize = 8;
const JSON_LIMIT: usize = 1024 * 1024;
const INVALID: &str = "KLIPY vrátilo neplatnou odpověď.";
const KEY_ERROR: &str =
    "KLIPY odmítlo přístup pro BitWave. Zkontroluj dostupnost aktualizace BitWave.";
const MISSING: &str = "Položka KLIPY už není dostupná.";
const TOO_LARGE: &str = "Data z KLIPY jsou příliš velká.";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Gif,
    Meme,
    Sticker,
}

impl Kind {
    fn path(self) -> &'static str {
        match self {
            Self::Gif => "gifs",
            Self::Meme => "static-memes",
            Self::Sticker => "stickers",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Id {
    pub kind: Kind,
    pub slug: String,
}

impl Id {
    // Search includes a per-page "--k…" tag. Items accepts the full slug
    // but returns its canonical form. Preserve the full slug on the wire.
    pub fn same_item(&self, other: &Self) -> bool {
        self.kind == other.kind && self.name() == other.name()
    }

    pub fn name(&self) -> &str {
        match self.slug.rsplit_once("--k") {
            Some((name, tag)) if !name.is_empty() && !tag.is_empty() => name,
            _ => &self.slug,
        }
    }

    pub fn new(kind: Kind, slug: &str) -> Option<Self> {
        token(slug).then(|| Self {
            kind,
            slug: slug.into(),
        })
    }
}

fn token(s: &str) -> bool {
    (1..=256).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

pub fn valid_key(key: &str) -> bool {
    token(key)
}

// KLIPY requires requests directly from the user's app. This key is
// distributed to every client, so it must have no administrative privileges.
pub fn app_key() -> Result<&'static str, String> {
    #[cfg(klipy_configured)]
    let key = include_str!(env!("KLIPY_APP_KEY_PATH")).trim();
    #[cfg(not(klipy_configured))]
    let key = "";
    valid_key(key)
        .then_some(key)
        .ok_or_else(|| "Toto sestavení BitWave nemá nastavený přístup ke KLIPY.".into())
}

#[derive(Clone)]
pub struct Item {
    pub id: Id,
    pub title: String,
    pub attribution: String,
    thumbnail: Option<Url>,
    full: Option<Url>,
}

pub struct Page {
    pub items: Vec<Item>,
    pub more: bool,
}

#[derive(Clone)]
pub struct Client {
    http: blocking::Client,
    key: Arc<Zeroizing<String>>,
}

impl Client {
    pub fn new(key: &str) -> Result<Self, String> {
        if !valid_key(key) {
            return Err(KEY_ERROR.into());
        }
        let http = blocking::Client::builder()
            .user_agent(concat!("BitWave/", env!("CARGO_PKG_VERSION")))
            .https_only(true)
            .redirect(redirect::Policy::none())
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(12))
            .build()
            .map_err(|_| "Nepodařilo se připravit spojení s KLIPY.")?;
        Ok(Self {
            http,
            key: Arc::new(Zeroizing::new(key.into())),
        })
    }

    fn endpoint(&self, kind: Kind, action: &str) -> Url {
        let mut url = Url::parse("https://api.klipy.com/api/v1").unwrap();
        url.path_segments_mut()
            .unwrap()
            .extend([self.key.as_str(), kind.path(), action]);
        url
    }

    fn list_url(&self, kind: Kind, query: &str, page: u32) -> Url {
        let action = if query.is_empty() {
            "trending"
        } else {
            "search"
        };
        let mut url = self.endpoint(kind, action);
        {
            let mut params = url.query_pairs_mut();
            // GIFs use a locale, stickers and static memes a two-letter country.
            let locale = if kind == Kind::Gif { "cs_CZ" } else { "cz" };
            params
                .append_pair("page", &page.to_string())
                .append_pair("per_page", &PER_PAGE.to_string())
                .append_pair("locale", locale)
                .append_pair("content_filter", "high");
            if !query.is_empty() {
                params.append_pair("q", query);
            }
        }
        url
    }

    pub fn list(&self, kind: Kind, query: &str, page: u32) -> Result<Page, String> {
        let query = query.trim();
        if page == 0 || query.len() > 1024 {
            return Err("Neplatné hledání v KLIPY.".into());
        }
        self.page(kind, self.list_url(kind, query, page))
    }

    pub fn item(&self, id: &Id) -> Result<Item, String> {
        // Even a deserialized favorite or a peer-supplied reference can name
        // only one item. Never use a peer's URL for any request.
        if !token(&id.slug) {
            return Err(MISSING.into());
        }
        let mut url = self.endpoint(id.kind, "items");
        url.query_pairs_mut().append_pair("slugs", &id.slug);
        self.page(id.kind, url)?
            .items
            .into_iter()
            .find(|it| it.id.same_item(id))
            .ok_or_else(|| MISSING.into())
    }

    fn page(&self, kind: Kind, url: Url) -> Result<Page, String> {
        let response = self.request(url)?;
        let status = response.status().as_u16();
        let bytes = read_bounded(response, JSON_LIMIT)?;
        parse_page(kind, status, &bytes)
    }

    pub fn media(&self, item: &Item, thumbnail: bool) -> Result<Vec<u8>, String> {
        let url = if thumbnail {
            &item.thumbnail
        } else {
            &item.full
        };
        let response = self.request(
            url.clone()
                .ok_or("KLIPY nemá podporovaný formát obrázku.")?,
        )?;
        if !response.status().is_success() {
            return Err(MISSING.into());
        }
        read_bounded(response, crate::picture::LIMIT)
    }

    fn request(&self, url: Url) -> Result<blocking::Response, String> {
        // reqwest errors may contain the request URL (including the API key).
        self.http.get(url).send().map_err(|e| {
            if e.is_timeout() {
                "Čas pro spojení s KLIPY vypršel.".into()
            } else {
                "Spojení s KLIPY se nezdařilo.".into()
            }
        })
    }
}

fn read_bounded(response: blocking::Response, limit: usize) -> Result<Vec<u8>, String> {
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(TOO_LARGE.into());
    }
    let mut bytes = Vec::new();
    response
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Nepodařilo se načíst data z KLIPY.")?;
    if bytes.len() > limit {
        return Err(TOO_LARGE.into());
    }
    Ok(bytes)
}

fn parse_page(kind: Kind, status: u16, bytes: &[u8]) -> Result<Page, String> {
    match status {
        401 | 403 => return Err(KEY_ERROR.into()),
        429 => return Err("Limit požadavků KLIPY byl vyčerpán. Zkus to později.".into()),
        200 | 404 => (),
        _ => return Err(format!("KLIPY momentálně neodpovídá (HTTP {status}).")),
    }
    let json: Value = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    if status == 404 || json["result"] != true {
        // Invalid app keys can also yield HTTP 404. Never echo provider text.
        return Err(if json["errors"]["message"][0]
            .as_str()
            .is_some_and(|s| s.to_ascii_lowercase().contains("api key"))
        {
            KEY_ERROR
        } else if status == 404 {
            MISSING
        } else {
            INVALID
        }
        .into());
    }
    let data = &json["data"];
    let rows = data["data"].as_array().ok_or(INVALID)?;
    if rows.iter().any(|row| row["type"] == "ad") {
        // Do not display ad HTML, request ad assets, or silently reorder a feed.
        return Err("KLIPY vrátilo reklamy. BitWave tuto stránku nezobrazí.".into());
    }
    if rows.len() > PER_PAGE {
        return Err(INVALID.into());
    }
    let items = rows
        .iter()
        .map(|row| item_from_row(kind, row))
        .collect::<Result<_, _>>()?;
    Ok(Page {
        items,
        more: data["has_next"].as_bool().unwrap_or(false),
    })
}

fn item_from_row(kind: Kind, row: &Value) -> Result<Item, String> {
    if row["type"].as_str() != kind.path().strip_suffix('s')
        && !(kind == Kind::Meme && row["type"] == "static_meme")
    {
        return Err(INVALID.into());
    }
    let id = row["slug"]
        .as_str()
        .and_then(|s| Id::new(kind, s))
        .ok_or(INVALID)?;
    let title = label(row["title"].as_str().unwrap_or(&id.slug));
    let attribution = ["username", "source", "author", "user", "creator"]
        .iter()
        .filter_map(|field| {
            let v = &row[field];
            v.as_str()
                .or_else(|| v["username"].as_str())
                .or_else(|| v["name"].as_str())
        })
        .map(label)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let file = &row["file"];
    Ok(Item {
        id,
        title,
        attribution,
        thumbnail: rendition(
            file,
            &["jpg", "png", "gif", "webp"],
            &["xs", "sm", "md", "hd"],
        ),
        full: rendition(
            file,
            &["gif", "png", "jpg", "webp"],
            if kind == Kind::Meme {
                &["hd", "md", "sm", "xs"]
            } else {
                &["sm", "md", "xs", "hd"]
            },
        ),
    })
}

fn label(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect()
}

fn rendition(file: &Value, formats: &[&str], sizes: &[&str]) -> Option<Url> {
    for &format in formats {
        for &size in sizes {
            let candidate = &file[size][format];
            if candidate["size"]
                .as_u64()
                .is_some_and(|n| n > crate::picture::LIMIT as u64)
            {
                continue;
            }
            if let Some(url) = candidate["url"].as_str().and_then(media_url) {
                return Some(url);
            }
        }
    }
    None
}

// https://docs.klipy.com/network-requirements — only direct media origins.
fn media_url(raw: &str) -> Option<Url> {
    if raw.len() > 4096 {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && matches!(
            url.host_str()?,
            "static.klipy.com" | "static1.klipy.com" | "static2.klipy.com"
        )
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.fragment().is_none()
        && url.as_str() == raw)
        .then_some(url)
}

#[cfg(test)]
pub(crate) fn fixture(kind: Kind, slug: &str) -> Item {
    Item {
        id: Id::new(kind, slug).unwrap(),
        title: slug.into(),
        attribution: String::new(),
        thumbnail: None,
        full: None,
    }
}

#[cfg(test)]
mod tests;
