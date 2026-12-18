//! Header webview backend: per-window state pushed to `dist/header.html` and the
//! `header_action` command it invokes. Only the local header webview may call it:
//! remote content has no capability, so Tauri rejects its IPC calls anyway.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Manager, Url, Webview};

use crate::browser::{self, Bookmark};
use crate::config::{HeaderConfig, HexColor, ZOOM_MAX, ZOOM_MIN};
use crate::crash;
use crate::download;
use crate::editor;
use crate::icon;
use crate::tabs::{self, Place, Tab, Tabs};
use crate::vault;
use crate::window::{self, AppWindow};

const ZOOM_STEP: f64 = 0.1;

static HEADER_DEFAULT: HeaderConfig = HeaderConfig {
    color: None,
    text_color: None,
    hide: Vec::new(),
};

/// Evaluated in the content page: best declared icon, else `/favicon.ico`.
const FAVICON_JS: &str = r#"(() => {
  try {
    const score = (l) => {
      if (/apple-touch-icon/i.test(l.rel)) return 1;
      const size = parseInt((l.sizes && l.sizes.value) || "0", 10) || 0;
      if (size >= 16 && size <= 64) return 4;
      if (/svg/i.test(l.type) || /\.svg(\?|$)/i.test(l.href)) return 3;
      return 2;
    };
    const links = Array.from(document.querySelectorAll('link[rel~="icon" i], link[rel~="apple-touch-icon" i]'))
      .filter((l) => l.href)
      .sort((a, b) => score(b) - score(a));
    return links.length ? links[0].href : new URL("/favicon.ico", location.href).href;
  } catch (_) {
    return "";
  }
})()"#;

struct WindowState {
    /// App of an app window, `None` for the browser window (apps per tab: `Tab::app`).
    app: Option<Arc<AppWindow>>,
    tabs: Tabs,
    /// Favicon last handed to `icon::update` (the window icon follows the active tab).
    window_favicon: String,
    /// Browser window: its bookmarks bar.
    bookmarks: Vec<Bookmark>,
}

impl WindowState {
    /// Tab of content webview `label`, and whether it is the active one.
    fn tab<'a>(
        states: &'a mut HashMap<String, WindowState>,
        label: &str,
    ) -> Option<(&'a mut Tab, bool)> {
        let (window, id) = window::parse_content_label(label)?;
        let tabs = &mut states.get_mut(window)?.tabs;
        let active = tabs.is_active(id);
        Some((tabs.get_mut(id)?, active))
    }
}

/// Window label -> state.
#[derive(Default)]
pub struct States(Mutex<HashMap<String, WindowState>>);

#[derive(Serialize)]
struct TabState<'a> {
    id: u64,
    /// Home page of the browser window.
    home: bool,
    title: &'a str,
    url: &'a str,
    favicon: &'a str,
    failed: bool,
}

#[derive(Serialize)]
struct HeaderState<'a> {
    tabs: Vec<TabState<'a>>,
    active: u64,
    title: &'a str,
    url: &'a str,
    favicon: &'a str,
    zoom: f64,
    maximized: bool,
    /// Shows the downloads button (once something was downloaded).
    downloads: bool,
    /// Badge of the downloads button: `running` / `done` (`download::badge`).
    downloads_badge: Option<&'static str>,
    /// Failure message, shown with a reload button.
    failure: Option<&'static str>,
    /// Browser window: the active tab is a home page.
    home: bool,
    /// Browser window: the active tab is a web tab (`browser::web_app`).
    web: bool,
    /// Browser window: `[app.header]` of the active tab (default theme for a home page).
    theme: Option<HeaderSetup<'a>>,
}

#[derive(Serialize)]
struct HeaderSetup<'a> {
    /// CSS custom properties overriding the theme ones of `dist/header.html`.
    vars: Vec<(&'static str, String)>,
    color_scheme: Option<&'static str>,
    hide: &'a [crate::config::HeaderItem],
    /// Browser layout (tab strip, toolbar, bookmarks bar).
    browser: bool,
}

/// Initialization script of the header webview: `window.weboverlaySetup`, applied by the page
/// before its first paint.
pub fn setup_script(config: &HeaderConfig, browser: bool) -> String {
    let setup = HeaderSetup {
        browser,
        ..theme(config)
    };
    let json = serde_json::to_string(&setup).expect("setup serializes");
    format!("window.weboverlaySetup = {json};")
}

