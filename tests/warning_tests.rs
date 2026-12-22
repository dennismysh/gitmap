//! Problems must be shown to the user, not hidden.

mod common;

use common::{commits, init_repo, Harness};
use gitmap::config::Config;
use std::process::Command;

const NO_IDENTITY: &str = "Git has no name or email set for 1 of 1 repos";

#[test]
fn test_missing_git_identity_is_explained_until_it_is_set() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = Harness::open();
    // The repo has a commit, but nothing in git config says whose it is
    let repo = init_repo(dir.path());
    for key in ["user.name", "user.email"] {
        let status = Command::new("git")
            .args(["config", "--unset", key])
            .current_dir(&repo)
            .status()
            .unwrap();
        assert!(status.success());
    }

    harness.app.config.tracked_repos.push(repo.clone());
    harness.app.rescan_all();
    harness.run_until("identity checked", |app| {
        !app.store.repos_without_identity().is_empty()
    });
    assert_eq!(commits(&harness.app), 0);
    assert!(harness.shows(NO_IDENTITY));
    assert!(harness.shows("git config --global user.email"));

    harness.app.show_settings = true;
    harness.frame(); // egui hides a new scroll area while measuring it
    assert!(harness.shows("Not set: git has no name or email"));
    harness.app.show_settings = false;

    // Set it globally, which GitMap can't watch, then reopen the popover
    let home = std::path::PathBuf::from(std::env::var("HOME").unwrap());
    std::fs::write(home.join(".gitconfig"), "[user]\n\temail = test@example.com\n").unwrap();
    harness.click_tray_icon();
    harness.frame();
    harness.click_tray_icon();
    harness.run_until("commits found", |app| commits(app) == 1);
    assert!(!harness.shows(NO_IDENTITY));
}

#[test]
fn test_warnings_leave_the_settings_button_reachable() {
    let mut harness = Harness::open();
    assert!(!harness.shows("could not be read"));
    harness.app.config_warning = Some(
        "Your settings could not be read, so they were reset. The old file is \
         /Users/someone/Library/Application Support/gitmap/config-unreadable-20261222-120000.json"
            .to_string(),
    );
    assert!(harness.shows("could not be read"));
    assert!(harness.shows("Dismiss"));
    assert!(harness.shows("Settings"));
}

#[test]
fn test_unreadable_config_is_kept_and_reported() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");

    let (_, warning) = Config::load_or_reset(&path);
    assert_eq!(warning, None, "a first run is not a problem");

    let config = Config {
        tracked_repos: vec!["/repo".into()],
        ..Config::default()
    };
    config.save_to(&path).unwrap();
    let (loaded, warning) = Config::load_or_reset(&path);
    assert_eq!((loaded.tracked_repos, warning), (config.tracked_repos, None));

    let broken = r#"{"tracked_repos": ["/repo""#;
    std::fs::write(&path, broken).unwrap();
    let (loaded, warning) = Config::load_or_reset(&path);
    assert!(loaded.tracked_repos.is_empty());
    loaded.save_to(&path).unwrap();

    let files: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|p| *p != path)
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(std::fs::read_to_string(&files[0]).unwrap(), broken);
    assert!(warning.unwrap().contains(files[0].to_str().unwrap()));
}
