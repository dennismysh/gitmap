//! Settings must be applied however the panel is closed.

mod common;

use common::{commits, init_repo, Harness};

#[test]
fn test_click_outside_applies_settings() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    let mut harness = Harness::with_settings_open();
    harness.app.config.tracked_repos.push(repo.clone());
    harness.focused = false;
    harness.assert_repo_is_live(&repo);
}

#[test]
fn test_tray_click_applies_settings() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    let mut harness = Harness::with_settings_open();
    harness.app.config.tracked_repos.push(repo.clone());
    harness.click_tray_icon();
    harness.assert_repo_is_live(&repo);
}

#[test]
fn test_folder_picked_after_settings_closed_is_applied() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    let mut harness = Harness::with_settings_open();
    harness.click_tray_icon();
    harness.run_until("settings closed", |app| !app.show_settings);
    *harness.app.settings_state.folder_picker_result.lock().unwrap() = Some(vec![repo.clone()]);
    harness.assert_repo_is_live(&repo);
}

#[test]
fn test_removed_repo_leaves_the_stats_on_click_outside() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    let mut harness = Harness::with_settings_open();
    harness.app.config.tracked_repos.push(repo);
    harness.click_tray_icon();
    harness.run_until("repo scanned", |app| commits(app) == 1);

    harness.click_tray_icon();
    harness.frame();
    harness.app.show_settings = true;
    harness.app.config.tracked_repos.clear();
    harness.focused = false;
    harness.run_until("stats removed", |app| commits(app) == 0);
}