fn theme(config: &HeaderConfig) -> HeaderSetup<'_> {
    let hex = |c: HexColor| format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2);
    let mut vars = Vec::new();
    let mut color_scheme = None;
    if let Some(bg) = config.color {
        vars.push(("--bg", hex(bg)));
        color_scheme = Some(if bg.is_dark() { "dark" } else { "light" });
    }
    let fg = config.text_color.or(config.color.map(|bg| {
        if bg.is_dark() {
            HexColor(0xf3, 0xf4, 0xf6)
        } else {
            HexColor(0x11, 0x18, 0x27)
        }
    }));
    if let Some(fg) = fg {
        vars.extend([
            ("--fg", hex(fg)),
            ("--muted", fg.rgba(0.65)),
            ("--hover", fg.rgba(0.1)),
            ("--active", fg.rgba(0.18)),
            ("--border", fg.rgba(0.15)),
        ]);
    }
    HeaderSetup {
        vars,
        color_scheme,
        hide: &config.hide,
        browser: false,
    }
}

pub fn register(handle: &AppHandle, label: &str, app: Option<Arc<AppWindow>>) {
    let state = WindowState {
        tabs: Tabs::default(),
        window_favicon: String::new(),
        bookmarks: Vec::new(),
        app,
    };
    lock(handle).insert(label.to_owned(), state);
}

pub fn unregister(handle: &AppHandle, label: &str) {
    lock(handle).remove(label);
}

fn lock(handle: &AppHandle) -> std::sync::MutexGuard<'_, HashMap<String, WindowState>> {
    handle
        .state::<States>()
        .inner()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// Adds a tab of `app` (`None`: home page) on `url` to window `window` (`tabs::Tabs::insert`);
/// its id.
pub fn add_tab(
    handle: &AppHandle,
    window: &str,
    url: &tauri::Url,
    app: Option<Arc<AppWindow>>,
    place: Place,
    select: bool,
) -> Option<u64> {
    let mut states = lock(handle);
    let state = states.get_mut(window)?;
    let tab = Tab::new(url, app);
    let id = tab.id;
    state.tabs.insert(tab, place, select);
    Some(id)
}

/// Removes tab `id` of window `window` (never the last one).
pub fn remove_tab(handle: &AppHandle, window: &str, id: u64) -> bool {
    lock(handle)
        .get_mut(window)
        .is_some_and(|state| state.tabs.remove(id).is_some())
}

/// Makes tab `id` of window `window` active; `false` when it already was.
pub fn select_tab(handle: &AppHandle, window: &str, id: u64) -> bool {
    lock(handle)
        .get_mut(window)
        .is_some_and(|state| state.tabs.select(id))
}

/// Id of the active tab of window `window`.
pub fn active_tab(handle: &AppHandle, window: &str) -> Option<u64> {
    lock(handle).get(window)?.tabs.active().map(|t| t.id)
}

/// Id of the active tab of window `window`, and whether its page has loaded once.
pub fn active_tab_loaded(handle: &AppHandle, window: &str) -> Option<(u64, bool)> {
    lock(handle)
        .get(window)?
        .tabs
        .active()
        .map(|t| (t.id, t.loaded))
}

/// Ids of the tabs of window `window`, in order.
pub fn tab_ids(handle: &AppHandle, window: &str) -> Vec<u64> {
    lock(handle)
        .get(window)
        .map(|state| state.tabs.iter().map(|t| t.id).collect())
        .unwrap_or_default()
}

/// Tab `step` places from the active one (`relative`) or tab `n` (`nth`) of window `window`.
pub fn find_tab(
    handle: &AppHandle,
    window: &str,
    step: Option<isize>,
    n: Option<usize>,
) -> Option<u64> {
    let states = lock(handle);
    let tabs = &states.get(window)?.tabs;
    match (step, n) {
        (Some(step), _) => tabs.relative(step),
        (_, Some(n)) => tabs.nth(n),
        _ => None,
    }
}

/// Whether content webview `label` is the active tab of its window.
pub fn is_active(handle: &AppHandle, label: &str) -> bool {
    WindowState::tab(&mut lock(handle), label).is_some_and(|(_, active)| active)
}

/// First page load of content webview `label` finished; whether it is the active tab (to show).
pub fn set_loaded(handle: &AppHandle, label: &str) -> bool {
    match WindowState::tab(&mut lock(handle), label) {
        Some((tab, active)) => {
            tab.loaded = true;
            active
        }
        None => false,
    }
}

