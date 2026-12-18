//! App windows: an undecorated window holding the header webview (local, `dist/header.html`)
//! above the content webview (the remote site). Popups are plain decorated webview windows.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use anyhow::Result;
use tauri::webview::{NewWindowFeatures, NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::window::{Color, WindowBuilder};
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, Rect, Theme, Url, Webview, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, Window, WindowEvent, Wry,
};

use crate::browser;
use crate::config::{AppConfig, HexColor};
use crate::crash;
use crate::download;
use crate::header;
use crate::icon;
use crate::inject::TAB_REQUEST;
use crate::tabs;
use crate::vault;

pub const HEADER_HEIGHT: f64 = 30.0;
/// Header of the browser window: tab strip, toolbar and bookmarks bar (`dist/header.html`).
pub const BROWSER_HEADER_HEIGHT: f64 = 94.0;

/// Header height of window `window`.
pub fn header_height(window: &str) -> f64 {
    if browser::is_browser(window) {
        BROWSER_HEADER_HEIGHT
    } else {
        HEADER_HEIGHT
    }
}

/// `--bg` of the local pages (light, dark), painted before they load to avoid a white flash.
pub const HEADER_BG: (Color, Color) =
    (Color(0xf3, 0xf4, 0xf6, 0xff), Color(0x1f, 0x29, 0x37, 0xff));
pub const PAGE_BG: (Color, Color) = (Color(0xff, 0xff, 0xff, 0xff), Color(0x11, 0x18, 0x27, 0xff));

static POPUP_COUNTER: AtomicUsize = AtomicUsize::new(0);

pub struct AppWindow {
    pub config: AppConfig,
    pub scripts: Vec<String>,
    /// Decoded `icon` of the config (replaces the favicon).
    pub icon: Option<tauri::image::Image<'static>>,
    /// `icon` as a `data:` URL, for the header.
    pub icon_url: Option<String>,
    pub profile_dir: PathBuf,
    /// Absolute path of the config file the app comes from (empty for `web`).
    pub config_path: PathBuf,
    /// Free browsing tab of the browser window (`browser::web_app`): no config, every host
    /// allowed, no vault / editor.
    pub web: bool,
}

pub fn header_label(window: &str) -> String {
    format!("{window}:header")
}

/// Content webview of tab `tab` of window `window`.
pub fn content_label(window: &str, tab: u64) -> String {
    format!("{window}:content-{tab}")
}

/// `(window label, tab id)` of a content webview label.
pub fn parse_content_label(label: &str) -> Option<(&str, u64)> {
    let (window, tab) = label.rsplit_once(":content-")?;
    Some((window, tab.parse().ok()?))
}

/// The `(light, dark)` color matching the system theme of `window`.
pub fn theme_color(window: &Window, (light, dark): (Color, Color)) -> Color {
    match window.theme() {
        Ok(Theme::Dark) => dark,
        _ => light,
    }
}

/// Window controls of the undecorated local windows (launcher, editor), whose page draws the
/// title bar. Returns whether the window is maximized.
pub fn window_action(window: &Window, action: &str) -> Result<bool, String> {
    let result = match action {
        "state" => Ok(()),
        "minimize" => window.minimize(),
        "toggle_maximize" => match window.is_maximized() {
            Ok(true) => window.unmaximize(),
            _ => window.maximize(),
        },
        "close" => window.close(),
        "start_dragging" => window.start_dragging(),
        _ => return Err(format!("unknown action {action:?}")),
    };
    result.map_err(|e| e.to_string())?;
    window.is_maximized().map_err(|e| e.to_string())
}

/// `on_page_load` handler for windows built with `.visible(false)`: shows them once their local
/// page has loaded, so the webview's white background never flashes on screen.
pub fn show_when_loaded(window: WebviewWindow, payload: tauri::webview::PageLoadPayload<'_>) {
    if payload.event() == PageLoadEvent::Finished {
        let _ = window.show();
    }
}

