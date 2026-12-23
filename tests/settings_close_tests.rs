//! Settings must be applied however the panel is closed.

mod common;

use common::{commit, commits, git, init_repo, Harness};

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

#[test]
fn test_branch_option_takes_effect_when_settings_close() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    git(&repo, &["checkout", "-q", "-b", "feature"]);
    commit(&repo);
    git(&repo, &["checkout", "-q", "-"]);

    let mut harness = Harness::with_settings_open();
    harness.app.config.tracked_repos.push(repo);
    harness.click_tray_icon();
    harness.run_until("all branches counted", |app| commits(app) == 2);

    harness.click_tray_icon();
    harness.frame();
    harness.app.show_settings = true;
    harness.app.config.count_all_branches = false;
    harness.click_tray_icon();
    harness.run_until("only the current branch counted", |app| commits(app) == 1);
}

#[test]
fn test_update_started_in_settings_shows_progress_and_failure() {
    let mut harness = Harness::with_settings_open();
    // Accepts the connection but never answers, so the download stays pending
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    harness.app.settings_state.update_triggered = Some(gitmap::updater::UpdateInfo {
        version: "99.0.0".to_string(),
        download_url: format!("http://{}/GitMap.dmg", server.local_addr().unwrap()),
    });
    harness.height = 2000.0; // tall enough to show the updates section
    harness.frame();
    harness.frame();
    assert!(harness.shows("Updating..."), "in settings");

    harness.app.show_settings = false;
    assert!(harness.shows("Update available: v99.0.0"));
    assert!(harness.shows("Updating..."), "in the main view");

    drop(server); // refuses the download
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !harness.shows("Update failed") {
        assert!(std::time::Instant::now() < deadline, "failure was never shown");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(harness.shows("Retry"));
}