/// The active tab of window `window` changed: window title and icon follow it, header refreshed.
pub fn active_changed(handle: &AppHandle, window: &str) {
    update_window(handle, window);
    push_state(handle, window);
}

/// Window title and icon of window `window` from its active tab.
fn update_window(handle: &AppHandle, window: &str) {
    let (title, favicon) = {
        let mut states = lock(handle);
        let Some(state) = states.get_mut(window) else {
            return;
        };
        let Some(tab) = state.tabs.active() else {
            return;
        };
        let fixed = state
            .app
            .as_ref()
            .is_some_and(|app| app.config.title.is_some());
        let title = match &tab.app {
            _ if fixed => None,
            _ if !tab.title.is_empty() => Some(tab.title.clone()),
            Some(app) if app.web => Some(tab.url.clone()),
            Some(app) => Some(app.config.title.clone().unwrap_or(app.config.name.clone())),
            None => Some("WebOverlay".to_owned()),
        };
        // Browser: the configured icon of the active tab's app replaces its favicon.
        let favicon = match &tab.app {
            Some(app) if state.app.is_none() && app.icon_url.is_some() => {
                format!("app:{}", app.config_path.display())
            }
            _ => tab.favicon.clone(),
        };
        let favicon = (state.window_favicon != favicon).then(|| {
            state.window_favicon = favicon.clone();
            let user_agent = tab.app.as_ref().and_then(|a| a.config.user_agent.clone());
            (tab.favicon.clone(), user_agent)
        });
        (title, favicon)
    };
    if let (Some(title), Some(win)) = (title, handle.get_window(window)) {
        let _ = win.set_title(&title);
    }
    if let Some((favicon, user_agent)) = favicon {
        icon::update(handle, window, favicon, user_agent);
    }
}

/// Records the page title/URL of content webview `label` and refreshes the header.
pub fn set_page(handle: &AppHandle, label: &str, title: Option<String>, url: Option<&Url>) {
    let Some((window, _)) = window::parse_content_label(label) else {
        return;
    };
    let active = match WindowState::tab(&mut lock(handle), label) {
        Some((tab, active)) => {
            if let Some(title) = title {
                tab.title = title;
            }
            if let Some(url) = url {
                tab.url = url.to_string();
            }
            active
        }
        None => return,
    };
    if active {
        update_window(handle, window);
    }
    push_state(handle, window);
}

/// Records a failure of content webview `label` (`None` once it loads or responds again) and
/// refreshes the header.
pub fn set_failure(handle: &AppHandle, label: &str, failure: Option<crash::Failure>) {
    let changed = match WindowState::tab(&mut lock(handle), label) {
        Some((tab, _)) if tab.failure != failure => {
            tab.failure = failure;
            true
        }
        _ => false,
    };
    if let (true, Some((window, _))) = (changed, window::parse_content_label(label)) {
        push_state(handle, window);
    }
}

/// Current failure of content webview `label`.
pub fn failure(handle: &AppHandle, label: &str) -> Option<crash::Failure> {
    WindowState::tab(&mut lock(handle), label).and_then(|(tab, _)| tab.failure)
}

/// Reads the favicon of content webview `content` and refreshes the header (and the window
/// icon, for the active tab) when it changed.
pub fn refresh_favicon(content: &Webview) {
    let handle = content.app_handle().clone();
    let label = content.label().to_owned();
    let _ = content.eval_with_callback(FAVICON_JS, move |json| {
        // The page controls this value: only image-safe URLs reach the (privileged) header.
        let favicon = serde_json::from_str::<String>(&json)
            .ok()
            .and_then(|url| sanitize_favicon(&url))
            .unwrap_or_default();
        let (changed, active) = match WindowState::tab(&mut lock(&handle), &label) {
            Some((tab, active)) if tab.favicon != favicon => {
                tab.favicon = favicon;
                (true, active)
            }
            _ => (false, false),
        };
        let Some((window, _)) = window::parse_content_label(&label) else {
            return;
        };
        if active {
            update_window(&handle, window);
        }
        if changed {
            push_state(&handle, window);
        }
    });
}

/// Favicon URL of the active tab of window `label` (empty when none).
pub fn favicon(handle: &AppHandle, label: &str) -> Option<String> {
    lock(handle)
        .get(label)?
        .tabs
        .active()
        .map(|t| t.favicon.clone())
}