/// Settings shared by the content webview and popups (`WebviewBuilder` / `WebviewWindowBuilder`
/// of webview `$label`). Downloads are tracked natively (`download::setup`).
macro_rules! configure {
    ($builder:expr, $label:expr, $window:expr, $handle:expr, $app:expr) => {{
        let app: &Arc<AppWindow> = $app;
        let label: String = $label;
        let window: String = $window;
        let mut builder = $builder
            .data_directory(app.profile_dir.clone())
            .on_navigation({
                let app = app.clone();
                let handle = $handle.clone();
                let label = label.clone();
                move |url| allow_navigation(&handle, &app, &label, url)
            })
            .on_new_window({
                let app = app.clone();
                let handle = $handle.clone();
                move |url, features| new_window(&handle, &app, &window, &label, url, features)
            });
        if let Some(ua) = &app.config.user_agent {
            builder = builder.user_agent(ua);
        }
        for script in &app.scripts {
            builder = builder.initialization_script(script.clone());
        }
        builder
    }};
}

pub fn open(handle: &AppHandle, app: Arc<AppWindow>) -> Result<()> {
    let label = app.config.name.clone();
    let mut builder = WindowBuilder::new(handle, &label)
        .title(app.config.title.as_deref().unwrap_or(&app.config.name))
        .inner_size(app.config.width, app.config.height)
        .decorations(false)
        .maximized(app.config.maximized)
        // Shown once the header has loaded: no blank window while the webviews start.
        .visible(false);
    if app.config.center {
        builder = builder.center();
    }
    let window = builder.build()?;
    icon::apply_configured(&window, &app);
    icon::set_app_id(&window, &app);
    header::register(handle, &label, Some(app.clone()));
    // Same data directory as the content: one browser environment per app.
    let header_view = header_builder(&window, app.profile_dir.clone())
        .background_color(match app.config.header.color {
            Some(HexColor(r, g, b)) => Color(r, g, b, 0xff),
            None => theme_color(&window, HEADER_BG),
        })
        .initialization_script(header::setup_script(&app.config.header, false));
    add_header(&window, header_view)?;
    open_tab(
        &window,
        &app,
        app.config.url.clone(),
        tabs::Place::End,
        true,
    )?;
    Ok(())
}

/// The browser window (`browser::LABEL`): apps open in its tabs, the first one is the home page.
pub fn open_browser(handle: &AppHandle) -> Result<()> {
    let window = WindowBuilder::new(handle, browser::LABEL)
        .title("WebOverlay")
        .inner_size(1200.0, 800.0)
        .min_inner_size(480.0, 300.0)
        .center()
        .decorations(false)
        .visible(false)
        .build()?;
    icon::set_launcher_id(&window);
    header::register(handle, browser::LABEL, None);
    let header_view = header_builder(&window, browser::profile_dir()?)
        .background_color(theme_color(&window, HEADER_BG))
        .initialization_script(header::setup_script(&Default::default(), true));
    add_header(&window, header_view)?;
    open_home_tab(&window, tabs::Place::End, true)?;
    browser::refresh_bookmarks_later(handle);
    Ok(())
}

fn header_builder(window: &Window, profile_dir: PathBuf) -> WebviewBuilder<Wry> {
    // Shows through the content area until the site has loaded.
    let _ = window.set_background_color(Some(theme_color(window, PAGE_BG)));
    WebviewBuilder::new(
        header_label(window.label()),
        WebviewUrl::App("header.html".into()),
    )
    .data_directory(profile_dir)
    .on_page_load(|webview, payload| {
        if payload.event() == PageLoadEvent::Finished {
            let _ = webview.window().show();
            let handle = webview.app_handle();
            header::push_state(handle, webview.window().label());
            header::push_bookmarks(handle, webview.window().label());
        }
    })
}

