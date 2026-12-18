# App window

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="images/app-window-dark.svg"><img src="images/app-window.svg" alt="App window"></picture></p>

Each app opens in its own window with an isolated profile (cookies, storage). The OS title bar is
replaced by the header:

<p align="center"><img src="images/header.svg" alt="Header"></p>

| Item | Action |
| ---- | ------ |
| Back / forward | `Alt+←` / `Alt+→` (always enabled) |
| Reload | `F5` / `Ctrl+R` |
| Home | Back to the config `url` |
| Find in page | `Ctrl+F` replaces the title with a find field: Match Case `Aa` (`Alt+C`), Match Whole Word `ab` (`Alt+W`), Use Regular Expression `.*` (JavaScript syntax, `Alt+R`), match counter; `Enter` / `Shift+Enter` or `F3` / `Shift+F3` for next / previous, `Esc` closes. Hidden text, iframes and shadow DOM are not searched |
| Favicon, title, URL | Current page (the [tabs](#tabs) once there are two); drag the header to move the window, double click to maximize, right click for `Copy URL` / `Edit URL…` (`Enter` opens the typed URL, `https://` added when missing; `Esc` cancels) |
| Zoom − / % / + | Page zoom; the percentage resets it to the config `zoom` |
| Downloads | Shown after the first download, opens the downloads window; a blue dot while a download is in progress, a green one when a download ended since the window was last opened (downloads opened automatically included) |
| Vault (key) | Fill the saved login, or open the [vault](vault.md) |
| Edit (pencil) | Open the [editor](editor.md) |
| Devtools (terminal) | Developer tools (`F12` / `Ctrl+Shift+I` with the header focused) |
| External | Open the page in the system browser |
| Window controls | Minimize, maximize, close |

Hide items with `[app.header] hide`, change its colors with `color` / `text_color`
([Configuration](configuration.md)).

## Tabs

<p align="center"><img src="images/header-tabs.svg" alt="Header with tabs"></p>

- Middle click or `Ctrl+click` on a link opens it in a new tab next to the current one and
  switches to it (`Shift+middle click` / `Ctrl+Shift+click`: in the background); a link with a
  target (`target="_blank"`) opens in a new tab too. Pages that handle the click themselves keep
  their behavior.
- With two tabs or more, the header shows them in place of the title and URL: click to switch,
  middle click or `×` to close, `+` for a new tab on the config `url`; the tooltip shows the title
  and URL, right click the `Copy URL` / `Edit URL…` menu of the tab.
  Maximized, the tabs reach the top edge of the screen (click them by throwing the mouse up).
- Shortcuts (page or header focused): `Ctrl+T` new tab, `Ctrl+W` close the tab (the last tab stays),
  `Ctrl+Tab` / `Ctrl+PageDown` next, `Ctrl+Shift+Tab` / `Ctrl+PageUp` previous, `Ctrl+1`..`Ctrl+8`
  tab 1..8, `Ctrl+9` last tab.
- Each tab keeps its zoom; the window title and icon follow the active tab. Tabs are not restored
  when the app restarts.

## Icons and taskbar

- The site favicon (or the config `icon`) is used for the header, the window and the taskbar
  (Windows, Linux X11; Wayland uses the `.desktop` file).
- Windows: one taskbar button per app; a pinned app relaunches with its config and its icon.
- Linux: each app has its own window class, `weboverlay-<name>` (`name` of the config: X11
  `WM_CLASS`, Wayland `app_id`), so a `.desktop` file can give it its own launcher, dock / taskbar
  entry and icon (the browser window and `--edit` keep `weboverlay`).

### Linux desktop shortcut

The [home page](browser.md#home-page) creates it for you: app menu → `Create desktop shortcut`. To write
it by hand, save it as `~/.local/share/applications/weboverlay-<name>.desktop` (the file name matters on
Wayland), e.g. for `name = "gmail"`:

```ini
[Desktop Entry]
Type=Application
Name=Gmail
Exec=/usr/bin/weboverlay --config /home/me/.config/weboverlay/gmail.toml
Icon=/home/me/.config/weboverlay/gmail.png
StartupWMClass=weboverlay-gmail
Categories=Network;
```

- `Exec`: absolute paths (AppImage: the path of the `.AppImage` file). Quote a path with spaces
  (`--config "/home/me/My Apps/gmail.toml"`).
- `Icon`: an image file, or an icon theme name.
- `StartupWMClass`: `weboverlay-` + the app `name`, same case.

It then shows in the applications menu and can be added to the favorites / pinned to the dock;
the running app is grouped with it.

## Links and popups

- Pages on `allowed_hosts` stay in the app; links with a target open in a [tab](#tabs);
  `window.open` popups on these hosts open in a plain window (`window.opener` kept, so OAuth
  logins work).
- Other links and popups open in the system browser, except downloads: the URL is fetched once,
  without cookies, and a download stays in the app.
- Remote pages get no access to the app (no Tauri IPC).

## Downloads

A download asks where to save the file with a native "save as" dialog, then shows in the
downloads window: progress, cancel, open, show in folder, remove.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="images/downloads-dark.svg"><img src="images/downloads.svg" alt="Downloads window"></picture></p>

Extensions listed in `open_downloads` (e.g. `ica`) skip the dialog: saved to the default
downloads folder and opened with their default app.