/// App of app window `label` (`None` for the browser window).
pub fn window_app(handle: &AppHandle, label: &str) -> Option<Arc<AppWindow>> {
    lock(handle).get(label)?.app.clone()
}

/// App of the active tab of window `label` (`None` for a home page).
pub fn active_app(handle: &AppHandle, label: &str) -> Option<Arc<AppWindow>> {
    lock(handle).get(label)?.tabs.active()?.app.clone()
}

/// App of content webview `label` (`None` for a home page).
pub fn tab_app(handle: &AppHandle, label: &str) -> Option<Arc<AppWindow>> {
    WindowState::tab(&mut lock(handle), label).and_then(|(tab, _)| tab.app.clone())
}

/// Content webview `label` is a home page (a tab without app).
pub fn is_home_tab(handle: &AppHandle, label: &str) -> bool {
    WindowState::tab(&mut lock(handle), label).is_some_and(|(tab, _)| tab.app.is_none())
}

/// A window of this process whose active tab shows an app (not a web tab): (window label, app).
/// Popups aren't registered.
pub fn current_app(handle: &AppHandle) -> Option<(String, Arc<AppWindow>)> {
    lock(handle).iter().find_map(|(label, state)| {
        let app = state.tabs.active()?.app.clone().filter(|app| !app.web)?;
        Some((label.clone(), app))
    })
}

/// `(title, URL)` of the page of content webview `label`.
pub fn tab_page(handle: &AppHandle, label: &str) -> Option<(String, String)> {
    WindowState::tab(&mut lock(handle), label).map(|(tab, _)| (tab.title.clone(), tab.url.clone()))
}

/// Replaces the bookmarks of window `label`; whether they changed.
pub fn set_bookmarks(handle: &AppHandle, label: &str, bookmarks: Vec<Bookmark>) -> bool {
    let mut states = lock(handle);
    let Some(state) = states.get_mut(label) else {
        return false;
    };
    let changed = state.bookmarks != bookmarks;
    state.bookmarks = bookmarks;
    changed
}

/// Bookmark `index` of window `label`.
fn bookmark(handle: &AppHandle, label: &str, index: usize) -> Option<Bookmark> {
    lock(handle).get(label)?.bookmarks.get(index).cloned()
}

/// Sends the bookmarks of the browser window `label` to its header (apart from `push_state`:
/// their icons are big and rarely change).
pub fn push_bookmarks(handle: &AppHandle, label: &str) {
    if !browser::is_browser(label) {
        return;
    }
    let Some(header) = handle.get_webview(&window::header_label(label)) else {
        return;
    };
    let js = {
        let states = lock(handle);
        let Some(state) = states.get(label) else {
            return;
        };
        let json = serde_json::to_string(&state.bookmarks).expect("bookmarks serialize");
        format!("window.weboverlay && window.weboverlay.bookmarks({json})")
    };
    let _ = header.eval(js);
}

fn sanitize_favicon(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    let ok = match parsed.scheme() {
        "http" | "https" => true,
        "data" => parsed.path().starts_with("image/"),
        _ => false,
    };
    ok.then(|| parsed.to_string())
}

pub fn push_state(handle: &AppHandle, label: &str) {
    let Some(header) = handle.get_webview(&window::header_label(label)) else {
        return;
    };
    let maximized = header.window().is_maximized().unwrap_or(false);
    let js = {
        let states = lock(handle);
        let Some(state) = states.get(label) else {
            return;
        };
        let Some(tab) = state.tabs.active() else {
            return;
        };
        // The configured icon replaces the page favicons.
        let favicon = |tab: &'_ Tab| -> String {
            tab.app
                .as_ref()
                .and_then(|app| app.icon_url.clone())
                .unwrap_or_else(|| tab.favicon.clone())
        };
        let favicons: Vec<String> = state.tabs.iter().map(favicon).collect();
        let browser = state.app.is_none();
        let active_favicon = favicon(tab);
        let header_state = HeaderState {
            tabs: state
                .tabs
                .iter()
                .zip(&favicons)
                .map(|(t, favicon)| TabState {
                    id: t.id,
                    home: t.app.is_none(),
                    title: &t.title,
                    url: &t.url,
                    favicon,
                    failed: t.failure.is_some(),
                })
                .collect(),
            active: tab.id,
            title: &tab.title,
            url: &tab.url,
            favicon: &active_favicon,
            zoom: tab.zoom,
            maximized,
            downloads: download::started(),
            downloads_badge: download::badge(),
            failure: tab.failure.map(crash::Failure::message),
            home: tab.app.is_none(),
            web: tab.app.as_ref().is_some_and(|app| app.web),
            theme: browser.then(|| match &tab.app {
                Some(app) => theme(&app.config.header),
                None => theme(&HEADER_DEFAULT),
            }),
        };
        let json = serde_json::to_string(&header_state).expect("state serializes");
        format!("window.weboverlay && window.weboverlay.update({json})")
    };
    let _ = header.eval(js);
}

