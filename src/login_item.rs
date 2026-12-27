use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::updater::{INSTALLED_APP, INSTALLED_BINARY};

/// Launches GitMap at login. Going through `open` rather than running the
/// binary directly matters: launchd kills everything a job started once the
/// job exits, which would take down the new version after an update relaunch.
/// `open` also does nothing if GitMap is already running.
fn agent_plist() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.beanieandpen.gitmap</string>
    <key>AssociatedBundleIdentifiers</key>
    <string>com.beanieandpen.gitmap</string>
    <key>ProgramArguments</key>
    <array>
        <string>/usr/bin/open</string>
        <string>-g</string>
        <string>{INSTALLED_APP}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>LimitLoadToSessionType</key>
    <string>Aqua</string>
</dict>
</plist>
"#
    )
}

fn agent_path() -> Option<PathBuf> {
    Some(dirs::home_dir()?.join("Library/LaunchAgents/com.beanieandpen.gitmap.plist"))
}

/// Whether this is the installed app, not a development build or a copy still
/// on the disk image. Only the installed app may change what opens at login.
pub fn is_installed_app() -> bool {
    cfg!(target_os = "macos")
        && std::env::current_exe().is_ok_and(|exe| exe == Path::new(INSTALLED_BINARY))
}

/// Make GitMap open at login, or not, to match the config.
/// Returns a message for the user if that failed.
pub fn apply(config: &Config) -> Option<String> {
    if !is_installed_app() {
        return None;
    }
    let result = match agent_path() {
        Some(path) => sync(&path, config.open_at_login),
        None => Err(std::io::Error::new(ErrorKind::NotFound, "no home folder")),
    };
    let e = result.err()?;
    eprintln!("Could not update login item: {e}");
    Some(if config.open_at_login {
        format!("GitMap could not be set to open at login: {e}")
    } else {
        format!("GitMap could not be stopped from opening at login: {e}")
    })
}

/// Create or remove the launch agent at `path`. launchd reads it at the next
/// login, so this never starts or stops the running app.
pub fn sync(path: &Path, enabled: bool) -> std::io::Result<()> {
    if !enabled {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    // macOS can notify the user when an agent changes, so leave a correct one alone
    let plist = agent_plist();
    if std::fs::read_to_string(path).is_ok_and(|current| current == plist) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, plist)
}
