use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The `[app]` table: one app window per config file.
    #[serde(default, deserialize_with = "single_app")]
    pub app: Option<AppConfig>,
}

/// `[app]`, with a clear error for the former `[app]` list (keeps the TOML error span).
fn single_app<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<AppConfig>, D::Error> {
    struct Single;
    impl<'de> serde::de::Visitor<'de> for Single {
        type Value = Option<AppConfig>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("an [app] table")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
            AppConfig::deserialize(serde::de::value::MapAccessDeserializer::new(map)).map(Some)
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, _: A) -> Result<Self::Value, A::Error> {
            Err(serde::de::Error::custom(
                "one app per config: write [app] instead of [[app]], one config file per app",
            ))
        }
    }
    de.deserialize_any(Single)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppConfig {
    pub name: String,
    pub url: Url,
    pub title: Option<String>,
    #[serde(default = "default_width")]
    pub width: f64,
    #[serde(default = "default_height")]
    pub height: f64,
    /// Start maximized (`width`/`height` still apply when restored).
    #[serde(default)]
    pub maximized: bool,
    /// Open the window centered on the screen.
    #[serde(default)]
    pub center: bool,
    /// Initial page zoom (1.0 = 100%), also the target of the header's zoom reset.
    #[serde(default = "default_zoom")]
    pub zoom: f64,
    pub user_agent: Option<String>,
    /// Image file used as window / taskbar / launcher icon instead of the site favicon.
    pub icon: Option<PathBuf>,
    /// Host wildcards allowed inside the window; anything else opens in the system browser.
    /// Defaults to the host of `url`.
    #[serde(default)]
    pub allowed_hosts: Vec<String>,
    /// Extensions (`ica`, `tar.gz`) of downloads opened with their default app, without the
    /// save dialog. Stored lowercase, without the leading dot.
    #[serde(default)]
    pub open_downloads: Vec<String>,
    #[serde(default)]
    pub scripts: Vec<ScriptEntry>,
    #[serde(default)]
    pub styles: Vec<StyleEntry>,
    #[serde(default)]
    pub header: HeaderConfig,
    #[serde(default)]
    pub vault: VaultConfig,
}

/// `[app.vault]`: logins saved in the system keyring (`vault.rs`).
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VaultConfig {
    #[serde(default)]
    pub fill: VaultFill,
    /// Name of a vault shared by every app with the same `shared` (`[A-Za-z0-9_-]+`); `None` =
    /// the app's own vault.
    pub shared: Option<String>,
}

/// When saved logins are filled into the login forms of the content.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VaultFill {
    /// With the header `vault` button only.
    #[default]
    Button,
    /// On page load when exactly one login is saved for the page origin (the button still works).
    Auto,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeaderConfig {
    /// Background color; the text color follows its luminance unless `text_color` is set.
    pub color: Option<HexColor>,
    pub text_color: Option<HexColor>,
    /// Header items not shown.
    #[serde(default)]
    pub hide: Vec<HeaderItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HeaderItem {
    Back,
    Forward,
    Reload,
    Home,
    Favicon,
    Title,
    Url,
    Zoom,
    Downloads,
    Vault,
    Edit,
    External,
    Devtools,
}

/// `#rgb` or `#rrggbb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct HexColor(pub u8, pub u8, pub u8);

impl TryFrom<String> for HexColor {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let error = || format!("invalid color {text:?}, expected #rgb or #rrggbb");
        let hex = text.strip_prefix('#').ok_or_else(error)?;
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(error());
        }
        let channel = |s: &str| u8::from_str_radix(s, 16).map_err(|_| error());
        match hex.len() {
            3 => {
                let short = |i: usize| channel(&hex[i..=i]).map(|v| v * 17);
                Ok(Self(short(0)?, short(1)?, short(2)?))
            }
            6 => Ok(Self(
                channel(&hex[0..2])?,
                channel(&hex[2..4])?,
                channel(&hex[4..6])?,
            )),
            _ => Err(error()),
        }
    }
}

impl HexColor {
    /// WCAG relative luminance below the black/white contrast midpoint.
    pub fn is_dark(self) -> bool {
        let linear = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let l = 0.2126 * linear(self.0) + 0.7152 * linear(self.1) + 0.0722 * linear(self.2);
        l < 0.179
    }