/// Adds the header webview to `window` and the window event handlers.
fn add_header(window: &Window, header_view: WebviewBuilder<Wry>) -> Result<()> {
    let (header_rect, _) = layout_rects(window)?;
    let header_webview = window.add_child(header_view, header_rect.position, header_rect.size)?;
    #[cfg(target_os = "linux")]
    fix_header_height(&header_webview);
    #[cfg(target_os = "linux")]
    attach_resize_handler(&header_webview);
    #[cfg(target_os = "linux")]
    header::native_menu::setup(&header_webview);
    crash::setup(&header_webview);

    window.on_window_event({
        let window = window.clone();
        move |event| match event {
            WindowEvent::Resized(_) => {
                relayout(&window);
                header::push_state(window.app_handle(), window.label());
            }
            WindowEvent::Focused(true) if browser::is_browser(window.label()) => {
                // Configs may have been edited or added meanwhile.
                browser::refresh_bookmarks_later(window.app_handle());
            }
            WindowEvent::Destroyed => header::unregister(window.app_handle(), window.label()),
            _ => {}
        }
    });
    Ok(())
}

/// Opens `url` in a new tab (content webview) of app window `window`, placed at `place` and
/// made the active tab when `select`. Built hidden: shown on its first `Finished` when active.
pub fn open_tab(
    window: &Window,
    app: &Arc<AppWindow>,
    url: Url,
    place: tabs::Place,
    select: bool,
) -> Result<Webview> {
    let handle = window.app_handle();
    let id = header::add_tab(
        handle,
        window.label(),
        &url,
        Some(app.clone()),
        place,
        select,
    )
    .ok_or_else(|| anyhow::anyhow!("unknown window {}", window.label()))?;
    let label = content_label(window.label(), id);
    let content_view = configure!(
        WebviewBuilder::new(&label, WebviewUrl::External(url)),
        label.clone(),
        window.label().to_owned(),
        handle,
        app
    )
    .on_page_load(|webview, payload| {
        let handle = webview.app_handle();
        if payload.event() == PageLoadEvent::Started {
            header::set_failure(handle, webview.label(), None);
        }
        if payload.event() == PageLoadEvent::Finished {
            // Hidden until then: WebView2 / WebKit paint white before the first frame.
            if header::set_loaded(handle, webview.label()) {
                let _ = webview.show();
            }
            header::refresh_favicon(&webview);
            vault::autofill(&webview);
            crate::find::page_loaded(&webview);
        }
        header::set_page(handle, webview.label(), None, Some(payload.url()));
    })
    .on_document_title_changed(|webview, title| {
        // SPAs change the URL without a page load: refresh it along with the title.
        let url = webview.url().ok();
        header::set_page(
            webview.app_handle(),
            webview.label(),
            Some(title),
            url.as_ref(),
        );
        // SPAs may swap the icon too (e.g. unread counters).
        header::refresh_favicon(&webview);
    });

    let content = add_content(window, id, content_view)?;
    download::setup(
        &content,
        download::Owner {
            window: window.clone(),
            app: app.clone(),
        },
        None,
    );
    if app.config.zoom != 1.0 {
        let _ = content.set_zoom(app.config.zoom);
    }
    show_new_tab(window, select);
    Ok(content)
}

/// Opens the home page (`dist/launcher.html`, app list) in a new tab of the browser window.
/// Local page: no user scripts, no navigation away, it may call the `launcher_*` commands.
pub fn open_home_tab(window: &Window, place: tabs::Place, select: bool) -> Result<Webview> {
    let handle = window.app_handle();
    let url: Url = "weboverlay://home".parse().expect("valid url");
    let id = header::add_tab(handle, window.label(), &url, None, place, select)
        .ok_or_else(|| anyhow::anyhow!("unknown window {}", window.label()))?;
    let label = content_label(window.label(), id);
    let content_view = WebviewBuilder::new(&label, WebviewUrl::App("launcher.html".into()))
        .data_directory(browser::profile_dir()?)
        .background_color(theme_color(window, PAGE_BG))
        // Links of the home page (none) never leave it.
        .on_navigation(|url| matches!(url.scheme(), "tauri" | "http" | "https") && is_local(url))
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_page_load(|webview, payload| {
            if payload.event() == PageLoadEvent::Finished
                && header::set_loaded(webview.app_handle(), webview.label())
            {
                let _ = webview.show();
            }
        });
    let content = add_content(window, id, content_view)?;
    show_new_tab(window, select);
    Ok(content)
}

