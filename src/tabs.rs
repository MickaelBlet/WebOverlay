//! Tabs of an app window: one content webview per tab (`window::content_label`), only the
//! active one shown. The tab list lives in the header state (`header::WindowState`).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use tauri::{AppHandle, Manager, Url, Webview};

use crate::browser;
use crate::crash;
use crate::header;
use crate::window::{self, AppWindow};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// Where a new tab goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// After the active tab and the tabs already opened from it (links).
    Opened,
    /// Last (new tab button, `Ctrl+T`).
    End,
}

pub struct Tab {
    pub id: u64,
    /// App shown in the tab; `None` = home page of the browser window (`dist/launcher.html`).
    pub app: Option<Arc<AppWindow>>,
    pub title: String,
    pub url: String,
    pub favicon: String,
    pub zoom: f64,
    /// Web process crashed (and wasn't reloaded) or not responding (`crash`).
    pub failure: Option<crash::Failure>,
    /// Its first page load finished: the webview may be shown.
    pub loaded: bool,
}

impl Tab {
    pub fn new(url: &Url, app: Option<Arc<AppWindow>>) -> Self {
        Tab {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            title: String::new(),
            url: url.to_string(),
            favicon: String::new(),
            zoom: app.as_ref().map_or(1.0, |app| app.config.zoom),
            app,
            failure: None,
            loaded: false,
        }
    }
}

/// Ordered tabs, one active (none only before the first tab is added).
#[derive(Default)]
pub struct Tabs {
    list: Vec<Tab>,
    active: usize,
    /// Tabs opened (`Place::Opened`) from the active tab since it was selected.
    opened: usize,
}

impl Tabs {
    pub fn insert(&mut self, tab: Tab, place: Place, select: bool) {
        let index = match place {
            _ if self.list.is_empty() => 0,
            Place::Opened => (self.active + 1 + self.opened).min(self.list.len()),
            Place::End => self.list.len(),
        };
        self.list.insert(index, tab);
        if select {
            self.active = index;
            self.opened = 0;
        } else if place == Place::Opened {
            self.opened += 1;
        }
    }

    /// Removes tab `id` (never the last one); the next tab, else the previous one, becomes
    /// active when it was.
    pub fn remove(&mut self, id: u64) -> Option<Tab> {
        if self.list.len() < 2 {
            return None;
        }
        let index = self.index(id)?;
        let tab = self.list.remove(index);
        if index < self.active {
            self.active -= 1;
        } else if index == self.active {
            self.active = index.min(self.list.len() - 1);
            self.opened = 0;
        } else if index <= self.active + self.opened {
            self.opened = self.opened.saturating_sub(1);
        }
        Some(tab)
    }

    /// Makes tab `id` active; `false` when it already was (or doesn't exist).
    pub fn select(&mut self, id: u64) -> bool {
        match self.index(id) {
            Some(index) if index != self.active => {
                self.active = index;
                self.opened = 0;
                true
            }
            _ => false,
        }
    }

