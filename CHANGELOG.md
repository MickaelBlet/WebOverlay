# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.15] - 2026-12-21

### Added

- Vault: one login can be used on several sites (`Also on` field of the login form, one URL per line); it is matched and filled on each of them. See [Vault](docs/vault.md).
- Home page: `Import…` accepts several config files at once.

## [0.2.14] - 2026-12-18

### Changed

- `weboverlay` without `--config` now opens a browser window instead of the launcher: a tab strip, a toolbar with an address field, and a bookmarks bar listing your apps. A bookmark opens its app in a tab of this window (in place of the home tab, or in a background tab with `Ctrl` / `Shift` / middle click), with its own scripts, styles, profile, allowed hosts, zoom, vault and icon; the header takes the colors of the active tab's app. The home tab (`+`, `Ctrl+T`) is the former launcher grid, where configs are still created, imported and edited. Bookmarks without room in the bar are in a `»` menu. `weboverlay --config <path>` still opens one app in its own window. See [Browser window](docs/browser.md). Maximized, its tabs can be clicked from the top edge of the screen.

### Added

- Browser window: browse any site from the home tab. Type an address or a search in the address field or in the home page search field (`Enter` when no app matches, or the `Open …` / `Search the web for …` button): it opens in a web tab, without config, where every host is allowed (profile shared with the home tab, no vault). Text that isn't an address is searched with Google by default; the search engine (`%s` = searched text) is set in the `Configs` menu of the home page. See [Browser window](docs/browser.md#web-tabs).
- Vault: `[app.vault] shared = "<name>"` gives several apps one shared vault (same logins in every app with the same name, from any config file); without it, each app keeps its own vault. The vault window shows `Shared: <name>`. See [Vault](docs/vault.md#shared-vault).
- Browser window: the `Create app` button of a web tab saves a config for the current page (name from the host, page title, URL, and the commented optional keys), adds it to the home page and the bookmarks, reopens the tab as this app and opens the config in the editor.

### Fixed

- Tabs: a long page title no longer wraps onto several lines; it is cut with `…`.

## [0.2.13] - 2026-12-08

### Added

- Tabs in the app window: middle click (or `Ctrl+click`) on a link opens it in a new tab and switches to it (with `Shift`: in the background), links with a target (`target="_blank"`) open in a new tab instead of a popup window. Once there are two tabs, the header shows them in place of the title: click to switch, middle click or `×` to close, `+` for a new tab on the home page. Maximized, the tabs can be clicked from the top edge of the screen. Shortcuts: `Ctrl+T`, `Ctrl+W`, `Ctrl+Tab` / `Ctrl+Shift+Tab`, `Ctrl+PageDown` / `Ctrl+PageUp`, `Ctrl+1`..`Ctrl+8`, `Ctrl+9` (last tab). Each tab has its own zoom, find and crash state; the window title and icon follow the active tab. `window.open` from page scripts still opens a popup window (OAuth logins keep `window.opener`). See [App window](docs/app-window.md#tabs).

## [0.2.12] - 2026-12-01

### Added

- Linux: each app has its own window class, `weboverlay-<name>` (X11 `WM_CLASS`, Wayland `app_id`) instead of `weboverlay` for all of them, so a `.desktop` file (`StartupWMClass=weboverlay-<name>`) gives an app its own menu entry, dock / taskbar favorite and icon. See [App window](docs/app-window.md#linux-desktop-shortcut).
- Launcher (Linux): `Create desktop shortcut` in the app menu writes `~/.local/share/applications/weboverlay-<name>.desktop` (title, configured icon or favicon, `--config` of the app), so the app shows in the applications menu and can be added to the dock favorites.

### Fixed

- AppImage on Linux without a usable GPU: a page with any animation (Artifactory's loading spinner, a busy button, ...) no longer keeps a CPU core at 100 % and slows down typing, scrolling and loading. The bundled Mesa had no llvmpipe (built without LLVM) and fell back to its much slower single-threaded renderer; it now bundles Mesa with llvmpipe (compositor about 100 % → 12 % of a core on a spinner). The AppImage grows by about 23 MB.

## [0.2.11] - 2026-11-24

### Fixed

- Linux without a usable GPU (virtual machine without 3D acceleration): pages render much faster (about 3 times on pages that repaint a lot). WebKit now paints pages on the CPU with one thread per core, Mesa's software renderer only composites them; accelerated compositing is kept, so pages such as Artifactory no longer crash. `WEBKIT_SKIA_*` variables already set are kept.
- Linux without a usable GPU: a page with a never-ending animation (a loading spinner, ...) no longer keeps a CPU core busy (about 75 % → 10 % for a small spinner): WebKit now redraws only the changed region of the page instead of the whole window (WebKitGTK 2.42 or later).

## [0.2.10] - 2026-11-24

### Added

- Find in page (`Ctrl+F`), VSCode style, on Linux and Windows: the header shows a find field with Match Case (`Alt+C`), Match Whole Word (`Alt+W`) and Use Regular Expression (`Alt+R`) toggles (remembered), `n of m` counter, `Enter` / `Shift+Enter` or `F3` / `Shift+F3` for next / previous, `Esc` closes. All matches are highlighted, the current one in orange; the search runs again when the page loads. It replaces the WebView2 find bar on Windows; Linux had none.

### Fixed

- Header: a page busy for a few seconds (e.g. a huge Jenkins console log) was reported as `Page not responding`, and its reload button stopped it. The header now waits until the page has not responded for 60 seconds.
- Linux without a usable GPU: some pages (e.g. Artifactory once logged in) crashed the page, or the whole app with the AppImage, a few seconds after loading. WebKitGTK's non-composited mode, which aborts as soon as a page needs a compositing layer, is no longer turned on; Mesa's software renderer is still used.
- Linux on Wayland: the right-click menu of the header page title (Copy URL / Edit URL…) did not open (GTK refused a menu without a parent window, or closed it right away).

## [0.2.9] - 2026-11-23

### Added

- Header: the downloads button shows a blue dot while a download is in progress and a green one when a download ended since the downloads window was last opened, so downloads opened automatically (`open_downloads`) are visible too.

### Fixed

- Linux: when WebKit's network process crashes, the page being loaded no longer shows `WebKit encountered an internal error`: it is loaded again; if it fails again within a minute, the header shows `Page load failed: network process crashed` with a reload button.

## [0.2.8] - 2026-11-06

### Added

- Header: a frozen page (no response to clicks or keys) shows `Page not responding`, cleared when it responds again; its reload button (or `F5` in the header) stops the page's web process and reloads it.

### Fixed

- A page whose web process crashes (out of memory, ...) no longer stays blank: it is reloaded; if it crashes again within a minute, the header shows `Page closed: out of memory` / `Page crashed` with a reload button instead of reloading in a loop. Popups are reloaded the same way, the header always.

## [0.2.7] - 2026-11-05

### Added

- User documentation in `docs/` with screenshots (getting started, configuration, app window, launcher, editor, vault, building, troubleshooting); the README is now a short overview.
- Documentation screenshots are SVG, in light and dark versions following the reader's theme, regenerated from the app pages by `scripts/screenshots.sh`.
- Header: right click on the page title for `Copy URL` and `Edit URL…` (the title turns into an address field; hosts outside `allowed_hosts` still open in the system browser).

## [0.2.6] - 2026-11-04

### Added

- Linux: `--password-store=basic` (as in Chromium) keeps the vault passwords in a plaintext file readable by the user only, for systems without a Secret Service; its logins are separate from the keyring ones. The launcher forwards it to the apps and editors it opens.

## [0.2.5] - 2026-11-04

### Added

- Vault: logins (site, username, password) saved in the system keyring (Secret Service on Linux, Credential Manager on Windows) and managed in a vault window. The header key button fills the login saved for the page into its login form, or opens the vault; `[app.vault] fill = "auto"` also fills it on page load. `vault` header item for `hide`. The config editor opens the vault too (key button, `WebOverlay: Manage Logins (Vault)` command), also without the app running.

## [0.2.4] - 2026-11-02

### Fixed

- Linux: app windows, the launcher and the editor can be resized from their borders and corners (Tauri's undecorated window resize handles are not attached to webviews created with its multiwebview `unstable` feature).
- Linux: much faster rendering without a usable GPU (virtual machine without 3D acceleration such as VMware, no GPU render node): WebKitGTK's accelerated compositing (and DMA-BUF renderer) is turned off and Mesa uses its software renderer directly, which also silences the `VMware: No 3D enabled` / `failed to create dri2 screen` messages. `WEBOVERLAY_GPU=1` keeps the GPU path, `WEBOVERLAY_GPU=0` forces the software one; `WEBKIT_*` / `LIBGL_ALWAYS_SOFTWARE` variables already set are kept.
- AppImage: no more `Failed to load module "canberra-gtk-module"` / `"pk-gtk-module"` messages (the host's `GTK_MODULES` cannot be loaded by the bundled GTK and is ignored).

## [0.2.3] - 2026-11-01

### Added

- Config editor: a Pin button (and the `View: Toggle Always on Top` command) keeps the editor window above the other windows.
- Config editor: new scripts and styles from the sidebar (`Ctrl+N`; an existing file is refused) or imported (copied next to the config), added to `config.toml` with its comments and layout kept; rename, remove from the config, delete, reveal in the file manager and copy path from the file context menu.
- Config editor: tabs, a second editor group side by side (`Ctrl+\`), a resizable and collapsible sidebar (`Ctrl+B`); open tabs and layout are restored per config.
- Config editor: rename the config file from its context menu (same directory); the launcher's recent and added configs follow.
- Config editor: closing the window or restarting with unsaved changes asks to save them.
- `center` app key: opens the app window centered on the screen (default `false`).
- Launcher: the window opens centered on the screen.
- Launcher: lists the apps of every `*.toml` file of the user config directory (`~/.config/weboverlay/`, `%APPDATA%\weboverlay\`) and next to the executable (next to the `.AppImage` file for AppImages), not only `config.toml`.
- Launcher: an import button at the bottom right (and `Import…` in the empty state) adds an existing config file to the launcher with a native open dialog (the file stays in place).

### Changed

- Launcher: the `Configs` button arrow is an SVG chevron (was a `▾` character) and points up while the menu is open.
- Launcher: `Create` / `Create user config` writes the missing config from the commented example of every key (like `New config…`) before opening the editor, instead of an empty file.
- Launcher: `New config…` moved from the title bar to a `+` button at the bottom right (still in the empty state).
- **Breaking**: one app per config file. The config holds a single `[app]` table instead of the `[[app]]` list (an `[[app]]` config is refused with an explicit error: move each app into its own config file). The command line no longer takes app names (`weboverlay --config <path>` opens its app), the launcher's config menu shows the app with `Open` instead of `Open all`, and a pinned Windows taskbar app relaunches with `--config <path>` only (re-pin apps pinned with an older version).
- Launcher: default window width 570 px (was 600).
- Config editor: own title bar (app icon and name, search box for quick open and commands, Pin / Restart / Save) instead of the system one.
- Config editor: Restart reopens the app windows in place and keeps the editor open (it used to relaunch WebOverlay and close the editor).
- The Linux AppImage is self-contained (WebKitGTK, GTK, Mesa and glibc bundled, built with quick-sharun on Arch Linux): it runs on distros without `webkit2gtk-4.1` or with an older glibc, such as RHEL/Rocky 8 (glibc 2.28).

### Fixed

- Launcher: a double click on an app (or on Edit config) no longer starts two instances.
- Launcher: clicking an app or a config while the window is not focused acts at once (the click that focused the window used to be lost when the list refreshed).
- Linux release builds no longer copy the packages of older versions left in the build cache into `dist-tauri/linux/`.

## [0.2.2] - 2026-10-30

### Added

- Config editor: completion suggests common launch-file extensions (`ica`, `rdp`, `jnlp`, `vnc`, `pdf`) for `open_downloads`.

## [0.2.1] - 2026-10-30

### Added

- Downloads window (header downloads button, shown after the first download; `downloads` value for `[app.header] hide`; opens when a save destination is chosen): progress, speed, cancel, open the file, show it in its folder, clear the list. Replaces the WebView2 download flyout.
- `open_downloads` app key: file extensions (e.g. `["ica"]` for Citrix) whose downloads skip the save dialog, stay in the downloads folder and open with their default app once finished.

### Changed

- Links and popups to hosts outside `allowed_hosts` that point to a download (`Content-Disposition: attachment` or a type browsers don't display, after redirects) are downloaded in the app instead of opening the system browser. The URL is fetched once by the app (no cookies) to decide, so off-host links reach the system browser a little later.
- Linux: the "save as" dialog opens when the download starts instead of once it has finished; cancelling it stops the download.

## [0.2.0] - 2026-10-29

### Added

- `icon` app key: image file (PNG, ICO, JPEG, GIF, WebP, BMP or SVG, relative to the config) used as header, window, taskbar, Windows pin and launcher icon instead of the site favicon; an unreadable or undecodable file stops the launch with an error.
- File downloads from the site and its popups: a native "save as" dialog asks where to save the file (pre-filled with the downloads folder and the file name; cancel discards the download). On Linux the dialog opens once the download has finished.

### Fixed

- Windows: the taskbar button kept an old icon (exe icon, previous favicon or `icon`) for an app that had been pinned once, and a pinned app never picked up a new icon; the pinned shortcuts of the app now follow its current icon.
- Linux: links to files the webview cannot display (`.zip`, `.exe`, PDF...) did nothing; they are downloaded now, and an empty popup opened only for a download (`target="_blank"` link) closes itself.

## [0.1.2] - 2026-10-29

### Added

- Launcher: sort menu at the right of the status bar (name A→Z by default, Z→A, recently opened first), remembered between runs.
- Header: developer tools button (web inspector / console of the site, also F12 / Ctrl+Shift+I), available in release builds; `devtools` value for `[app.header] hide`.

### Fixed

- Launcher: an opened app moves to the top of the recent apps right away (it needed a focus change).

## [0.1.1] - 2026-10-29

### Added

- Launcher shows each app's favicon (the last one seen by the app, else the site's `/favicon.ico`), cached in `<local data dir>/weboverlay/icons/`.
- `zoom` app key: initial page zoom (0.3 to 3.0), also used by the header's zoom reset.
- `[app.header]` config table: header background `color`, `text_color` (default follows the background) and `hide` to remove header items (`back`, `forward`, `reload`, `home`, `favicon`, `title`, `url`, `zoom`, `edit`, `external`).
- Editor: VSCode shortcuts (comment toggle, move/copy/delete line, insert line, select line/next occurrence, indent, smart Home, whole-line copy/cut, redo, Ctrl+Tab file switch), auto-closed brackets and quotes, indentation after an opening bracket, current line and matching bracket highlight.
- Editor: completion with documentation (config keys, values and headers from the config schema; JS keywords, file words and DOM members; CSS properties and values), hover documentation of config keys and values, and live validation of `config.toml` (error underlined, shown in the status bar).
- Editor: find / replace widget (match case, whole word, regex, replace all in one undo step), quick open (`Ctrl+P`), command palette (`Ctrl+Shift+P`, `F1`) and go to line (`Ctrl+G`).
- Launcher: search field (type anywhere to search, `Enter` opens the first match), arrow-key navigation, per-app menu (`⋯` or right click: open, edit config, remove from recent).

### Changed

- New app icon (the launcher logo: two overlapping windows, blue on dark).
- Smaller header bar (30 px instead of 36 px).
- Redesigned launcher: a single grid of app tiles (recent apps first, each app listed once) and a 30 px title bar (undecorated window: drag to move, double click to maximize, own window controls) with search, a `Configs` menu (paths, errors, `Open all` / `Edit` / `Forget`) and `New config…`.
- Smaller launcher window (600×400, minimum 420×240); its title bar shrinks instead of scrolling, so the window controls stay visible.

### Fixed

- Favicon download trusts the OS certificate store, so the window icon works behind corporate TLS inspection (Windows kept the app icon).
- Windows: the launcher and editor show the app icon in the taskbar (the launcher showed an app favicon); the launcher gets its own taskbar button, and its pin reopens the launcher.
- Build: changing a file in `icons/` re-embeds the app icon (cached builds could keep the old exe and window icon).
- No white flash on open: app, launcher and editor windows stay hidden until their local page (header, launcher, editor) has loaded, and the site area of an app window shows the theme background until the site has loaded (Windows flashed white there).

## [0.1.0] - 2026-10-28

### Added

- Open websites listed in a TOML config as standalone webapp windows (Tauri 2, Linux and Windows).
- Isolated profile (cookies, storage) per app.
- Custom header replacing the OS title bar: back, forward, reload, home, favicon, page title, URL, zoom, open in browser, window controls.
- Navigation shortcuts: Alt+←/→, F5 / Ctrl+R.
- Site favicon as window/taskbar icon (Windows, Linux X11), SVG favicons rasterized; one taskbar button per app (and config) on Windows.
- Windows: a pinned app relaunches with its config (`--config <path> <app>`) and keeps its favicon.
- User JavaScript and CSS injected on every page load, filtered by URL wildcards, with `run_at` timing.
- Off-host links and popups open in the system browser; allowed-host popups keep `window.opener` (OAuth).
- Remote pages get no Tauri IPC access.
- Start maximized: `maximized = true` per app or `--maximized` on the command line.
- Built-in config editor (header pencil button or `--edit`): `config.toml` and its script/style files, TOML/JS/CSS highlighting, config validated on save, Restart button.
- Launcher when started without app nor `--config`: recent apps and the apps of the user and portable configs, opened in one click.
- Launcher `New config…` button: creates a config file anywhere with a native save dialog (pre-filled with a commented example of every key), lists it in the launcher and opens it in the editor.
- Docker release builds (`scripts/build.sh [--fast] [linux|windows]...`): Linux `.deb`/`.rpm`/`.AppImage`, Windows NSIS setup and portable exe; one platform at a time, `--fast` for quicker thin-LTO rebuilds.
- `scripts/check.sh`: `cargo fmt --check`, clippy (Linux and Windows) and tests in Docker; no host toolchain or WSL needed.

[Unreleased]: https://github.com/MickaelBlet/WebOverlay/compare/v0.2.15...HEAD
[0.2.15]: https://github.com/MickaelBlet/WebOverlay/compare/v0.2.14...v0.2.15
[0.2.14]: https://github.com/MickaelBlet/WebOverlay/compare/v0.2.13...v0.2.14
[0.2.13]: https://github.com/MickaelBlet/WebOverlay/compare/v0.2.12...v0.2.13
[0.2.12]: https://github.com/MickaelBlet/WebOverlay/compare/v0.2.11...v0.2.12
[0.2.11]: https://github.com/MickaelBlet/WebOverlay/compare/v0.2.10...v0.2.11
[0.2.10]: https://github.com/MickaelBlet/WebOverlay/compare/v0.2.9...v0.2.10
[0.2.9]: https://github.com/MickaelBlet/WebOverlay/compare/v0.2.8...v0.2.9
[0.2.8]: https://github.com/MickaelBlet/WebOverlay/compare/v0.2.7...v0.2.8
[0.2.7]: https://github.com/MickaelBlet/WebOverlay/compare/v0.2.6...v0.2.7
[0.2.6]: https://github.com/MickaelBlet/WebOverlay/compare/v0.2.5...v0.2.6
[0.2.5]: https://github.com/MickaelBlet/WebOverlay/compare/v0.2.4...v0.2.5
[0.2.4]: https://github.com/MickaelBlet/WebOverlay/compare/v0.2.3...v0.2.4
[0.2.3]: https://github.com/MickaelBlet/WebOverlay/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/MickaelBlet/WebOverlay/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/MickaelBlet/WebOverlay/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/MickaelBlet/WebOverlay/compare/v0.1.2...v0.2.0
[0.1.2]: https://github.com/MickaelBlet/WebOverlay/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/MickaelBlet/WebOverlay/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/MickaelBlet/WebOverlay/releases/tag/v0.1.0