/// URL of the local pages (`tauri://localhost` on Linux, `http(s)://tauri.localhost` on Windows).
fn is_local(url: &Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "tauri.localhost"))
}

/// Adds content webview `content_view` of tab `id` to `window`, hidden until its first load.
fn add_content(window: &Window, id: u64, content_view: WebviewBuilder<Wry>) -> Result<Webview> {
    let handle = window.app_handle();
    let (_, content_rect) = layout_rects(window)?;
    let content = match window.add_child(content_view, content_rect.position, content_rect.size) {
        Ok(content) => content,
        Err(e) => {
            header::remove_tab(handle, window.label(), id);
            return Err(e.into());
        }
    };
    #[cfg(target_os = "linux")]
    attach_resize_handler(&content);
    content.hide()?;
    crash::setup(&content);
    crate::find::setup(&content);
    Ok(content)
}

fn show_new_tab(window: &Window, select: bool) {
    let handle = window.app_handle();
    if select {
        tabs::show_active(handle, window.label(), None);
    } else {
        header::push_state(handle, window.label());
    }
}

fn layout_rects(window: &Window) -> tauri::Result<(Rect, Rect)> {
    let size = window
        .inner_size()?
        .to_logical::<f64>(window.scale_factor()?);
    let header_height = header_height(window.label()).min(size.height);
    let header = Rect {
        position: LogicalPosition::new(0.0, 0.0).into(),
        size: LogicalSize::new(size.width, header_height).into(),
    };
    let content = Rect {
        position: LogicalPosition::new(0.0, header_height).into(),
        size: LogicalSize::new(size.width, size.height - header_height).into(),
    };
    Ok((header, content))
}

/// Linux packs child webviews in the window's `GtkBox`, ignoring bounds and sharing the
/// height equally: make the header a fixed-height, non-expanding child instead.
#[cfg(target_os = "linux")]
fn fix_header_height(header: &tauri::Webview) {
    let height = header_height(header.window().label());
    let _ = header.with_webview(move |webview| {
        use gtk::prelude::*;
        let widget = webview.inner();
        widget.set_size_request(-1, height as i32);
        if let Some(parent) = widget.parent().and_then(|p| p.downcast::<gtk::Box>().ok()) {
            parent.set_child_packing(&widget, false, true, 0, gtk::PackType::Start);
        }
    });
}

/// Width of the resize border of undecorated windows (logical pixels, as Tauri's).
#[cfg(target_os = "linux")]
const RESIZE_INSET: i32 = 5;