    fn index(&self, id: u64) -> Option<usize> {
        self.list.iter().position(|t| t.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Tab> {
        self.list.iter_mut().find(|t| t.id == id)
    }

    pub fn active(&self) -> Option<&Tab> {
        self.list.get(self.active)
    }

    pub fn active_mut(&mut self) -> Option<&mut Tab> {
        self.list.get_mut(self.active)
    }

    pub fn is_active(&self, id: u64) -> bool {
        self.active().is_some_and(|t| t.id == id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Tab> {
        self.list.iter()
    }

    /// Id of the tab `step` places from the active one (wraps around).
    pub fn relative(&self, step: isize) -> Option<u64> {
        let len = self.list.len() as isize;
        if len == 0 {
            return None;
        }
        let index = (self.active as isize + step).rem_euclid(len);
        Some(self.list[index as usize].id)
    }

    /// Id of tab `n` (0-based), the last one when `n` is past the end.
    pub fn nth(&self, n: usize) -> Option<u64> {
        self.list.get(n).or(self.list.last()).map(|t| t.id)
    }
}

/// Opens link `url` in a new tab of `app` in window `window` (next to the active tab, made
/// active unless `background`), from a thread: a webview built inside a webview callback or a
/// sync command may deadlock or stay blank.
pub fn open_later(
    handle: &AppHandle,
    window: &str,
    app: Arc<AppWindow>,
    url: Url,
    background: bool,
) {
    spawn(handle, window, Some((app, url)), Place::Opened, !background);
}

/// New active tab, last: the app home page, the home page of the browser window.
pub fn open_home_later(handle: &AppHandle, window: &str) {
    let page = header::window_app(handle, window).map(|app| {
        let url = app.config.url.clone();
        (app, url)
    });
    spawn(handle, window, page, Place::End, true);
}

/// `page` = (app, URL), `None` = home page.
fn spawn(
    handle: &AppHandle,
    window: &str,
    page: Option<(Arc<AppWindow>, Url)>,
    place: Place,
    select: bool,
) {
    let handle = handle.clone();
    let window = window.to_owned();
    std::thread::spawn(move || {
        let Some(win) = handle.get_window(&window) else {
            return;
        };
        let result = match page {
            Some((app, url)) => window::open_tab(&win, &app, url, place, select).map(drop),
            None => window::open_home_tab(&win, place, select).map(drop),
        };
        if let Err(e) = result {
            eprintln!("weboverlay: cannot open a tab: {e:#}");
        }
    });
}

/// Content webview of tab `id` of window `window`.
pub fn content(handle: &AppHandle, window: &str, id: u64) -> Option<Webview> {
    handle.get_webview(&window::content_label(window, id))
}

/// Content webview of the active tab of window `window`.
pub fn active_content(handle: &AppHandle, window: &str) -> Option<Webview> {
    content(handle, window, header::active_tab(handle, window)?)
}

/// Content webviews of every tab of window `window`.
pub fn contents(handle: &AppHandle, window: &str) -> Vec<Webview> {
    header::tab_ids(handle, window)
        .into_iter()
        .filter_map(|id| content(handle, window, id))
        .collect()
}

/// Shows the active tab of `window` (once loaded) and hides the others; `previous` (the tab
/// active before) loses its find highlights. Refreshes the window title / icon and the header.
pub fn show_active(handle: &AppHandle, window: &str, previous: Option<u64>) {
    let Some((active, loaded)) = header::active_tab_loaded(handle, window) else {
        return;
    };
    if let Some(previous) = previous.and_then(|id| content(handle, window, id)) {
        crate::find::clear(&previous);
    }
    // Hidden first: Linux packs visible webviews in the window's `GtkBox`.
    for id in header::tab_ids(handle, window) {
        if id != active {
            if let Some(webview) = content(handle, window, id) {
                let _ = webview.hide();
            }
        }
    }
    if let Some(webview) = content(handle, window, active) {
        if loaded {
            let _ = webview.show();
        }
        let _ = webview.set_focus();
    }
    header::active_changed(handle, window);
}

/// Makes tab `id` of `window` active.
pub fn select(handle: &AppHandle, window: &str, id: u64) {
    let previous = header::active_tab(handle, window);
    if header::select_tab(handle, window, id) {
        show_active(handle, window, previous);
    }
}

/// Closes tab `id` of `window`. The last tab stays, except an app tab of the browser window,
/// replaced by the home page.
pub fn close(handle: &AppHandle, window: &str, id: u64) {
    if browser::is_browser(window) && header::tab_ids(handle, window) == [id] {
        if header::tab_app(handle, &window::content_label(window, id)).is_some() {
            browser::replace_later(handle, window, id, None);
        }
        return;
    }
    let was_active = header::active_tab(handle, window) == Some(id);
    if !header::remove_tab(handle, window, id) {
        return;
    }
    if let Some(webview) = content(handle, window, id) {
        let _ = webview.close();
    }
    if was_active {
        show_active(handle, window, None);
    } else {
        header::push_state(handle, window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(n: usize) -> (Tabs, Vec<u64>) {
        let mut tabs = Tabs::default();
        let url = Url::parse("https://a.com").unwrap();
        for _ in 0..n {
            tabs.insert(Tab::new(&url, None), Place::End, false);
        }
        let ids = tabs.iter().map(|t| t.id).collect();
        (tabs, ids)
    }

    fn order(tabs: &Tabs) -> Vec<u64> {
        tabs.iter().map(|t| t.id).collect()
    }

    #[test]
    fn opened_tabs_follow_their_page_in_order() {
        let (mut tabs, ids) = make(3);
        assert!(tabs.is_active(ids[0]));
        let url = Url::parse("https://a.com").unwrap();
        let (a, b) = (Tab::new(&url, None), Tab::new(&url, None));
        let (ia, ib) = (a.id, b.id);
        tabs.insert(a, Place::Opened, false);
        tabs.insert(b, Place::Opened, false);
        assert_eq!(order(&tabs), [ids[0], ia, ib, ids[1], ids[2]]);
        assert!(tabs.is_active(ids[0]));
        // Selecting another tab resets the run.
        tabs.select(ids[2]);
        let c = Tab::new(&url, None);
        let ic = c.id;
        tabs.insert(c, Place::Opened, true);
        assert_eq!(order(&tabs), [ids[0], ia, ib, ids[1], ids[2], ic]);
        assert!(tabs.is_active(ic));
    }

    #[test]
    fn closing_activates_a_neighbour() {
        let (mut tabs, ids) = make(3);
        tabs.select(ids[1]);
        tabs.remove(ids[1]).unwrap();
        assert!(tabs.is_active(ids[2]));
        tabs.remove(ids[2]).unwrap();
        assert!(tabs.is_active(ids[0]));
        // The last tab stays.
        assert!(tabs.remove(ids[0]).is_none());
        let (mut tabs, ids) = make(3);
        tabs.select(ids[2]);
        tabs.remove(ids[0]).unwrap();
        assert!(tabs.is_active(ids[2]));
    }

    #[test]
    fn home_tabs_have_default_zoom() {
        let url = Url::parse("weboverlay://home").unwrap();
        let tab = Tab::new(&url, None);
        assert!(tab.app.is_none());
        assert_eq!(tab.zoom, 1.0);
    }

    #[test]
    fn cycling_and_indexes() {
        let (mut tabs, ids) = make(3);
        tabs.select(ids[0]);
        assert_eq!(tabs.relative(1), Some(ids[1]));
        assert_eq!(tabs.relative(-1), Some(ids[2]));
        assert_eq!(tabs.nth(1), Some(ids[1]));
        assert_eq!(tabs.nth(usize::MAX), Some(ids[2]));
        assert!(!tabs.select(ids[0]));
    }
}