/// `push_state` of every app window.
pub fn push_all(handle: &AppHandle) {
    let labels: Vec<String> = lock(handle).keys().cloned().collect();
    for label in labels {
        push_state(handle, &label);
    }
}

const MENU_COPY_URL: &str = "header:copy_url:";
const MENU_EDIT_URL: &str = "header:edit_url:";
/// `header:bookmark:<index>:<window label>`.
const MENU_BOOKMARK: &str = "header:bookmark:";

/// Native context menu of the page title (the header webview is too small for an HTML one).
fn page_menu(
    handle: &AppHandle,
    window: &tauri::Window,
    label: &str,
    at: Option<(f64, f64)>,
) -> tauri::Result<()> {
    let items = vec![
        (format!("{MENU_COPY_URL}{label}"), "Copy URL".to_owned()),
        (format!("{MENU_EDIT_URL}{label}"), "Edit URL…".to_owned()),
    ];
    popup(handle, window, label, items, at)
}

/// Bookmarks from `start` on (those the bookmarks bar has no room for), as a native menu.
fn bookmarks_menu(
    handle: &AppHandle,
    window: &tauri::Window,
    label: &str,
    start: usize,
    at: Option<(f64, f64)>,
) -> tauri::Result<()> {
    let items: Vec<(String, String)> = lock(handle)
        .get(label)
        .map(|state| {
            state
                .bookmarks
                .iter()
                .enumerate()
                .skip(start)
                .map(|(i, b)| (format!("{MENU_BOOKMARK}{i}:{label}"), b.title.clone()))
                .collect()
        })
        .unwrap_or_default();
    if items.is_empty() {
        return Ok(());
    }
    popup(handle, window, label, items, at)
}

/// Pops up a native menu of `(id, text)` items over the header of window `label`.
fn popup(
    handle: &AppHandle,
    window: &tauri::Window,
    label: &str,
    items: Vec<(String, String)>,
    at: Option<(f64, f64)>,
) -> tauri::Result<()> {
    #[cfg(target_os = "linux")]
    let items = match native_menu::popup(handle, label, items) {
        Ok(()) => return Ok(()),
        Err(items) => items,
    };
    #[cfg(not(target_os = "linux"))]
    let _ = label;
    use tauri::menu::{IsMenuItem, Menu, MenuItem};
    let items = items
        .into_iter()
        .map(|(id, text)| MenuItem::with_id(handle, id, text, true, None::<&str>))
        .collect::<tauri::Result<Vec<_>>>()?;
    let refs: Vec<&dyn IsMenuItem<tauri::Wry>> = items
        .iter()
        .map(|i| i as &dyn IsMenuItem<tauri::Wry>)
        .collect();
    let menu = Menu::with_items(handle, &refs)?;
    // Without a position, muda pops the GTK menu up on the root window, which
    // Wayland refuses ("doesn't have a parent"). The header sits at the window
    // origin, so its client coordinates are window coordinates.
    match at {
        Some((x, y)) => window.popup_menu_at(&menu, tauri::LogicalPosition::new(x, y)),
        None => window.popup_menu(&menu),
    }
}

/// App menu events (`Builder::on_menu_event`): the items of `page_menu`.
pub fn menu_event(handle: &AppHandle, event: tauri::menu::MenuEvent) {
    menu_action(handle, event.id().as_ref());
}

