//! Linux `.desktop` shortcut of an app, created from the launcher app menu ("Create desktop
//! shortcut"): `<data dir>/applications/weboverlay-<name>.desktop` (`~/.local/share/applications`,
//! `$XDG_DATA_HOME` honored), so the app shows in the applications menu and can be added to the
//! dock favorites. `StartupWMClass` and the file name are the app's window class
//! (`linux::program_name`), which groups the running app with the shortcut. The icon is written
//! as `<local data dir>/weboverlay/desktop/weboverlay-<name>.png` (the configured icon, else the
//! favicon), so the entry doesn't depend on the launcher cache. An existing shortcut of the same
//! app name is replaced.

use std::fs;
use std::path::{Path, PathBuf};

use crate::config::{self, AppConfig};
use crate::icon;
use crate::linux::program_name;

/// Icon theme name of WebOverlay (deb/rpm), used when the app has no icon.
const FALLBACK_ICON: &str = "weboverlay";

/// Creates or replaces the `.desktop` shortcut of `app` of `config_path` (absolute), started
/// with `--password-store=basic` when `basic_store`. Returns its path. Blocking (the favicon may
/// be downloaded).
pub fn create(config_path: &Path, app: &AppConfig, basic_store: bool) -> Result<PathBuf, String> {
    let exe = config::exe_path().ok_or("cannot determine the executable path")?;
    let applications = dirs::data_dir()
        .ok_or("cannot determine the user data directory")?
        .join("applications");
    let class = program_name(&app.name);
    let icon_path = dirs::data_local_dir()
        .ok_or("cannot determine the local data directory")?
        .join("weboverlay")
        .join("desktop")
        .join(format!("{class}.png"));
    let icon = if icon::write_desktop_icon(config_path, app, &icon_path) {
        utf8(&icon_path)?.to_owned()
    } else {
        FALLBACK_ICON.to_owned()
    };
    let mut args = vec![utf8(&exe)?, "--config", utf8(config_path)?];
    if basic_store {
        args.push("--password-store=basic");
    }
    let text = entry(app, &args, &icon, config_path);
    fs::create_dir_all(&applications)
        .map_err(|e| format!("cannot create {}: {e}", applications.display()))?;
    let path = applications.join(format!("{class}.desktop"));
    write(&path, &text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// Written via a temporary file + rename; executable, like the entries other apps install (some
/// file managers only trust executable `.desktop` files).
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let tmp = path.with_extension("desktop.tmp");
    fs::write(&tmp, text)?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))?;
    fs::rename(&tmp, path)
}

/// `.desktop` values and `Exec` are UTF-8.
fn utf8(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("{} is not valid UTF-8", path.display()))
}

/// Content of the `.desktop` file; `args` = command line (executable first).
fn entry(app: &AppConfig, args: &[&str], icon: &str, config_path: &Path) -> String {
    let title = app.title.as_deref().unwrap_or(&app.name);
    let exec = args
        .iter()
        .map(|a| exec_arg(a))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.0\n\
         Name={}\n\
         Comment={}\n\
         Exec={}\n\
         Icon={}\n\
         Terminal=false\n\
         StartupWMClass={}\n\
         Categories=Network;\n\
         X-WebOverlay-Config={}\n",
        value(title),
        value(app.url.as_str()),
        value(&exec),
        value(icon),
        program_name(&app.name),
        value(&config_path.to_string_lossy()),
    )
}

/// One `Exec` argument: quoted when it holds a reserved character (`"`, `` ` ``, `$` and `\`
/// backslash-escaped inside the quotes), `%` doubled (field codes).
fn exec_arg(arg: &str) -> String {
    const RESERVED: &[char] = &[
        ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(',
        ')', '`',
    ];
    let quoted = if arg.is_empty() || arg.contains(RESERVED) {
        let mut s = String::from('"');
        for c in arg.chars() {
            if matches!(c, '"' | '`' | '$' | '\\') {
                s.push('\\');
            }
            s.push(c);
        }
        s.push('"');
        s
    } else {
        arg.to_owned()
    };
    quoted.replace('%', "%%")
}

/// A string value: `\`, newlines and tabs escaped (applied after the `Exec` quoting, so a literal
/// backslash in a quoted argument ends up as four).
fn value(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
        .replace('\r', "\\r")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn quotes_exec_args() {
        assert_eq!(exec_arg("/usr/bin/weboverlay"), "/usr/bin/weboverlay");
        assert_eq!(
            exec_arg("/home/me/My Apps/a.toml"),
            "\"/home/me/My Apps/a.toml\""
        );
        assert_eq!(exec_arg("/a/$x`y\"z"), "\"/a/\\$x\\`y\\\"z\"");
        assert_eq!(exec_arg("/a/100%.toml"), "/a/100%%.toml");
        assert_eq!(exec_arg(""), "\"\"");
        assert_eq!(value(&exec_arg("/a\\b c")), "\"/a\\\\\\\\b c\"");
    }

    #[test]
    fn writes_entry() {
        let config = Config::parse(
            "[app]\nname = \"mail\"\nurl = \"https://mail.example.com/\"\ntitle = \"Mail\\tbox\"",
        )
        .unwrap();
        let app = config.app.unwrap();
        let text = entry(
            &app,
            &[
                "/opt/We Overlay/weboverlay.AppImage",
                "--config",
                "/home/me/mail.toml",
            ],
            "/home/me/icon.png",
            Path::new("/home/me/mail.toml"),
        );
        assert_eq!(
            text,
            "[Desktop Entry]\n\
             Type=Application\n\
             Version=1.0\n\
             Name=Mail\\tbox\n\
             Comment=https://mail.example.com/\n\
             Exec=\"/opt/We Overlay/weboverlay.AppImage\" --config /home/me/mail.toml\n\
             Icon=/home/me/icon.png\n\
             Terminal=false\n\
             StartupWMClass=weboverlay-mail\n\
             Categories=Network;\n\
             X-WebOverlay-Config=/home/me/mail.toml\n"
        );
    }
}
