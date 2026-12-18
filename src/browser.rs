//! Browser window, opened when started without `--config`: a tab strip, a toolbar and a
//! bookmarks bar listing the launcher apps (`launcher::bookmarks`) in its header. A bookmark (or
//! a tile of the home page, `dist/launcher.html`) opens its app in a tab, with the app's own
//! scripts, styles, profile and allowed hosts (`tabs::Tab::app`); home tabs have no app.
//! An address or a search typed in a home tab opens a web tab (`web_app`: no config, every host
//! allowed), which can become an app (`create_app`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use anyhow::Context;
use serde::Serialize;
use tauri::{AppHandle, Manager, Url, Webview};

use crate::config::AppConfig;
use crate::header;
use crate::launcher;
use crate::settings;
use crate::tabs::{self, Place};
use crate::window::{self, AppWindow};

/// Contains `:`, so it can't clash with an app window label (`[A-Za-z0-9_-]+`).
pub const LABEL: &str = "weboverlay:browser";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Bookmark {
    pub config: PathBuf,
    pub app: String,
    pub title: String,
    /// Configured icon or cached favicon (`data:` URL).
    pub icon: Option<String>,
}

pub fn is_browser(window: &str) -> bool {
    window == LABEL
}

/// Profile of the header and home tabs (a name no app can have: `[A-Za-z0-9_-]+`).
pub fn profile_dir() -> anyhow::Result<PathBuf> {
    Ok(dirs::data_local_dir()
        .context("cannot determine the user data directory")?
        .join("weboverlay")
        .join("profiles")
        .join(".browser"))
}

/// Reloads the bookmarks (config files) from a thread and pushes them to the header.
pub fn refresh_bookmarks_later(handle: &AppHandle) {
    let handle = handle.clone();
    std::thread::spawn(move || {
        if header::set_bookmarks(&handle, LABEL, launcher::bookmarks()) {
            header::push_bookmarks(&handle, LABEL);
        }
    });
}

/// Opens the app of listed config `config` in window `window`: in place of the active tab when
/// it is a home tab, else in a new tab next to it (made active unless `background`). Config
/// errors are returned before anything is opened.
pub fn open_app(
    handle: &AppHandle,
    window: &str,
    config: &Path,
    background: bool,
) -> Result<(), String> {
    if !is_browser(window) {
        return Err("not the browser window".into());
    }
    if !launcher::is_listed(config) {
        return Err(format!("{} has no listed app", config.display()));
    }
    let app = crate::load_app(config, false).map_err(|e| format!("{e:#}"))?;
    launcher::record(config, &app.config);
    let url = app.config.url.clone();
    open_page(handle, window, app, url, background);
    Ok(())
}

/// Opens `url` of `app` in place of the active tab when it is a home tab (unless `background`),
/// else in a new tab next to it.
fn open_page(handle: &AppHandle, window: &str, app: Arc<AppWindow>, url: Url, background: bool) {
    let home = header::active_tab(handle, window)
        .filter(|&id| header::is_home_tab(handle, &window::content_label(window, id)));
    match home {
        Some(id) if !background => replace_later(handle, window, id, Some((app, url))),
        _ => tabs::open_later(handle, window, app, url, background),
    }
}

/// App of the web tabs: free browsing, no config (`AppConfig::web`), every host allowed, the
/// profile of the home tabs.
pub fn web_app() -> anyhow::Result<Arc<AppWindow>> {
    static WEB: OnceLock<Arc<AppWindow>> = OnceLock::new();
    if let Some(app) = WEB.get() {
        return Ok(app.clone());
    }
    let config = AppConfig::web("about:blank".parse().expect("valid url"));
    let app = Arc::new(AppWindow {
        scripts: crate::inject::build_scripts(&config)?,
        config,
        icon: None,
        icon_url: None,
        profile_dir: profile_dir()?,
        config_path: PathBuf::new(),
        web: true,
    });
    Ok(WEB.get_or_init(|| app).clone())
}

/// Opens `text` (an address, else a search: `settings::resolve_input`) in a web tab of window
/// `window`, like `open_app`.
pub fn open_web(
    handle: &AppHandle,
    window: &str,
    text: &str,
    background: bool,
) -> Result<(), String> {
    if !is_browser(window) {
        return Err("not the browser window".into());
    }
    let url = settings::resolve_input(text, &settings::load().search_url)
        .ok_or("type an address or a search")?;
    let app = web_app().map_err(|e| format!("{e:#}"))?;
    open_page(handle, window, app, url, background);
    Ok(())
}

/// Header `create_app` action of a web tab: asks where to save a new config for the page
/// (`launcher::app_config`), adds it to the launcher, replaces the tab by one of the new app on
/// the same page and opens the editor. Errors after the dialog go to `header::notify`.
pub fn create_app(header_view: &Webview, window: &str) -> Result<(), String> {
    let handle = header_view.app_handle();
    let id = header::active_tab(handle, window).ok_or("no tab")?;
    let label = window::content_label(window, id);
    if !header::tab_app(handle, &label).is_some_and(|app| app.web) {
        return Err("not a web page".into());
    }
    let (title, url) = header::tab_page(handle, &label).ok_or("no tab")?;
    let url = Url::parse(&url)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.host().is_some())
        .ok_or("not a web page")?;
    let (header_view, window) = (header_view.clone(), window.to_owned());
    tauri::async_runtime::spawn(async move {
        if let Err(e) = save_app(&header_view, &window, id, &title, url).await {
            header::notify(header_view.app_handle(), &window, &e);
        }
    });
    Ok(())
}

async fn save_app(
    header_view: &Webview,
    window: &str,
    id: u64,
    title: &str,
    url: Url,
) -> Result<(), String> {
    let handle = header_view.app_handle();
    let name = launcher::app_name(&url);
    let file_name = format!("{name}.toml");
    let Some(path) = launcher::pick_config(header_view, Some(&file_name)).await? else {
        return Ok(());
    };
    // The save dialog asked before replacing an existing file.
    launcher::write_config(&path, &launcher::app_config(&name, title, &url))?;
    launcher::add_to_list(&path)?;
    refresh_bookmarks_later(handle);
    let app = crate::load_app(&path, false).map_err(|e| format!("{e:#}"))?;
    launcher::record(&path, &app.config);
    replace_later(handle, window, id, Some((app, url)));
    launcher::spawn_editor(path)
}

/// Replaces tab `id` of `window` by a new active tab on `page` (app and URL), the home page when
/// `None`. From a thread, like `tabs::open_later`.
pub fn replace_later(
    handle: &AppHandle,
    window: &str,
    id: u64,
    page: Option<(Arc<AppWindow>, Url)>,
) {
    let handle = handle.clone();
    let window = window.to_owned();
    std::thread::spawn(move || {
        let Some(win) = handle.get_window(&window) else {
            return;
        };
        let result = match page {
            Some((app, url)) => window::open_tab(&win, &app, url, Place::Opened, true).map(drop),
            None => window::open_home_tab(&win, Place::Opened, true).map(drop),
        };
        match result {
            Ok(()) => tabs::close(&handle, &window, id),
            Err(e) => eprintln!("weboverlay: cannot open a tab: {e:#}"),
        }
    });
}
