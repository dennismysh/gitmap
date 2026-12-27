//! GitMap must come back by itself after the computer restarts.

mod common;

use common::Harness;
use gitmap::config::Config;
use gitmap::login_item;

#[test]
fn test_configs_from_before_the_option_open_at_login() {
    let config: Config = serde_json::from_str(r#"{"tracked_repos":["/repo"]}"#).unwrap();
    assert!(config.open_at_login);
}

#[test]
fn test_turning_it_off_is_remembered() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let config = Config {
        open_at_login: false,
        ..Config::default()
    };
    config.save_to(&path).unwrap();
    assert!(!Config::load_from(&path).unwrap().open_at_login);
}

#[test]
fn test_sync_creates_repairs_and_removes_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    // ~/Library/LaunchAgents doesn't exist on a new account
    let path = dir.path().join("LaunchAgents/gitmap.plist");

    login_item::sync(&path, false).unwrap();
    assert!(!path.exists());

    login_item::sync(&path, true).unwrap();
    let plist = std::fs::read_to_string(&path).unwrap();
    assert!(plist.contains("<string>/Applications/GitMap.app</string>"));

    let written = std::fs::metadata(&path).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    login_item::sync(&path, true).unwrap();
    let unchanged = std::fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(written, unchanged, "a correct agent is left alone");

    std::fs::write(&path, "truncated").unwrap();
    login_item::sync(&path, true).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), plist);

    login_item::sync(&path, false).unwrap();
    assert!(!path.exists());
}

#[test]
fn test_a_development_build_never_changes_login_items() {
    let _harness = Harness::open(); // uses a temporary home folder
    assert!(!login_item::is_installed_app());
    assert_eq!(login_item::apply(&Config::default()), None);
    let agents = dirs::home_dir().unwrap().join("Library/LaunchAgents");
    assert!(!agents.join("com.beanieandpen.gitmap.plist").exists());
}

#[test]
fn test_settings_offer_the_option() {
    let mut harness = Harness::with_settings_open();
    harness.height = 2000.0;
    harness.frame();
    harness.frame();
    assert!(harness.shows("Open at login"));
}

/// launchd ignores an agent it can't parse, so have macOS check it.
#[cfg(target_os = "macos")]
#[test]
fn test_agent_is_accepted_by_macos() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gitmap.plist");
    login_item::sync(&path, true).unwrap();
    let output = std::process::Command::new("plutil")
        .arg("-lint")
        .arg(&path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}
