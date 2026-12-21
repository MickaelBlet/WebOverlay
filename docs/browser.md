# Browser window

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="images/browser-dark.svg"><img src="images/browser.svg" alt="Browser window: tabs, toolbar, bookmarks bar and the home page"></picture></p>

`weboverlay` without `--config` opens the browser window: a tab strip, a toolbar (back, forward,
reload, home, address, zoom, downloads, vault, edit, devtools, open in browser) and a **bookmarks
bar** listing your apps. Each app opens in a **tab** of this window, with everything its config
sets: scripts, styles, isolated profile (cookies, storage), allowed hosts, user agent, zoom, vault,
icon and header color (the header takes the colors of the active tab's app).

<p align="center"><img src="images/browser-app.svg" alt="An app tab of the browser window, header in the app's colors"></p>

- **Bookmarks bar**: every listed app (see the home page below), sorted by title. Click: opens the
  app in place of the home tab when it is the active tab, else in a new tab; `Ctrl` / `Shift` /
  middle click: in a background tab. Apps without room in the bar are in the `»` menu at its right.
  The bar is refreshed when the window gets the focus (configs edited, created or imported
  meanwhile). A config error (invalid TOML, missing script...) shows in red in the bar.
- **Tabs**: always shown. `+` / `Ctrl+T` opens a home tab. Links of an app open in a tab of the
  same app (middle click, `Ctrl+click`, `target="_blank"`); other shortcuts and behaviour as in the
  [app window](app-window.md#tabs). Closing the last app tab leaves a home tab. Maximized, the tabs reach the top edge of the screen.
- **Address field** (click on it, or right click → `Edit URL…`): navigates the active tab, takes
  an address or a search (see [Web tabs](#web-tabs)). In an app tab, hosts outside the app's
  `allowed_hosts` open in the system browser, as in the app window; in the home tab, the address
  or search opens in a web tab.
- **Edit** opens the editor of the active tab's config in its own window; its `Restart` opens the
  app in a separate app window (`--config`), the browser tab keeps the scripts it was opened with:
  close and reopen the tab to pick up the changes.
- `weboverlay --config <path>` still opens one app in its own window (desktop shortcuts, pinned
  taskbar buttons), see [App window](app-window.md).

## Web tabs

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="images/browser-web-dark.svg"><img src="images/browser-web.svg" alt="A web tab of the browser window, with the Create app button"></picture></p>

An address or a search typed in the home tab (address field, or the home page search field) opens
in a **web tab**: a plain browser tab without config, where every host is allowed (links, popups
and OAuth logins stay in the window). Web tabs share the profile (cookies, storage) of the home
tab, have no vault, no editor and no user scripts; `Home` goes back to the home page.

- **Address or search**: text with a scheme, a dot, `localhost` or a port and no space
  (`example.com/a`, `localhost:8000`, `intranet:8080`) is an address (`https://` added when there
  is no scheme); anything else is searched.
- **Search engine**: Google by default. Set it in the `Configs` menu of the home page, `Search
  engine` field: an http(s) URL where `%s` stands for the searched text (for instance
  `https://duckduckgo.com/?q=%s`); empty = Google. Stored in
  `<local data dir>/weboverlay/settings.json`.
- **Create app** (square `+` button of the toolbar, web tabs only): native "save as" dialog
  (`<name>.toml` in the user config folder), then writes a config for the current page: `name` from
  the host (`mail.google.com` → `mail-google`), `title` = page title, `url` = current page,
  followed by every optional key, commented. The config is added to the home page and the
  bookmarks (like `New config…`), the tab is reopened as this app (its own profile: log in again),
  and the config opens in the [editor](editor.md). `allowed_hosts` defaults to the host of the URL:
  add the other hosts the site needs there (login pages, CDNs...).

## Home page

The home tab is one grid of app tiles: the recent apps (the last 10 opened, from the browser
window or the command line, stored in `<local data dir>/weboverlay/recent.json`) and the apps of the
other local configs (every `*.toml` of `<config dir>/weboverlay/` and next to the executable or the
`.AppImage` file, configs created or imported from the home page). Each app is listed once; recent
apps no longer in their config are greyed out (and left out of the bookmarks bar).

Tiles are sorted by name A→Z by default; the sort menu at the right of the status bar switches to
Z→A or to recently opened first (recent apps newest first, then the config apps in config order),
and the choice is remembered.

One click opens the app in place of the home tab; `Ctrl` / `Shift` / middle click opens it in a
background tab and keeps the home tab.
Tiles show the app `icon` from the config, else the app favicon: the last one seen by the app
(cached as `<local data dir>/weboverlay/icons/<id>.png`), else the site's `/favicon.ico`, else a letter.

- **Search**: type anywhere to filter on title, app name and host; `Enter` opens the first match,
  `Esc` clears. Arrow keys move between tiles. When no app matches, `Enter` opens the text as an
  address or a web search in a [web tab](#web-tabs) (also the `Open …` / `Search the web for …`
  button under the grid, `Ctrl` / `Shift` / middle click: background tab).
- **App menu** (`⋯` on hover, right click or the menu key): `Open`, `Edit config` (in its own window),
  `Create desktop shortcut` (Linux), `Remove from recent`.
- **Create desktop shortcut** (Linux only): writes
  `~/.local/share/applications/weboverlay-<name>.desktop`, so the app shows in the applications
  menu and can be added to the dock favorites, grouped with its running window. Icon: the config
  `icon`, else the site favicon. Run it again after moving the executable or the config, or
  changing the app `title` / `icon`; delete the file to remove the shortcut. See
  [Linux desktop shortcut](app-window.md#linux-desktop-shortcut).
- **Configs** menu in the header: **Folder config** (`config.toml` next to the executable, when
  present), **User config** (`<config dir>/weboverlay/config.toml`) and the configs created with
  `New config…` or imported, with their path, errors (the button shows how many configs are
  invalid), the app title, `Open` and `Edit` (`Create` when missing: the file is created from the
  same commented example as `New config…`, then opened in the editor). At the end, the **Search
  engine** of the [web tabs](#web-tabs).
- **New config…** (`+` button at the bottom right): native "save as" dialog; the file is created from
  a commented example of every key unless it exists, then opened in the [editor](editor.md). These
  configs are stored in `<local data dir>/weboverlay/configs.json`; `Forget` removes one from the
  list (the file is kept).
- **Import…** (import button at the bottom right, left of `+`): native open dialog; adds existing
  config files to the list (several can be selected at once) (same list as `New config…`, the file stays where it is).
