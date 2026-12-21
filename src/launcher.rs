//! Home page of the browser window (`dist/launcher.html`, `browser`), shown when started without
//! `--config`: recent apps plus the apps of the user and portable configs (every `*.toml` of the
//! user config dir and next to the executable) and added configs, each opened in a tab of the
//! browser window; they are its bookmarks too (`bookmarks`). Only a home tab may call its
//! commands, and only on the listed configs/apps.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{Manager, Webview};

use crate::browser::{self, Bookmark};
use crate::config::{self, AppConfig, Config};
use crate::header;
use crate::icon;
use crate::settings;
use crate::window;

const RECENT_MAX: usize = 10;

/// Content of a config created from the launcher.
const NEW_CONFIG: &str = r##"# WebOverlay config: one [app] window per file. Script/style paths are relative to this file.
# Uncomment and adapt the example below; every key except `name` and `url` is optional.

# [app]
# name = "example"                    # [A-Za-z0-9_-]+ (window label, profile dir)
# url = "https://example.com/"        # start page
# title = "Example"                   # window title (default: page title)
# width = 1200                        # default 1200
# height = 800                        # default 800
# maximized = false                   # width/height still apply when restored
# center = false                      # open the window centered on the screen
# zoom = 1.0                          # initial page zoom (0.3 to 3.0), also the header's zoom reset
# user_agent = "Mozilla/5.0 ..."      # default: WebView user agent
# icon = "example/icon.png"           # header/window/taskbar/bookmark icon (PNG, ICO, SVG...), default: site favicon
# allowed_hosts = ["example.com", "*.example.com"]   # default: host of `url`; others open in the system browser
# open_downloads = ["ica"]            # downloads opened with their default app, no save dialog (e.g. Citrix)
# styles = [
#   { path = "example/style.css", matches = ["https://example.com/*"] },   # matches: default every page
# ]
# scripts = [
#   { path = "example/early.js", run_at = "document-start" },              # document-start | document-end (default) | document-idle
#   { path = "example/main.js", run_at = "document-end", matches = ["https://example.com/*"] },
# ]
# [app.header]
# color = "#1e3a8a"                   # background (#rgb / #rrggbb), default: system theme
# text_color = "#ffffff"              # default: light or dark, following `color`
# hide = ["zoom", "edit"]             # back | forward | reload | home | favicon | title | url | zoom | downloads | vault | edit | devtools | external
# [app.vault]                         # logins saved in the system keyring, added from the header vault button
# fill = "button"                     # button (default) | auto: on page load when one login matches the page
# shared = "work"                     # vault shared by every app with the same name (default: own vault)
"##;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentEntry {
    config: PathBuf,
    app: String,
    title: String,
    url: String,
    /// Unix time in seconds.
    opened: u64,
}

#[derive(Serialize)]
struct RecentItem {
    #[serde(flatten)]
    entry: RecentEntry,
    /// The config still parses and defines the app.
    available: bool,
    /// Cached favicon (`data:` URL), filled by `launcher_list`.
    icon: Option<String>,
    /// `icon` of the app in its config.
    #[serde(skip)]
    icon_path: Option<PathBuf>,
}

#[derive(Serialize)]
struct AppEntry {
    name: String,
    title: String,
    url: String,
    /// Cached favicon (`data:` URL), filled by `launcher_list`.
    icon: Option<String>,
    /// `icon` of the app in its config.
    #[serde(skip)]
    icon_path: Option<PathBuf>,
}

#[derive(Serialize)]
struct ConfigEntry {
    /// `user`, `folder` or `added` (created from the launcher).
    kind: &'static str,
    path: PathBuf,
    exists: bool,
    error: Option<String>,
    app: Option<AppEntry>,
}

#[derive(Serialize)]
pub struct Sources {
    recent: Vec<RecentItem>,
    configs: Vec<ConfigEntry>,
    /// Linux: apps can get a `.desktop` shortcut (`launcher_desktop`).
    desktop: bool,
}

