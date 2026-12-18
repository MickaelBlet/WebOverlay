//! User settings of the browser window (`<local data dir>/weboverlay/settings.json`), changed
//! from its home page (`launcher_settings` / `launcher_set_search`).

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use url::Url;

/// `%s` = the typed text, URL-encoded.
pub const DEFAULT_SEARCH_URL: &str = "https://www.google.com/search?q=%s";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Search engine of the address fields: text that isn't an address goes there.
    pub search_url: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            search_url: DEFAULT_SEARCH_URL.to_owned(),
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(
        dirs::data_local_dir()?
            .join("weboverlay")
            .join("settings.json"),
    )
}

/// The saved settings (defaults when missing or invalid).
pub fn load() -> Settings {
    let mut settings: Settings = path()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    if check_search_url(&settings.search_url).is_err() {
        settings.search_url = DEFAULT_SEARCH_URL.to_owned();
    }
    settings
}

/// Writes `settings` (via a `.tmp` file + rename).
pub fn save(settings: &Settings) -> Result<(), String> {
    let path = path().ok_or("cannot determine the local data directory")?;
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&tmp, text))
        .and_then(|()| fs::rename(&tmp, &path))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// A search URL is http(s) and has a `%s` placeholder.
pub fn check_search_url(url: &str) -> Result<(), String> {
    if !url.contains("%s") {
        return Err("the search URL needs a %s placeholder (the searched text)".into());
    }
    match Url::parse(&url.replace("%s", "x")) {
        Ok(u) if matches!(u.scheme(), "http" | "https") && u.host().is_some() => Ok(()),
        _ => Err(format!("{url:?} is not an http(s) URL")),
    }
}

/// `search_url` with `%s` replaced by the URL-encoded `text`.
pub fn search(search_url: &str, text: &str) -> Option<Url> {
    let query: String = url::form_urlencoded::byte_serialize(text.as_bytes()).collect();
    Url::parse(&search_url.replace("%s", &query)).ok()
}

/// Text typed in an address field: an http(s) address (`https://` added when there is no
/// scheme; a bare word needs a dot, `localhost` or a port), else a search with `search_url`.
pub fn resolve_input(text: &str, search_url: &str) -> Option<Url> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let address = || {
        if text.chars().any(char::is_whitespace) {
            return None;
        }
        let url = if text.contains("://") {
            Url::parse(text).ok()?
        } else {
            let url = Url::parse(&format!("https://{text}")).ok()?;
            let host = url.host_str()?;
            let bare = !host.contains('.')
                && !host.starts_with('[')
                && host != "localhost"
                && url.port().is_none();
            if bare {
                return None;
            }
            url
        };
        (matches!(url.scheme(), "http" | "https") && url.host().is_some()).then_some(url)
    };
    address().or_else(|| search(search_url, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_input() {
        let url = |s| resolve_input(s, DEFAULT_SEARCH_URL).map(|u| u.to_string());
        let search = |q: &str| Some(format!("https://www.google.com/search?q={q}"));
        assert_eq!(url(" example.com/a "), Some("https://example.com/a".into()));
        assert_eq!(
            url("localhost:8000"),
            Some("https://localhost:8000/".into())
        );
        assert_eq!(
            url("intranet:8080/x"),
            Some("https://intranet:8080/x".into())
        );
        assert_eq!(url("192.168.1.1"), Some("https://192.168.1.1/".into()));
        assert_eq!(url("http://x.org"), Some("http://x.org/".into()));
        assert_eq!(url("rust lang"), search("rust+lang"));
        assert_eq!(url("foo"), search("foo"));
        assert_eq!(url("c++ & co"), search("c%2B%2B+%26+co"));
        assert_eq!(
            url("file:///etc/passwd"),
            search("file%3A%2F%2F%2Fetc%2Fpasswd")
        );
        assert_eq!(
            url("javascript:alert(1)"),
            search("javascript%3Aalert%281%29")
        );
        assert_eq!(url("  "), None);
    }

    #[test]
    fn checks_search_url() {
        assert!(check_search_url(DEFAULT_SEARCH_URL).is_ok());
        assert!(check_search_url("https://duckduckgo.com/?q=%s").is_ok());
        assert!(check_search_url("https://duckduckgo.com/").is_err());
        assert!(check_search_url("javascript:%s").is_err());
        assert!(check_search_url("file:///%s").is_err());
    }
}