/// Tauri resizes undecorated windows from their borders on Linux only for window-content webviews,
/// and with its `unstable` feature every webview is a child, `WebviewWindow`s included: same
/// handler on the header and content webviews of app windows, the launcher and the editor.
#[cfg(target_os = "linux")]
pub fn attach_resize_handler(webview: &tauri::Webview) {
    let _ = webview.with_webview(|webview| {
        use gtk::gdk::{EventMask, WindowEdge};
        use gtk::glib::Propagation;
        use gtk::prelude::*;

        let webview = webview.inner();
        webview.add_events(
            EventMask::POINTER_MOTION_MASK
                | EventMask::BUTTON1_MOTION_MASK
                | EventMask::BUTTON_PRESS_MASK,
        );
        // Toplevel GDK window when it can be resized from its borders, and the edge under the
        // pointer (root coordinates), if any.
        fn edge_at(
            widget: &gtk::Widget,
            (x, y): (f64, f64),
        ) -> Option<(gtk::gdk::Window, WindowEdge)> {
            let toplevel = widget.toplevel()?.downcast::<gtk::Window>().ok()?;
            if toplevel.is_decorated() || !toplevel.is_resizable() || toplevel.is_maximized() {
                return None;
            }
            let window = toplevel.window()?;
            let (left, top) = window.position();
            let (x, y) = (x as i32 - left, y as i32 - top);
            let border = window.scale_factor() * RESIZE_INSET;
            let (w, h) = (window.width(), window.height());
            let (west, east) = (x < border, x >= w - border);
            let (north, south) = (y < border, y >= h - border);
            let edge = match (north, south, west, east) {
                (true, _, true, _) => WindowEdge::NorthWest,
                (true, _, _, true) => WindowEdge::NorthEast,
                (_, true, true, _) => WindowEdge::SouthWest,
                (_, true, _, true) => WindowEdge::SouthEast,
                (true, ..) => WindowEdge::North,
                (_, true, ..) => WindowEdge::South,
                (.., true, _) => WindowEdge::West,
                (.., true) => WindowEdge::East,
                _ => return None,
            };
            Some((window, edge))
        }

        webview.connect_motion_notify_event(|webview, event| {
            use gtk::gdk::CursorType;
            let (Some((_, edge)), Some(gdk_window)) = (
                edge_at(webview.upcast_ref(), event.root()),
                webview.window(),
            ) else {
                return Propagation::Proceed;
            };
            let cursor = match edge {
                WindowEdge::NorthWest => CursorType::TopLeftCorner,
                WindowEdge::NorthEast => CursorType::TopRightCorner,
                WindowEdge::SouthWest => CursorType::BottomLeftCorner,
                WindowEdge::SouthEast => CursorType::BottomRightCorner,
                WindowEdge::North => CursorType::TopSide,
                WindowEdge::South => CursorType::BottomSide,
                WindowEdge::West => CursorType::LeftSide,
                _ => CursorType::RightSide,
            };
            let cursor = gtk::gdk::Cursor::for_display(&gdk_window.display(), cursor);
            gdk_window.set_cursor(cursor.as_ref());
            Propagation::Stop
        });

        webview.connect_button_press_event(|webview, event| {
            if event.button() != 1 {
                return Propagation::Proceed;
            }
            let (x, y) = event.root();
            let Some((window, edge)) = edge_at(webview.upcast_ref(), (x, y)) else {
                return Propagation::Proceed;
            };
            window.begin_resize_drag(edge, 1, x as i32, y as i32, event.time());
            Propagation::Stop
        });
    });
}

/// Bounds of child webviews on Windows/macOS (no-op on Linux, see `fix_header_height`).
fn relayout(window: &Window) {
    let Ok((header_rect, content_rect)) = layout_rects(window) else {
        return;
    };
    let handle = window.app_handle();
    if let Some(webview) = handle.get_webview(&header_label(window.label())) {
        let _ = webview.set_bounds(header_rect);
    }
    for webview in tabs::contents(handle, window.label()) {
        let _ = webview.set_bounds(content_rect);
    }
}

fn is_internal_scheme(url: &Url) -> bool {
    matches!(url.scheme(), "about" | "data" | "blob" | "javascript")
}

fn is_allowed(config: &AppConfig, url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url
            .host_str()
            .is_some_and(|host| config.is_host_allowed(host))
}

pub fn open_external(url: &Url) {
    if let Err(e) = tauri_plugin_opener::open_url(url.as_str(), None::<&str>) {
        eprintln!("weboverlay: cannot open {url} externally: {e}");
    }
}

fn allow_navigation(handle: &AppHandle, app: &AppWindow, webview: &str, url: &Url) -> bool {
    if is_internal_scheme(url) || is_allowed(&app.config, url) || download::is_expected(url) {
        return true;
    }
    leave(handle, app, webview, url);
    false
}

/// `url` is outside the allowed hosts: a download is loaded in `webview` (which saves it and
/// stays on its page), anything else opens in the system browser. Probed from a thread.
fn leave(handle: &AppHandle, app: &AppWindow, webview: &str, url: &Url) {
    if !matches!(url.scheme(), "http" | "https") {
        open_external(url);
        return;
    }
    let (handle, webview, url) = (handle.clone(), webview.to_owned(), url.clone());
    let user_agent = app.config.user_agent.clone();
    std::thread::spawn(move || {
        if download::probe(&url, user_agent.as_deref()) {
            if let Some(webview) = handle.get_webview(&webview) {
                if webview.navigate(url.clone()).is_ok() {
                    return;
                }
            }
        }
        open_external(&url);
    });
}