fn menu_action(handle: &AppHandle, id: &str) {
    if let Some(label) = id.strip_prefix(MENU_COPY_URL) {
        if let Some(content) = tabs::active_content(handle, label) {
            if let Ok(url) = content.url() {
                clipboard::set_text(url.as_str());
            }
        }
    } else if let Some(label) = id.strip_prefix(MENU_EDIT_URL) {
        if let Some(header) = handle.get_webview(&window::header_label(label)) {
            // The keyboard focus is usually in the content webview.
            let _ = header.set_focus();
            let _ = header.eval("window.weboverlay && window.weboverlay.editUrl()");
        }
    } else if let Some((index, label)) = id
        .strip_prefix(MENU_BOOKMARK)
        .and_then(|rest| rest.split_once(':'))
    {
        let bookmark = index.parse().ok().and_then(|i| bookmark(handle, label, i));
        if let Some(bookmark) = bookmark {
            if let Err(e) = browser::open_app(handle, label, &bookmark.config, false) {
                notify(handle, label, &e);
            }
        }
    }
}

/// Shows `message` (an error) in the header of window `label`.
pub fn notify(handle: &AppHandle, label: &str, message: &str) {
    if let Some(header) = handle.get_webview(&window::header_label(label)) {
        let json = serde_json::to_string(message).expect("string serializes");
        let _ = header.eval(format!(
            "window.weboverlay && window.weboverlay.notify({json})"
        ));
    }
}

/// `page_menu` as a plain `GtkMenu` popped up with the real right-click event of the header.
/// muda pops its menus up with a synthesized event (no window, made-up time) after the IPC
/// round trip: on Wayland the popup is dismissed as soon as it is shown.
#[cfg(target_os = "linux")]
pub mod native_menu {
    use std::cell::RefCell;

    use gtk::gdk;
    use gtk::glib::Propagation;
    use gtk::prelude::*;
    use tauri::{AppHandle, Manager, Webview};

    use super::menu_action;
    use crate::window;

    thread_local! {
        /// Last left / right click press on a header, consumed by `popup`.
        static PRESS: RefCell<Option<gdk::Event>> = const { RefCell::new(None) };
    }

    /// Records the click presses of the header webview (the page's `contextmenu` / `click`
    /// event, and so the `page_menu` / `bookmarks_menu` command, follows them).
    pub fn setup(header: &Webview) {
        let _ = header.with_webview(|webview| {
            webview.inner().connect_button_press_event(|_, event| {
                if matches!(event.button(), 1 | 3)
                    && event.event_type() == gdk::EventType::ButtonPress
                {
                    let event: &gdk::Event = event;
                    PRESS.with(|p| *p.borrow_mut() = Some(event.clone()));
                }
                Propagation::Proceed
            });
        });
    }

    /// Pops the menu up at the recorded press; gives the items back when there is none.
    pub fn popup(
        handle: &AppHandle,
        label: &str,
        items: Vec<(String, String)>,
    ) -> Result<(), Vec<(String, String)>> {
        // Commands run on the main thread, where the presses are recorded.
        if PRESS.with(|p| p.borrow().is_none()) {
            return Err(items);
        }
        let Some(header) = handle.get_webview(&window::header_label(label)) else {
            return Err(items);
        };
        let handle = handle.clone();
        header
            .with_webview(move |webview| {
                let Some(event) = PRESS.with(|p| p.borrow_mut().take()) else {
                    return;
                };
                let widget = webview.inner();
                let menu = gtk::Menu::new();
                for (id, text) in items {
                    let item = gtk::MenuItem::with_label(&text);
                    let handle = handle.clone();
                    item.connect_activate(move |_| menu_action(&handle, &id));
                    menu.append(&item);
                }
                menu.show_all();
                // The `#page` tooltip is a popup too: Wayland maps a popup only on top of the
                // last one ("non-top most parent"), so it is hidden while the menu is shown.
                widget.set_has_tooltip(false);
                // Keeps the menu alive while shown, then lets it go.
                menu.set_attach_widget(Some(&widget));
                menu.connect_deactivate(move |menu| {
                    let menu = menu.clone();
                    let widget = widget.clone();
                    gtk::glib::idle_add_local_once(move || {
                        menu.detach();
                        widget.set_has_tooltip(true);
                    });
                });
                menu.popup_at_pointer(Some(&event));
            })
            .map_err(|_| Vec::new())
    }
}

mod clipboard {
    #[cfg(target_os = "linux")]
    pub fn set_text(text: &str) {
        gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_text(text);
    }