fn recent_path() -> Option<PathBuf> {
    Some(
        dirs::data_local_dir()?
            .join("weboverlay")
            .join("recent.json"),
    )
}

/// Configs created from the launcher.
fn added_path() -> Option<PathBuf> {
    Some(
        dirs::data_local_dir()?
            .join("weboverlay")
            .join("configs.json"),
    )
}

/// The JSON list at `path` (empty when missing or invalid).
fn load_list<T: serde::de::DeserializeOwned>(path: &Path) -> Vec<T> {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_list<T: Serialize>(path: &Path, list: &[T]) -> Result<(), String> {
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(path, serde_json::to_string_pretty(list).unwrap_or_default()))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// `new` first, then the `old` entries not replaced by one of them, at most `RECENT_MAX`.
fn merge_recent(old: Vec<RecentEntry>, new: Vec<RecentEntry>) -> Vec<RecentEntry> {
    let mut list = new;
    for entry in old {
        if !list
            .iter()
            .any(|e| e.config == entry.config && e.app == entry.app)
        {
            list.push(entry);
        }
    }
    list.truncate(RECENT_MAX);
    list
}

/// `list` without app `app` of `config`.
fn remove_recent(list: Vec<RecentEntry>, config: &Path, app: &str) -> Vec<RecentEntry> {
    list.into_iter()
        .filter(|e| !(e.config == config && e.app == app))
        .collect()
}

/// Adds the opened app to the recent list (errors are only logged).
pub fn record(config_path: &Path, app: &AppConfig) {
    let Some(path) = recent_path() else {
        return;
    };
    // Not `canonicalize`: it yields `\\?\` paths on Windows.
    let config = std::path::absolute(config_path).unwrap_or_else(|_| config_path.to_owned());
    let opened = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let new = RecentEntry {
        config,
        app: app.name.clone(),
        title: app.title.clone().unwrap_or(app.name.clone()),
        url: app.url.to_string(),
        opened,
    };
    let list = merge_recent(load_list(&path), vec![new]);
    if let Err(e) = save_list(&path, &list) {
        eprintln!("weboverlay: {e}");
    }
}

/// `list` with the entries of config `old` moved to `new`.
fn rename_recent(list: Vec<RecentEntry>, old: &Path, new: &Path) -> Vec<RecentEntry> {
    list.into_iter()
        .map(|mut e| {
            if e.config == old {
                e.config = new.to_owned();
            }
            e
        })
        .collect()
}

/// The config `old` was renamed to `new` (absolute paths): the recent and added lists follow
/// (errors are only logged).
pub fn config_renamed(old: &Path, new: &Path) {
    if let Some(path) = recent_path() {
        let list: Vec<RecentEntry> = load_list(&path);
        if list.iter().any(|e| e.config == old) {
            if let Err(e) = save_list(&path, &rename_recent(list, old, new)) {
                eprintln!("weboverlay: {e}");
            }
        }
    }
    if let Some(path) = added_path() {
        let mut list: Vec<PathBuf> = load_list(&path);
        if list.iter().any(|p| p == old) {
            for p in &mut list {
                if p == old {
                    *p = new.to_owned();
                }
            }
            if let Err(e) = save_list(&path, &list) {
                eprintln!("weboverlay: {e}");
            }
        }
    }
}

fn config_entry(kind: &'static str, path: PathBuf) -> ConfigEntry {
    let mut entry = ConfigEntry {
        kind,
        exists: path.is_file(),
        path,
        error: None,
        app: None,
    };
    if !entry.exists {
        return entry;
    }
    match Config::load(&entry.path) {
        Ok(config) => {
            entry.app = config.app.map(|app| AppEntry {
                title: app.title.unwrap_or(app.name.clone()),
                name: app.name,
                url: app.url.to_string(),
                icon: None,
                icon_path: app.icon,
            });
        }
        Err(e) => entry.error = Some(format!("{e:#}")),
    }
    entry
}

/// `locals`: (kind, path) of the local configs; missing `folder` configs are left out.
fn sources_from(recent: Vec<RecentEntry>, locals: Vec<(&'static str, PathBuf)>) -> Sources {
    let mut configs: Vec<ConfigEntry> = Vec::new();
    for (kind, path) in locals {
        if configs.iter().any(|c| c.path == path) || (kind == "folder" && !path.is_file()) {
            continue;
        }
        configs.push(config_entry(kind, path));
    }
    let mut loaded: HashMap<PathBuf, Option<Config>> = HashMap::new();
    let recent = recent
        .into_iter()
        .map(|entry| {
            let config = loaded
                .entry(entry.config.clone())
                .or_insert_with(|| Config::load(&entry.config).ok());
            let app = config.as_ref().and_then(|c| c.find(&entry.app));
            RecentItem {
                available: app.is_some(),
                icon_path: app.and_then(|app| app.icon.clone()),
                entry,
                icon: None,
            }
        })
        .collect();
    Sources {
        recent,
        configs,
        desktop: cfg!(target_os = "linux"),
    }
}

fn sources() -> Sources {
    let recent = recent_path().map(|p| load_list(&p)).unwrap_or_default();
    let mut locals = Vec::new();
    locals.extend(
        config::portable_paths()
            .into_iter()
            .map(|path| ("folder", path)),
    );
    // `config.toml` first, even when missing (the launcher offers to create it).
    if let Ok(path) = config::user_path() {
        locals.push(("user", path));
    }
    locals.extend(config::user_paths().into_iter().map(|path| ("user", path)));
    let added: Vec<PathBuf> = added_path().map(|p| load_list(&p)).unwrap_or_default();
    locals.extend(added.into_iter().map(|path| ("added", path)));
    sources_from(recent, locals)
}

impl Sources {
    /// The app of `config` is listed (and named `app` when given).
    fn lists(&self, config: &Path, app: Option<&str>) -> bool {
        let in_recent = self.recent.iter().any(|item| {
            item.available
                && item.entry.config == config
                && app.is_none_or(|app| item.entry.app == app)
        });
        let in_configs = self.configs.iter().any(|entry| {
            entry.path == config
                && entry
                    .app
                    .as_ref()
                    .is_some_and(|a| app.is_none_or(|app| a.name == app))
        });
        in_recent || in_configs
    }

    fn has_config(&self, config: &Path) -> bool {
        self.configs.iter().any(|entry| entry.path == config)
    }

    fn with_icons(mut self) -> Self {
        // The configured icon, else the last favicon seen by the app.
        for item in &mut self.recent {
            item.icon = item
                .icon_path
                .as_deref()
                .and_then(icon::file_data_url)
                .or_else(|| icon::cached(&item.entry.config, &item.entry.app));
        }
        for entry in &mut self.configs {
            if let Some(app) = &mut entry.app {
                app.icon = app
                    .icon_path
                    .as_deref()
                    .and_then(icon::file_data_url)
                    .or_else(|| icon::cached(&entry.path, &app.name));
            }
        }
        self
    }
}

/// Only a home tab of the browser window may call the launcher commands.
fn check_caller(webview: &Webview) -> Result<(), String> {
    let home = window::parse_content_label(webview.label())
        .is_some_and(|(window, _)| browser::is_browser(window))
        && header::is_home_tab(webview.app_handle(), webview.label());
    if home {
        Ok(())
    } else {
        Err("not allowed".into())
    }
}

/// Listed apps (recent and local configs, one per config + app), sorted by title.
pub fn bookmarks() -> Vec<Bookmark> {
    bookmarks_from(sources().with_icons())
}

fn bookmarks_from(sources: Sources) -> Vec<Bookmark> {
    let mut list: Vec<Bookmark> = Vec::new();
    let mut add = |config: &Path, app: &str, title: &str, icon: &Option<String>| {
        if !list.iter().any(|b| b.config == config && b.app == app) {
            list.push(Bookmark {
                config: config.to_owned(),
                app: app.to_owned(),
                title: title.to_owned(),
                icon: icon.clone(),
            });
        }
    };
    for item in sources.recent.iter().filter(|item| item.available) {
        let e = &item.entry;
        add(&e.config, &e.app, &e.title, &item.icon);
    }
    for entry in &sources.configs {
        if let Some(app) = &entry.app {
            add(&entry.path, &app.name, &app.title, &app.icon);
        }
    }
    list.sort_by_cached_key(|b| (b.title.to_lowercase(), b.config.clone()));
    list
}

/// `config` is listed with an app (bookmark or launcher tile).
pub fn is_listed(config: &Path) -> bool {
    sources().lists(config, None)
}

/// `path` first, then the other `list` entries.
fn add_config(list: Vec<PathBuf>, path: PathBuf) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = list.into_iter().filter(|p| *p != path).collect();
    list.insert(0, path);
    list
}

/// Starts this executable with `args` (and `--password-store basic` when given to this one);
/// the child is reaped from a thread.
fn spawn(mut args: Vec<OsString>) -> Result<(), String> {
    let exe = config::exe_path().ok_or("cannot determine the executable path")?;
    if crate::vault::basic() {
        args.push("--password-store=basic".into());
    }
    let mut child = Command::new(&exe)
        .args(args)
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", exe.display()))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[tauri::command]
pub fn launcher_list(webview: Webview) -> Result<Sources, String> {
    check_caller(&webview)?;
    Ok(sources().with_icons())
}

/// Downloads the favicon of a listed app without cached icon (see `icon::fetch_cached`).
#[tauri::command]
pub async fn launcher_icon(
    webview: Webview,
    config: PathBuf,
    app: String,
) -> Result<Option<String>, String> {
    check_caller(&webview)?;
    tauri::async_runtime::spawn_blocking(move || {
        if !sources().lists(&config, Some(&app)) {
            return Err(format!("{app} is not a listed app"));
        }
        let loaded = Config::load(&config).map_err(|e| format!("{e:#}"))?;
        let entry = loaded.find(&app).ok_or("unknown app")?;
        Ok(icon::fetch_cached(
            &config,
            &app,
            &entry.url,
            entry.user_agent.as_deref(),
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Opens the app of `config` in a tab of the browser window, in place of the calling home tab.
#[tauri::command]
pub fn launcher_open(
    webview: Webview,
    config: PathBuf,
    background: Option<bool>,
) -> Result<(), String> {
    check_caller(&webview)?;
    let window = webview.window();
    browser::open_app(
        webview.app_handle(),
        window.label(),
        &config,
        background.unwrap_or(false),
    )
}

pub fn spawn_editor(config: PathBuf) -> Result<(), String> {
    spawn(vec![
        "--edit".into(),
        "--config".into(),
        config.into_os_string(),
    ])
}

/// Writes `NEW_CONFIG` to `path` (and its missing parent directories) unless it exists.
fn create_config(path: &Path) -> Result<(), String> {
    if path.exists() {
        return Ok(());
    }
    write_config(path, NEW_CONFIG)
}

/// Writes `text` to `path`, creating its missing parent directories.
pub fn write_config(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// App name for a site (`[A-Za-z0-9_-]+`): its host without `www.` nor the top-level domain,
/// dots turned into dashes (`mail.google.com` -> `mail-google`).
pub fn app_name(url: &tauri::Url) -> String {
    let host = url.host_str().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    let mut labels: Vec<&str> = host.split('.').filter(|l| !l.is_empty()).collect();
    if url.domain().is_some() && labels.len() > 1 {
        labels.pop();
    }
    let name: String = labels
        .join("-")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let name = name.trim_matches('-');
    if name.is_empty() {
        "app".to_owned()
    } else {
        name.to_owned()
    }
}

/// Config of app `name` for page `url` (`title`: page title, the name when empty), followed by
/// the commented optional keys of `NEW_CONFIG`.
pub fn app_config(name: &str, title: &str, url: &tauri::Url) -> String {
    let quote = |s: &str| toml_edit::Value::from(s).to_string();
    let title = title.trim();
    let title = if title.is_empty() { name } else { title };
    let mut text = format!(
        "# WebOverlay config created from {url}\n\
         # Script/style paths are relative to this file; uncomment and adapt the keys below.\n\n\
         [app]\nname = {}\ntitle = {}\nurl = {}\n",
        quote(name),
        quote(title),
        quote(url.as_str()),
    );
    let skip = ["# [app]", "# name ", "# url ", "# title "];
    for line in NEW_CONFIG.lines().skip(2) {
        if !line.is_empty() && !skip.iter().any(|p| line.starts_with(p)) {
            text.push_str(line);
            text.push('\n');
        }
    }
    text
}

/// Opens `text` (address or search) in a web tab, in place of the calling home tab.
#[tauri::command]
pub fn launcher_browse(
    webview: Webview,
    text: String,
    background: Option<bool>,
) -> Result<(), String> {
    check_caller(&webview)?;
    browser::open_web(
        webview.app_handle(),
        webview.window().label(),
        &text,
        background.unwrap_or(false),
    )
}

#[tauri::command]
pub fn launcher_settings(webview: Webview) -> Result<settings::Settings, String> {
    check_caller(&webview)?;
    Ok(settings::load())
}

/// Sets the search engine (`%s` = searched text; empty = the default one).
#[tauri::command]
pub fn launcher_set_search(webview: Webview, url: String) -> Result<String, String> {
    check_caller(&webview)?;
    let url = match url.trim() {
        "" => settings::DEFAULT_SEARCH_URL.to_owned(),
        url => url.to_owned(),
    };
    settings::check_search_url(&url)?;
    let mut current = settings::load();
    current.search_url = url.clone();
    settings::save(&current)?;
    Ok(url)
}

/// Opens the editor on a listed local config in a new process; a missing config is created
/// from `NEW_CONFIG` first.
#[tauri::command]
pub fn launcher_edit(webview: Webview, config: PathBuf) -> Result<(), String> {
    check_caller(&webview)?;
    if !sources().has_config(&config) {
        return Err(format!("{} is not a listed config", config.display()));
    }
    create_config(&config)?;
    spawn_editor(config)
}

/// Asks for a config path with a native "save as" dialog (suggested file name `save`).
/// Returns the absolute path, `None` when the dialog is cancelled.
pub async fn pick_config(webview: &Webview, save: &str) -> Result<Option<PathBuf>, String> {
    Ok(pick(webview, Some(save.to_owned()))
        .await?
        .into_iter()
        .next())
}

/// Asks for existing config files with a native "open" dialog (several can be selected).
/// Empty when the dialog is cancelled.
pub async fn pick_configs(webview: &Webview) -> Result<Vec<PathBuf>, String> {
    pick(webview, None).await
}

/// Shared by `pick_config` (`save` = suggested file name) and `pick_configs`; absolute paths.
async fn pick(webview: &Webview, save: Option<String>) -> Result<Vec<PathBuf>, String> {
    let window = webview.window();
    let start = config::user_path()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let (tx, rx) = std::sync::mpsc::channel();
    // Like tauri-plugin-dialog: the dialog is built on the main (GTK) thread, awaited elsewhere.
    webview
        .run_on_main_thread(move || {
            let mut dialog = rfd::AsyncFileDialog::new()
                .add_filter("TOML", &["toml"])
                .set_parent(&window);
            if let Some(dir) = start {
                dialog = dialog.set_directory(dir);
            }
            type Picked = std::pin::Pin<
                Box<dyn std::future::Future<Output = Option<Vec<rfd::FileHandle>>> + Send>,
            >;
            let picked: Picked = if let Some(name) = save {
                let save = dialog
                    .set_title("New config")
                    .set_file_name(name)
                    .save_file();
                Box::pin(async move { save.await.map(|f| vec![f]) })
            } else {
                Box::pin(dialog.set_title("Import configs").pick_files())
            };
            std::thread::spawn(move || {
                let _ = tx.send(tauri::async_runtime::block_on(picked));
            });
        })
        .map_err(|e| e.to_string())?;
    let picked = tauri::async_runtime::spawn_blocking(move || rx.recv().ok().flatten())
        .await
        .map_err(|e| e.to_string())?;
    picked
        .unwrap_or_default()
        .iter()
        .map(|p| std::path::absolute(p.path()).map_err(|e| e.to_string()))
        .collect()
}

/// Puts `path` first in the added configs (`configs.json`).
pub fn add_to_list(path: &Path) -> Result<(), String> {
    let list_path = added_path().ok_or("cannot determine the local data directory")?;
    save_list(
        &list_path,
        &add_config(load_list(&list_path), path.to_path_buf()),
    )
}

/// Asks for a config path with a native "save as" dialog, creates the file from `NEW_CONFIG`
/// (an existing file is kept as is), adds it to the launcher and opens it in the editor.
/// Returns `None` when the dialog is cancelled.
#[tauri::command]
pub async fn launcher_create(webview: Webview) -> Result<Option<PathBuf>, String> {
    check_caller(&webview)?;
    let Some(path) = pick_config(&webview, "config.toml").await? else {
        return Ok(None);
    };
    create_config(&path)?;
    add_to_list(&path)?;
    browser::refresh_bookmarks_later(webview.app_handle());
    spawn_editor(path.clone())?;
    Ok(Some(path))
}

/// Asks for existing config files with a native "open" dialog (several can be selected) and adds
/// them to the launcher (the files are left in place, an invalid config is listed with its error).
/// Returns the added paths (empty when the dialog is cancelled).
#[tauri::command]
pub async fn launcher_import(webview: Webview) -> Result<Vec<PathBuf>, String> {
    check_caller(&webview)?;
    let paths = pick_configs(&webview).await?;
    if let Some(path) = paths.iter().find(|p| !p.is_file()) {
        return Err(format!("{} is not a file", path.display()));
    }
    // Reversed: each one is put first, so the list keeps the picked order.
    for path in paths.iter().rev() {
        add_to_list(path)?;
    }
    if !paths.is_empty() {
        browser::refresh_bookmarks_later(webview.app_handle());
    }
    Ok(paths)
}

/// Removes an added config from the launcher (the file is kept).
#[tauri::command]
pub fn launcher_forget(webview: Webview, config: PathBuf) -> Result<(), String> {
    check_caller(&webview)?;
    let list_path = added_path().ok_or("cannot determine the local data directory")?;
    let mut list: Vec<PathBuf> = load_list(&list_path);
    let len = list.len();
    list.retain(|p| *p != config);
    if list.len() == len {
        return Err(format!("{} is not an added config", config.display()));
    }
    save_list(&list_path, &list)?;
    browser::refresh_bookmarks_later(webview.app_handle());
    Ok(())
}

/// Linux: creates (or replaces) the `.desktop` shortcut of a listed app (applications menu, dock
/// favorites, see `desktop`). Returns its path.
#[tauri::command]
pub async fn launcher_desktop(
    webview: Webview,
    config: PathBuf,
    app: String,
) -> Result<PathBuf, String> {
    check_caller(&webview)?;
    #[cfg(target_os = "linux")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            if !sources().lists(&config, Some(&app)) {
                return Err(format!("{app} is not a listed app"));
            }
            let loaded = Config::load(&config).map_err(|e| format!("{e:#}"))?;
            let entry = loaded.app.as_ref().ok_or("no [app] in this config")?;
            crate::desktop::create(&config, entry, crate::vault::basic())
        })
        .await
        .map_err(|e| e.to_string())?
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (config, app);
        Err("desktop shortcuts are Linux only".into())
    }
}

/// Removes an app from the recent list.
#[tauri::command]
pub fn launcher_forget_recent(
    webview: Webview,
    config: PathBuf,
    app: String,
) -> Result<(), String> {
    check_caller(&webview)?;
    let path = recent_path().ok_or("cannot determine the local data directory")?;
    let list: Vec<RecentEntry> = load_list(&path);
    let len = list.len();
    let list = remove_recent(list, &config, &app);
    if list.len() == len {
        return Err(format!("{app} is not a recent app"));
    }
    save_list(&path, &list)?;
    browser::refresh_bookmarks_later(webview.app_handle());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("weboverlay-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entry(config: &str, app: &str) -> RecentEntry {
        RecentEntry {
            config: config.into(),
            app: app.into(),
            title: app.into(),
            url: "https://example.com/".into(),
            opened: 0,
        }
    }

    #[test]
    fn merges_recent() {
        let old = vec![entry("a", "x"), entry("a", "y"), entry("b", "x")];
        let list = merge_recent(old, vec![entry("a", "y"), entry("c", "z")]);
        let keys: Vec<_> = list
            .iter()
            .map(|e| (e.config.clone(), &e.app[..]))
            .collect();
        assert_eq!(
            keys,
            [
                ("a".into(), "y"),
                ("c".into(), "z"),
                ("a".into(), "x"),
                ("b".into(), "x")
            ]
        );
        let many = (0..20).map(|i| entry("a", &i.to_string())).collect();
        assert_eq!(merge_recent(many, Vec::new()).len(), RECENT_MAX);
    }

    #[test]
    fn removes_recent() {
        let list = vec![entry("a", "x"), entry("a", "y"), entry("b", "x")];
        let list = remove_recent(list, Path::new("a"), "x");
        let keys: Vec<_> = list
            .iter()
            .map(|e| (e.config.clone(), &e.app[..]))
            .collect();
        assert_eq!(keys, [("a".into(), "y"), ("b".into(), "x")]);
        assert_eq!(remove_recent(list, Path::new("c"), "x").len(), 2);
    }

    #[test]
    fn renames_recent() {
        let list = vec![entry("/a.toml", "x"), entry("/b.toml", "y")];
        let list = rename_recent(list, Path::new("/a.toml"), Path::new("/c.toml"));
        assert_eq!(list, vec![entry("/c.toml", "x"), entry("/b.toml", "y")]);
    }

    #[test]
    fn adds_config() {
        let list = add_config(vec!["a".into(), "b".into()], "b".into());
        assert_eq!(list, [PathBuf::from("b"), PathBuf::from("a")]);
        assert_eq!(add_config(Vec::new(), "c".into()), [PathBuf::from("c")]);
        assert!(Config::parse(NEW_CONFIG).unwrap().app.is_none());
    }

    #[test]
    fn creates_missing_config_only() {
        let dir = temp_dir("create");
        let path = dir.join("sub").join("config.toml");
        create_config(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), NEW_CONFIG);
        fs::write(&path, "# mine").unwrap();
        create_config(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "# mine");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn app_names() {
        let name = |s: &str| app_name(&s.parse().unwrap());
        assert_eq!(name("https://www.github.com/x"), "github");
        assert_eq!(name("https://mail.google.com/"), "mail-google");
        assert_eq!(name("http://localhost:8000/"), "localhost");
        assert_eq!(name("http://192.168.1.10/"), "192-168-1-10");
        assert_eq!(name("https://xn--bcher-kva.de/"), "xn--bcher-kva");
        assert_eq!(name("http://[::1]/"), "1");
    }

    #[test]
    fn app_config_parses() {
        let url = "https://www.github.com/a?b=\"c\"".parse().unwrap();
        let text = app_config("github", "Git \"Hub\"\n", &url);
        let config = Config::parse(&text).unwrap().app.unwrap();
        assert_eq!(config.name, "github");
        assert_eq!(config.title.as_deref(), Some("Git \"Hub\""));
        assert_eq!(config.url, url);
        assert_eq!(config.allowed_hosts, ["www.github.com"]);
        assert!(text.contains("# allowed_hosts = "));
        let text = app_config("x", "  ", &url);
        assert_eq!(
            Config::parse(&text).unwrap().app.unwrap().title.as_deref(),
            Some("x")
        );
        // Uncommenting every key gives a valid config.
        let uncommented: String = text
            .lines()
            .filter(|l| !l.starts_with("# WebOverlay") && !l.starts_with("# Script"))
            .map(|l| l.strip_prefix("# ").unwrap_or(l).to_owned() + "\n")
            .collect();
        assert!(Config::parse(&uncommented).is_ok(), "{uncommented}");
    }

    #[test]
    fn new_config_example_parses() {
        let uncommented: String = NEW_CONFIG
            .lines()
            .skip(3)
            .map(|line| format!("{}\n", line.strip_prefix("# ").unwrap_or(line)))
            .collect();
        let config = Config::parse(&uncommented).unwrap();
        let app = config.app.unwrap();
        assert_eq!(app.name, "example");
        assert_eq!(app.scripts.len(), 2);
        assert_eq!(app.styles.len(), 1);
        assert_eq!(app.header.hide.len(), 2);
    }

    #[test]
    fn lists_sources() {
        let dir = temp_dir("launcher");
        let good = dir.join("good.toml");
        fs::write(
            &good,
            "[app]\nname = \"a\"\nurl = \"https://a.com\"\ntitle = \"A\"",
        )
        .unwrap();
        let bad = dir.join("bad.toml");
        fs::write(&bad, "[app]\nname = \"a b\"").unwrap();
        let missing = dir.join("missing.toml");

        let sources = sources_from(
            vec![
                entry(good.to_str().unwrap(), "a"),
                entry(good.to_str().unwrap(), "gone"),
            ],
            vec![
                ("folder", missing.clone()),
                ("user", good.clone()),
                ("user", bad.clone()),
                ("user", good.clone()),
                ("added", good.clone()),
            ],
        );
        let paths: Vec<_> = sources.configs.iter().map(|c| c.path.clone()).collect();
        assert_eq!(paths, [good.clone(), bad.clone()]);
        assert_eq!(sources.configs[0].app.as_ref().unwrap().title, "A");
        assert!(sources.configs[1].error.is_some());
        assert!(sources.recent[0].available);
        assert!(!sources.recent[1].available);

        assert!(sources.lists(&good, Some("a")));
        assert!(sources.lists(&good, None));
        assert!(!sources.lists(&good, Some("gone")));
        assert!(!sources.lists(&bad, None));
        assert!(!sources.lists(&missing, None));
        assert!(sources.has_config(&bad));
        assert!(!sources.has_config(&missing));

        let user_missing = sources_from(
            Vec::new(),
            vec![("user", missing.clone()), ("added", missing.clone())],
        );
        assert_eq!(user_missing.configs.len(), 1);
        assert!(!user_missing.configs[0].exists);
        assert!(user_missing.has_config(&missing));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bookmarks_merge_and_sort() {
        let dir = temp_dir("bookmarks");
        let write = |file: &str, name: &str, title: &str| {
            let path = dir.join(file);
            let toml =
                format!("[app]\nname = \"{name}\"\nurl = \"https://a.com\"\ntitle = \"{title}\"");
            fs::write(&path, toml).unwrap();
            path
        };
        let zed = write("zed.toml", "zed", "Zed");
        let alpha = write("alpha.toml", "alpha", "alpha");
        let missing = dir.join("missing.toml");
        let mut recent = entry(zed.to_str().unwrap(), "zed");
        recent.title = "Zed".into();
        let list = bookmarks_from(sources_from(
            vec![recent, entry(missing.to_str().unwrap(), "gone")],
            vec![("user", zed.clone()), ("added", alpha.clone())],
        ));
        let names: Vec<_> = list
            .iter()
            .map(|b| (b.title.as_str(), b.config.clone()))
            .collect();
        // One per config + app, unavailable recent apps left out, case-insensitive title order.
        assert_eq!(names, [("alpha", alpha), ("Zed", zed)]);
        fs::remove_dir_all(dir).unwrap();
    }
}
