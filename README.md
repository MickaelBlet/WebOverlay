# WebOverlay

<p align="center"><img src="icons/128x128.png" alt="WebOverlay icon" width="128" height="128"></p>

Open any website as a standalone desktop webapp (Tauri 2) and inject your own JavaScript and CSS into it.
Linux and Windows.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/app-window-dark.svg"><img src="docs/images/app-window.svg" alt="WebOverlay app-window"></picture></p>

- One config file per app window, isolated profile (cookies, storage) per app.
- Custom [header](docs/app-window.md) replacing the OS title bar: navigation, page title + URL, [tabs](docs/app-window.md#tabs) (middle click on a link), zoom, vault, devtools…
- Site favicon (or your own icon) as window/taskbar icon; one taskbar button per app on Windows, pinnable.
- [Scripts and styles](docs/configuration.md) injected on every page load, filtered by URL wildcards.
- Off-host links open in the system browser; [downloads](docs/app-window.md#downloads) stay in the app (save dialog, downloads window).
- [Vault](docs/vault.md): logins saved in the system keyring, filled into login forms.
- Remote pages get no Tauri IPC access.
- [Browser window](docs/browser.md) with your apps as bookmarks, each opened in a tab, web browsing and search from its home tab (`Create app` turns a page into an app), and a built-in [editor](docs/editor.md) for configs, scripts and styles.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/browser-dark.svg"><img src="docs/images/browser.svg" alt="WebOverlay browser window"></picture></p>

## Quick start

```toml
# config.toml
[app]
name = "board"
url = "https://board.example.com"
scripts = [{ path = "board/main.js" }]
```

```sh
weboverlay --config config.toml    # open the app
weboverlay                         # browser window: apps as bookmarks / tabs; create, import, edit configs
```

## Build

```sh
cargo run -- --config examples/config.toml   # dev (Linux needs the WebKitGTK dev packages)
scripts/build.sh                             # .deb, .rpm, .AppImage, Windows setup + portable exe, in Docker
```

See [Building](docs/building.md).

## Documentation

[Getting started](docs/getting-started.md) ·
[Configuration](docs/configuration.md) ·
[App window](docs/app-window.md) ·
[Browser window](docs/browser.md) ·
[Editor](docs/editor.md) ·
[Vault](docs/vault.md) ·
[Building](docs/building.md) ·
[Troubleshooting](docs/troubleshooting.md)