    #[cfg(windows)]
    pub fn set_text(text: &str) {
        use windows::Win32::Foundation::{GlobalFree, HANDLE};
        use windows::Win32::System::DataExchange::{
            CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
        };
        use windows::Win32::System::Memory::{
            GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE,
        };
        use windows::Win32::System::Ole::CF_UNICODETEXT;

        let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
        // SAFETY: the allocation holds `wide`; once `SetClipboardData` succeeds the system owns it.
        unsafe {
            if OpenClipboard(None).is_err() {
                return;
            }
            if EmptyClipboard().is_ok() {
                if let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) {
                    let ptr = GlobalLock(mem).cast::<u16>();
                    if !ptr.is_null() {
                        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                        let _ = GlobalUnlock(mem);
                        if SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(mem.0)))
                            .is_err()
                        {
                            let _ = GlobalFree(Some(mem));
                        }
                    } else {
                        let _ = GlobalFree(Some(mem));
                    }
                }
            }
            let _ = CloseClipboard();
        }
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    pub fn set_text(_text: &str) {}
}

/// Zoom level after a step in `direction` (-1, +1), clamped and rounded to the step.
fn next_zoom(current: f64, direction: i8) -> f64 {
    let steps = (current / ZOOM_STEP).round() + f64::from(direction.signum());
    (steps * ZOOM_STEP).clamp(ZOOM_MIN, ZOOM_MAX)
}

