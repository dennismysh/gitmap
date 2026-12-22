//! Drives the real app without a window to check that settings are applied
//! however the panel is closed.

use eframe::egui;
use eframe::App;
use gitmap::config::Config;
use gitmap::store::CommitStore;
use gitmap::ui::popover::{GitMapApp, TrayMessage};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, Instant};

struct Harness {
    app: GitMapApp,
    tray: mpsc::Sender<TrayMessage>,
    ctx: egui::Context,
    focused: bool,
}

impl Harness {
    /// The popover, open and focused, with settings showing.
    fn with_settings_open() -> Self {
        // The app saves its config and history, so keep it out of the real ones
        static HOME: OnceLock<tempfile::TempDir> = OnceLock::new();
        HOME.get_or_init(|| {
            let home = tempfile::tempdir().unwrap();
            std::env::set_var("HOME", home.path());
            std::env::set_var("XDG_DATA_HOME", home.path());
            home
        });

        let (tray, tray_rx) = mpsc::channel();
        let mut harness = Self {
            app: GitMapApp::new(tray_rx, Config::default(), CommitStore::new()),
            tray,
            ctx: egui::Context::default(),
            focused: true,
        };
        harness.click_tray_icon();
        harness.frame();
        harness.app.show_settings = true;
        harness.frame();
        assert!(harness.app.show_settings);
        harness
    }

    fn click_tray_icon(&self) {
        let icon_rect = tray_icon::Rect::default();
        self.tray.send(TrayMessage::ToggleWindow { icon_rect }).unwrap();
    }

    fn frame(&mut self) {
        let mut input = egui::RawInput::default();
        input.viewports.entry(input.viewport_id).or_default().focused = Some(self.focused);
        let mut frame = eframe::Frame::_new_kittest();
        let _ = self.ctx.run(input, |ctx| self.app.update(ctx, &mut frame));
    }

    fn run_until(&mut self, what: &str, done: impl Fn(&GitMapApp) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(&self.app) {
            assert!(Instant::now() < deadline, "timed out waiting until {what}");
            self.frame();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn assert_repo_is_live(&mut self, repo: &Path) {
        self.run_until("settings closed", |app| !app.show_settings);
        self.run_until("repo scanned", |app| commits(app) == 1);
        std::thread::sleep(Duration::from_millis(500));
        commit(repo);
        self.run_until("new commit noticed", |app| commits(app) == 2);
    }
}

fn commits(app: &GitMapApp) -> u32 {
    app.store.stats().values().map(|day| day.commits).sum()
}

fn git(repo: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

fn commit(repo: &Path) {
    git(repo, &["commit", "--allow-empty", "-m", "commit"]);
}

fn init_repo(root: &Path) -> PathBuf {
    let repo = root.join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init"]);
    git(&repo, &["config", "user.name", "Test User"]);
    git(&repo, &["config", "user.email", "test@example.com"]);
    commit(&repo);
    repo
}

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
