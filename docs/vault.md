# Vault

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="images/vault-dark.svg"><img src="images/vault.svg" alt="Vault window"></picture></p>

The key button of the header fills the login saved for the page origin (`scheme://host[:port]`)
into its login form (username and password, never submitted); with no login or several, it opens
the vault window: add, edit, delete, copy the password, or fill one of the page's logins.
`[app.vault] fill = "auto"` also fills on page load when exactly one login matches.

One login (username + password) can be used on several sites: list the other ones in `Also on`
(one URL per line, only the origin is kept). It then matches and fills on each of them; the list
shows its main site (or the current page's) with `+N`, every site in the tooltip.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="images/vault-add-dark.svg"><img src="images/vault-add.svg" alt="Adding a login"></picture></p>

The key button of the editor title bar (or the `WebOverlay: Manage Logins (Vault)` command) always
opens the vault, also when the app is not running (`--edit`).

- Passwords are stored in the system keyring: Secret Service on Linux (GNOME Keyring, KWallet,
  KeePassXC…, which must be running), Credential Manager on Windows. One entry per login,
  service `dev.blet.weboverlay`.
- Linux without a Secret Service: start with `--password-store=basic` (as in Chromium) to keep
  the passwords in `<local data dir>/weboverlay/vault/<app id>.basic-secrets.json` instead, a
  **plaintext** file readable by your user only (mode 600), with its own login list
  (`<app id>.basic.json`): the two stores don't share logins. Apps opened in the browser window
  use it too, and it is passed on to the editors it opens.
- The list of logins (origins and usernames, no passwords) is kept in
  `<local data dir>/weboverlay/vault/<app id>.json`, per app and config file
  (`shared.<name>.json` for a shared vault).
- Logins are entered by hand: forms submitted in the page are not captured.
- A filled password is readable by every script of that origin, as with any password manager:
  `auto` fills without asking, use it only on sites you trust.

## Shared vault

Each app has its own vault by default. To use the same logins in several apps (same SSO account,
several apps on one site…), give them the same vault name:

```toml
[app.vault]
shared = "work"
```

Every app with `shared = "work"` (in any config file) then lists, adds and fills the same logins;
the vault window shows `Shared: work`. The logins of the app's own vault stay where they were
(not moved): add them again in the shared vault. Any app naming a shared vault can fill, so read,
its passwords: share only between apps you trust.