/// Tab actions of window `window`: header clicks (`tab` = id), header and content shortcuts
/// (`tab_next` / `tab_prev`, `tab_index` with `index`, `tab_close` of the active tab).
pub fn tab_action(
    handle: &AppHandle,
    window: &str,
    action: &str,
    tab: Option<u64>,
    index: Option<usize>,
) {
    let target = match action {
        "tab_next" => find_tab(handle, window, Some(1), None),
        "tab_prev" => find_tab(handle, window, Some(-1), None),
        "tab_index" => find_tab(handle, window, None, index),
        _ => tab.or_else(|| active_tab(handle, window)),
    };
    let Some(target) = target else {
        return;
    };
    if action == "tab_close" {
        tabs::close(handle, window, target);
    } else {
        tabs::select(handle, window, target);
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn header_action(
    webview: Webview,
    action: String,
    url: Option<String>,
    find: Option<crate::find::Query>,
    at: Option<(f64, f64)>,
    tab: Option<u64>,
    index: Option<usize>,
    background: Option<bool>,
) -> Result<(), String> {
    let window = webview.window();
    let label = window.label().to_owned();
    if webview.label() != window::header_label(&label) {
        return Err("not allowed".into());
    }
    let handle = webview.app_handle();
    let content = tabs::active_content(handle, &label).ok_or("no content webview")?;
    let app = active_app(handle, &label);
    let result = match action.as_str() {
        "bookmark" => {
            let bookmark = index
                .and_then(|i| bookmark(handle, &label, i))
                .ok_or("unknown bookmark")?;
            return browser::open_app(
                handle,
                &label,
                &bookmark.config,
                background.unwrap_or(false),
            );
        }
        "bookmarks_menu" => bookmarks_menu(handle, &window, &label, index.unwrap_or(0), at),
        "tab_new" => {
            tabs::open_home_later(handle, &label);
            Ok(())
        }
        "tab_select" | "tab_close" | "tab_next" | "tab_prev" | "tab_index" => {
            tab_action(handle, &label, &action, tab, index);
            Ok(())
        }
        "back" => content.eval("history.back()"),
        "forward" => content.eval("history.forward()"),
        "reload" => match failure(handle, content.label()) {
            // A frozen page ignores reloads: its web process is killed first.
            Some(crash::Failure::Unresponsive) => {
                crash::kill(&content);
                Ok(())
            }
            // The failed load may be the first one: nothing to reload.
            #[cfg(target_os = "linux")]
            Some(crash::Failure::Network) => {
                let url = lock(handle)
                    .get(&label)
                    .and_then(|s| s.tabs.active()?.url.parse().ok());
                match url {
                    Some(url) => content.navigate(url),
                    None => content.reload(),
                }
            }
            _ => content.reload(),
        },
        "home" => match &app {
            // A web tab has no home page of its own: the browser one.
            Some(app) if app.web => {
                let id = active_tab(handle, &label).ok_or("no tab")?;
                browser::replace_later(handle, &label, id, None);
                Ok(())
            }
            Some(app) => content.navigate(app.config.url.clone()),
            None => content.reload(),
        },
        // Browser home tab: the address or search opens in a web tab.
        "navigate" if app.is_none() => {
            return browser::open_web(handle, &label, url.as_deref().unwrap_or_default(), false);
        }
        "navigate" => {
            let text = url.as_deref().unwrap_or_default();
            let url = crate::settings::resolve_input(text, &crate::settings::load().search_url)
                .ok_or("type an address or a search")?;
            content.navigate(url)
        }
        "create_app" => return browser::create_app(&webview, &label),
        "find" | "find_close" => return crate::find::action(&content, &action, find),
        "page_menu" => page_menu(handle, &window, &label, at),
        "external" => {
            if let Ok(url) = content.url() {
                window::open_external(&url);
            }
            Ok(())
        }
        "zoom_in" | "zoom_out" | "zoom_reset" => {
            let zoom = {
                let mut states = lock(handle);
                let state = states.get_mut(&label).ok_or("unknown window")?;
                let tab = state.tabs.active_mut().ok_or("no tab")?;
                let reset = tab.app.as_ref().map_or(1.0, |app| app.config.zoom);
                tab.zoom = match action.as_str() {
                    "zoom_in" => next_zoom(tab.zoom, 1),
                    "zoom_out" => next_zoom(tab.zoom, -1),
                    _ => reset,
                };
                tab.zoom
            };
            let result = content.set_zoom(zoom);
            push_state(handle, &label);
            result
        }
        "devtools" => {
            if content.is_devtools_open() {
                content.close_devtools();
            } else {
                content.open_devtools();
            }
            Ok(())
        }
        // Browser window: the editor of the tab's config, in its own process.
        "edit" if browser::is_browser(&label) => {
            let app = app.filter(|app| !app.web).ok_or("no config on this page")?;
            return crate::launcher::spawn_editor(app.config_path.clone());
        }
        "edit" => {
            editor::open_later(handle);
            Ok(())
        }
        "downloads" => {
            download::open_later(handle);
            Ok(())
        }
        "vault" => {
            let app = app.filter(|app| !app.web).ok_or("no vault on this page")?;
            vault::button(handle, &content, app);
            Ok(())
        }
        "minimize" => window.minimize(),
        "toggle_maximize" => match window.is_maximized() {
            Ok(true) => window.unmaximize(),
            _ => window.maximize(),
        },
        "close" => window.close(),
        "start_dragging" => window.start_dragging(),
        _ => return Err(format!("unknown action {action:?}")),
    };
    result.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favicon_only_image_safe_urls() {
        assert_eq!(
            sanitize_favicon("https://a.com/f.ico").as_deref(),
            Some("https://a.com/f.ico")
        );
        assert!(sanitize_favicon("data:image/png;base64,AAAA").is_some());
        assert!(sanitize_favicon("data:text/html,<script>").is_none());
        assert!(sanitize_favicon("javascript:alert(1)").is_none());
        assert!(sanitize_favicon("file:///etc/passwd").is_none());
        assert!(sanitize_favicon("").is_none());
    }

    #[test]
    fn setup_script_colors() {
        let config = HeaderConfig {
            color: Some(HexColor(0x1e, 0x3a, 0x8a)),
            text_color: None,
            hide: vec![crate::config::HeaderItem::Zoom],
        };
        let js = setup_script(&config, false);
        assert!(js.contains(r##"["--bg","#1e3a8a"]"##), "{js}");
        assert!(js.contains(r##"["--fg","#f3f4f6"]"##), "{js}");
        assert!(js.contains(r#""color_scheme":"dark""#), "{js}");
        assert!(js.contains(r#""hide":["zoom"]"#), "{js}");
        let js = setup_script(&HeaderConfig::default(), true);
        assert_eq!(
            js,
            r#"window.weboverlaySetup = {"vars":[],"color_scheme":null,"hide":[],"browser":true};"#
        );
    }

    #[test]
    fn zoom_steps_and_clamps() {
        assert!((next_zoom(1.0, 1) - 1.1).abs() < 1e-9);
        assert!((next_zoom(1.0, -1) - 0.9).abs() < 1e-9);
        assert_eq!(next_zoom(ZOOM_MAX, 1), ZOOM_MAX);
        assert_eq!(next_zoom(ZOOM_MIN, -1), ZOOM_MIN);
        // Repeated steps don't drift.
        let mut z = 1.0;
        for _ in 0..5 {
            z = next_zoom(z, 1);
        }
        for _ in 0..5 {
            z = next_zoom(z, -1);
        }
        assert!((z - 1.0).abs() < 1e-9);
    }
}