    pub fn rgba(self, alpha: f64) -> String {
        format!("rgba({}, {}, {}, {alpha})", self.0, self.1, self.2)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptEntry {
    pub path: PathBuf,
    #[serde(default)]
    pub run_at: RunAt,
    /// URL wildcards matched against `location.href`; empty means every page.
    #[serde(default)]
    pub matches: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StyleEntry {
    pub path: PathBuf,
    #[serde(default)]
    pub matches: Vec<String>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(clippy::enum_variant_names)] // mirrors the userscript `run_at` values
pub enum RunAt {
    DocumentStart,
    #[default]
    DocumentEnd,
    DocumentIdle,
}

fn default_width() -> f64 {
    1200.0
}

fn default_height() -> f64 {
    800.0
}

fn default_zoom() -> f64 {
    1.0
}

pub const ZOOM_MIN: f64 = 0.3;
pub const ZOOM_MAX: f64 = 3.0;

/// `config.toml` next to the executable (portable mode) if present, else the user config dir.
pub fn default_path() -> Result<PathBuf> {
    match portable_path() {
        Some(path) if path.is_file() => Ok(path),
        _ => user_path(),
    }
}

/// `config.toml` next to the executable (may not exist).
pub fn portable_path() -> Option<PathBuf> {
    exe_dir().map(|dir| dir.join("config.toml"))
}

/// Every `*.toml` file next to the executable, sorted by name (`config.toml` first).
pub fn portable_paths() -> Vec<PathBuf> {
    exe_dir().map(|dir| toml_files(&dir)).unwrap_or_default()
}

/// Every `*.toml` file of `<config dir>/weboverlay`, sorted by name (`config.toml` first).
pub fn user_paths() -> Vec<PathBuf> {
    user_path()
        .ok()
        .and_then(|path| path.parent().map(toml_files))
        .unwrap_or_default()
}

/// The `*.toml` files of `dir` (not recursive), sorted by name, `config.toml` first.
fn toml_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"))
                && path.is_file()
        })
        .collect();
    paths.sort_by_key(|path| {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        (name != "config.toml", name)
    });
    paths
}

/// `<config dir>/weboverlay/config.toml` (may not exist).
pub fn user_path() -> Result<PathBuf> {
    let dir = dirs::config_dir().context("cannot determine the user config directory")?;
    Ok(dir.join("weboverlay").join("config.toml"))
}

fn exe_dir() -> Option<PathBuf> {
    exe_path()?.parent().map(Path::to_path_buf)
}

/// The executable the user launched (the `.AppImage` file itself for AppImages).
pub fn exe_path() -> Option<PathBuf> {
    // Inside an AppImage the executable lives in a temporary mount; use the image's location.
    match std::env::var_os("APPIMAGE") {
        Some(appimage) => Some(PathBuf::from(appimage)),
        None => std::env::current_exe().ok(),
    }
}

impl Config {
    /// Loads the config and resolves relative script/style/icon paths against the config directory.
    pub fn load(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path)
            .with_context(|| format!("cannot read config {}", path.display()))?;
        Self::parse_at(&text, path).with_context(|| format!("invalid config {}", path.display()))
    }

    /// Parses `text` as the config file at `path` (relative script/style/icon paths resolved).
    pub fn parse_at(text: &str, path: &Path) -> Result<Self> {
        let mut config = Self::parse(text)?;
        let base = path.parent().unwrap_or(Path::new("."));
        if let Some(app) = &mut config.app {
            if let Some(icon) = &mut app.icon {
                *icon = base.join(&*icon);
            }
            for script in &mut app.scripts {
                script.path = base.join(&script.path);
            }
            for style in &mut app.styles {
                style.path = base.join(&style.path);
            }
        }
        Ok(config)
    }

    pub fn parse(text: &str) -> Result<Self> {
        let mut config: Self = toml::from_str(text)?;
        if let Some(app) = &mut config.app {
            if !is_name(&app.name) {
                bail!("app name {:?} must match [A-Za-z0-9_-]+", app.name);
            }
            if let Some(shared) = &app.vault.shared {
                if !is_name(shared) {
                    bail!(
                        "app {:?}: vault shared name {shared:?} must match [A-Za-z0-9_-]+",
                        app.name
                    );
                }
            }
            if !(ZOOM_MIN..=ZOOM_MAX).contains(&app.zoom) {
                bail!(
                    "app {:?}: zoom must be between {ZOOM_MIN} and {ZOOM_MAX}",
                    app.name
                );
            }
            if !matches!(app.url.scheme(), "http" | "https") {
                bail!("app {:?}: url must be http(s)", app.name);
            }
            for ext in &mut app.open_downloads {
                let normalized = ext.trim().trim_start_matches('.').to_lowercase();
                if normalized.is_empty() || normalized.contains(['/', '\\', '*']) {
                    bail!(
                        "app {:?}: open_downloads entry {ext:?} must be a file extension, \
                         such as \"ica\"",
                        app.name
                    );
                }
                *ext = normalized;
            }
            if app.allowed_hosts.is_empty() {
                if let Some(host) = app.url.host_str() {
                    app.allowed_hosts.push(host.to_owned());
                }
            }
        }
        Ok(config)
    }

    /// The app, if it is named `name`.
    pub fn find(&self, name: &str) -> Option<&AppConfig> {
        self.app.as_ref().filter(|app| app.name == name)
    }
}