/// Tab asked for by `inject::TABS_SCRIPT`: `(url, background)`.
fn tab_request(url: &Url) -> Option<(Url, bool)> {
    if url.scheme() != "about" {
        return None;
    }
    let request = url.fragment()?.strip_prefix(TAB_REQUEST)?;
    let (place, target) = request.split_once('&')?;
    let background = match place {
        "bg" => true,
        "fg" => false,
        _ => return None,
    };
    let target = percent_encoding::percent_decode_str(target)
        .decode_utf8()
        .ok()?;
    Some((Url::parse(&target).ok()?, background))
}

/// `window.open` / `target="_blank"` from webview `opener`: links opened in a tab
/// (`tab_request`) get one in the app window, allowed hosts get a real popup (keeps
/// `window.opener`, needed for OAuth flows), everything else is left to `leave`.
fn new_window(
    handle: &AppHandle,
    app: &Arc<AppWindow>,
    window: &str,
    opener: &str,
    url: Url,
    features: NewWindowFeatures,
) -> NewWindowResponse<Wry> {
    if let Some((url, background)) = tab_request(&url) {
        if is_allowed(&app.config, &url) {
            tabs::open_later(handle, window, app.clone(), url, background);
        } else {
            leave(handle, app, opener, &url);
        }
        return NewWindowResponse::Deny;
    }
    if !is_allowed(&app.config, &url) && url.scheme() != "about" {
        leave(handle, app, opener, &url);
        return NewWindowResponse::Deny;
    }
    let label = format!(
        "{}-popup-{}",
        app.config.name,
        POPUP_COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let blank = WebviewUrl::External("about:blank".parse().expect("valid url"));
    let result = configure!(
        WebviewWindowBuilder::new(handle, &label, blank),
        label.clone(),
        window.to_owned(),
        handle,
        app
    )
    .window_features(features)
    .title(url.as_str())
    .on_document_title_changed(|window, title| {
        let _ = window.set_title(&title);
    })
    .build();
    match result {
        Ok(popup) => {
            icon::set_app_id(&popup.as_ref().window(), app);
            if let Some(image) = &app.icon {
                icon::set_window_icon(&popup.as_ref().window(), image.clone());
            }
            let parent = handle
                .get_window(window)
                .unwrap_or_else(|| popup.as_ref().window());
            download::setup(
                popup.as_ref(),
                download::Owner {
                    window: parent,
                    app: app.clone(),
                },
                Some(popup.clone()),
            );
            crash::setup(popup.as_ref());
            if app.config.zoom != 1.0 {
                let _ = popup.set_zoom(app.config.zoom);
            }
            NewWindowResponse::Create { window: popup }
        }
        Err(e) => {
            eprintln!("weboverlay: cannot open popup for {url}: {e}");
            NewWindowResponse::Deny
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_labels() {
        assert_eq!(content_label("my-app", 3), "my-app:content-3");
        assert_eq!(parse_content_label("my-app:content-3"), Some(("my-app", 3)));
        assert_eq!(parse_content_label("my-app:header"), None);
        assert_eq!(parse_content_label("my-app:content-x"), None);
        assert_eq!(parse_content_label("my-app-popup-1"), None);
    }

    #[test]
    fn tab_requests() {
        let parse = |s: &str| tab_request(&Url::parse(s).unwrap());
        let (url, background) =
            parse("about:blank#weboverlay-tab=bg&https%3A%2F%2Fa.com%2Fx%3Fy%3D1%23z").unwrap();
        assert_eq!(url.as_str(), "https://a.com/x?y=1#z");
        assert!(background);
        assert!(
            !parse("about:blank#weboverlay-tab=fg&https%3A%2F%2Fa.com")
                .unwrap()
                .1
        );
        assert_eq!(parse("about:blank"), None);
        assert_eq!(
            parse("about:blank#weboverlay-tab=xx&https%3A%2F%2Fa.com"),
            None
        );
        assert_eq!(
            parse("https://a.com/#weboverlay-tab=bg&https%3A%2F%2Fb.com"),
            None
        );
    }
}
