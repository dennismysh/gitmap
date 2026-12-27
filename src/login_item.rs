use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::updater::{INSTALLED_APP, INSTALLED_BINARY};

/// Opens GitMap at login on macOS 12, which has no `SMAppService`.
///
/// It uses `open` rather than running the binary directly because launchd kills
/// everything a job started once the job exits, which would take down the new
/// version after an update relaunch. `open` also does nothing if GitMap is
/// already running.
fn agent_plist() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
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
    let e = set_open_at_login(config.open_at_login).err()?;
    eprintln!("Could not update login item: {e}");
    Some(if config.open_at_login {
        format!("GitMap could not be set to open at login: {e}")
    } else {
        format!("GitMap could not be stopped from opening at login: {e}")
    })
}

fn set_open_at_login(enabled: bool) -> Result<(), String> {
    let agent = agent_path().ok_or("no home folder")?;
    #[cfg(target_os = "macos")]
    if let Some(service) = app_service::main_app() {
        // v0.5.9 used the agent on every macOS version, where System Settings
        // lists it as "open" from an unidentified developer
        sync(&agent, false).map_err(|e| e.to_string())?;
        return app_service::sync(&service, enabled);
    }
    sync(&agent, enabled).map_err(|e| e.to_string())
}

/// Remove v0.5.9's agent again shortly after launch. When v0.5.9 updates itself,
/// it can still be quitting while this version starts, and quitting puts it back.
pub fn finish_migration() {
    if !is_installed_app() {
        return;
    }
    #[cfg(target_os = "macos")]
    if app_service::main_app().is_none() {
        return; // still uses the agent
    }
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(10));
        if let Some(agent) = agent_path() {
            let _ = sync(&agent, false);
        }
    });
}

/// The login item macOS 13 and later has for apps, listed under the app's own
/// name and icon in System Settings.
#[cfg(target_os = "macos")]
mod app_service {
    use objc2::rc::Retained;
    use objc2::runtime::AnyClass;
    use objc2_service_management::{SMAppService, SMAppServiceStatus};

    /// None before macOS 13.
    pub fn main_app() -> Option<Retained<SMAppService>> {
        AnyClass::get(c"SMAppService")?;
        Some(unsafe { SMAppService::mainAppService() })
    }

    pub fn sync(service: &SMAppService, enabled: bool) -> Result<(), String> {
        let registered = match unsafe { service.status() } {
            SMAppServiceStatus::Enabled => true,
            // Turned off in System Settings, which only the user can undo
            SMAppServiceStatus::RequiresApproval => true,
            _ => false,
        };
        if registered == enabled {
            return Ok(());
        }
        let result = unsafe {
            if enabled {
                service.registerAndReturnError()
            } else {
                service.unregisterAndReturnError()
            }
        };
        result.map_err(|e| e.localizedDescription().to_string())
    }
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