impl AppConfig {
    /// Config of the free browsing tabs of the browser window: every host allowed, no script.
    pub fn web(url: Url) -> Self {
        AppConfig {
            name: "web".to_owned(),
            url,
            title: None,
            width: default_width(),
            height: default_height(),
            maximized: false,
            center: false,
            zoom: default_zoom(),
            user_agent: None,
            icon: None,
            allowed_hosts: vec!["*".to_owned()],
            open_downloads: Vec::new(),
            scripts: Vec::new(),
            styles: Vec::new(),
            header: HeaderConfig::default(),
            vault: VaultConfig::default(),
        }
    }

    /// A download named `file_name` is opened without the save dialog (`open_downloads`).
    pub fn opens_download(&self, file_name: &str) -> bool {
        let name = file_name.to_lowercase();
        self.open_downloads
            .iter()
            .any(|ext| name.len() > ext.len() + 1 && name.ends_with(&format!(".{ext}")))
    }

    pub fn is_host_allowed(&self, host: &str) -> bool {
        self.allowed_hosts.iter().any(|pattern| {
            // `*.example.com` also covers the bare `example.com`.
            pattern.strip_prefix("*.") == Some(host) || wildcard_match(pattern, host)
        })
    }
}

/// Case-insensitive match where `*` stands for any sequence of characters.
pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let (mut p, mut t) = (0, 0);
    let mut backtrack: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && pattern[p] == '*' {
            backtrack = Some((p, t));
            p += 1;
        } else if p < pattern.len() && pattern[p] == text[t] {
            p += 1;
            t += 1;
        } else if let Some((bp, bt)) = backtrack {
            p = bp + 1;
            t = bt + 1;
            backtrack = Some((bp, bt + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

/// `[A-Za-z0-9_-]+`: app names and shared vault names (window labels, file names).
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_app() {
        let config = Config::parse(
            r#"
            [app]
            name = "demo"
            url = "https://example.com/"
            scripts = [{ path = "a.js", run_at = "document-start", matches = ["https://example.com/*"] }]
            styles = [{ path = "a.css" }]
            "#,
        )
        .unwrap();
        let app = config.find("demo").unwrap();
        assert_eq!(app.allowed_hosts, ["example.com"]);
        assert_eq!(app.scripts[0].run_at, RunAt::DocumentStart);
        assert_eq!(app.width, 1200.0);
        assert!(!app.maximized);
        assert!(!app.center);
        assert_eq!(app.zoom, 1.0);
    }

    #[test]
    fn resolves_paths_against_config_dir() {
        let config = Config::parse_at(
            r#"
            [app]
            name = "demo"
            url = "https://example.com/"
            icon = "icons/demo.png"
            scripts = [{ path = "a.js" }]
            "#,
            Path::new("/conf/config.toml"),
        )
        .unwrap();
        let app = config.find("demo").unwrap();
        assert_eq!(app.icon.as_deref(), Some(Path::new("/conf/icons/demo.png")));
        assert_eq!(app.scripts[0].path, Path::new("/conf/a.js"));
    }

    #[test]
    fn rejects_bad_names_and_app_lists() {
        let bad = r#"[app]
            name = "a b"
            url = "https://example.com""#;
        assert!(Config::parse(bad).is_err());
        let list = "[[app]]\nname = \"a\"\nurl = \"https://a.com\"";
        let error = format!("{:#}", Config::parse(list).unwrap_err());
        assert!(error.contains("one app per config"), "{error}");
        assert!(Config::parse("").unwrap().app.is_none());
    }

    #[test]
    fn zoom_range() {
        let app = |zoom: &str| {
            Config::parse(&format!(
                "[app]\nname = \"a\"\nurl = \"https://a.com\"\nzoom = {zoom}"
            ))
        };
        assert_eq!(app("1.25").unwrap().app.unwrap().zoom, 1.25);
        assert_eq!(app("2").unwrap().app.unwrap().zoom, 2.0);
        assert!(app("0.1").is_err());
        assert!(app("5.0").is_err());
        assert!(app("nan").is_err());
    }

    #[test]
    fn rejects_non_http_url() {
        let text = r#"[app]
            name = "a"
            url = "file:///etc/passwd""#;
        assert!(Config::parse(text).is_err());
    }

    #[test]
    fn open_downloads_extensions() {
        let text =
            "[app]\nname = \"a\"\nurl = \"https://a.com\"\nopen_downloads = [\"ICA\", \".tar.gz\"]";
        let config = Config::parse(text).unwrap();
        let app = config.app.as_ref().unwrap();
        assert_eq!(app.open_downloads, ["ica", "tar.gz"]);
        assert!(app.opens_download("launch.ica"));
        assert!(app.opens_download("Launch.ICA"));
        assert!(app.opens_download("a.tar.gz"));
        assert!(!app.opens_download("ica"));
        assert!(!app.opens_download(".ica"));
        assert!(!app.opens_download("launch.ica.txt"));
        assert!(!app.opens_download("a.gz"));
        for bad in ["", ".", "*.ica", "a/b"] {
            let text =
                format!("[app]\nname = \"a\"\nurl = \"https://a.com\"\nopen_downloads = [{bad:?}]");
            assert!(Config::parse(&text).is_err(), "{bad}");
        }
    }

    #[test]
    fn parses_vault() {
        let base = "[app]\nname = \"a\"\nurl = \"https://a.com\"\n";
        let fill = |extra: &str| {
            Config::parse(&format!("{base}{extra}")).map(|c| c.app.unwrap().vault.fill)
        };
        assert_eq!(fill("").unwrap(), VaultFill::Button);
        assert_eq!(
            fill("[app.vault]\nfill = \"auto\"").unwrap(),
            VaultFill::Auto
        );
        assert_eq!(
            fill("vault = { fill = \"button\" }").unwrap(),
            VaultFill::Button
        );
        assert!(fill("[app.vault]\nfill = \"always\"").is_err());
        assert!(fill("[app.vault]\nother = 1").is_err());
        let shared = |extra: &str| {
            Config::parse(&format!("{base}{extra}")).map(|c| c.app.unwrap().vault.shared)
        };
        assert_eq!(shared("").unwrap(), None);
        assert_eq!(
            shared("[app.vault]\nshared = \"perso-1\"")
                .unwrap()
                .as_deref(),
            Some("perso-1")
        );
        assert!(shared("[app.vault]\nshared = \"\"").is_err());
        assert!(shared("[app.vault]\nshared = \"a/b\"").is_err());
    }

    #[test]
    fn parses_header() {
        let config = Config::parse(
            r##"[app]
            name = "a"
            url = "https://a.com"
            [app.header]
            color = "#1E3a8a"
            text_color = "#fff"
            hide = ["zoom", "edit"]"##,
        )
        .unwrap();
        let header = &config.app.as_ref().unwrap().header;
        assert_eq!(header.color, Some(HexColor(0x1e, 0x3a, 0x8a)));
        assert_eq!(header.text_color, Some(HexColor(255, 255, 255)));
        assert_eq!(header.hide, [HeaderItem::Zoom, HeaderItem::Edit]);
        assert!(HexColor(0x1e, 0x3a, 0x8a).is_dark());
        assert!(!HexColor(0xf3, 0xf4, 0xf6).is_dark());
        for bad in ["red", "#12", "#12345g", "123456", "#+1+2+3"] {
            let text = format!(
                "[app]\nname = \"a\"\nurl = \"https://a.com\"\nheader = {{ color = \"{bad}\" }}"
            );
            assert!(Config::parse(&text).is_err(), "{bad}");
        }
        let text = "[app]\nname = \"a\"\nurl = \"https://a.com\"\nheader = { hide = [\"close\"] }";
        assert!(Config::parse(text).is_err());
    }

    #[test]
    fn wildcards() {
        assert!(wildcard_match("*.google.com", "mail.google.com"));
        assert!(!wildcard_match("*.google.com", "google.com.evil.io"));
        assert!(wildcard_match(
            "https://*/inbox*",
            "https://mail.example/inbox/1"
        ));
        assert!(wildcard_match("a*b*c", "aXXbYYc"));
        assert!(!wildcard_match("a*b*c", "aXXbYY"));
        assert!(wildcard_match("Example.COM", "example.com"));
    }

    #[test]
    fn host_allowed_includes_bare_domain() {
        let config = Config::parse(
            r#"[app]
            name = "a"
            url = "https://mail.google.com"
            allowed_hosts = ["*.google.com"]"#,
        )
        .unwrap();
        let app = config.app.as_ref().unwrap();
        assert!(app.is_host_allowed("google.com"));
        assert!(app.is_host_allowed("accounts.google.com"));
        assert!(!app.is_host_allowed("evilgoogle.com"));
    }
}
