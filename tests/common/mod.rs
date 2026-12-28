//! Drives the real app without a window.
#![allow(dead_code)] // each test file uses a different part

use eframe::egui;
use eframe::App;
use gitmap::config::Config;
use gitmap::store::CommitStore;
use gitmap::ui::popover::{GitMapApp, TrayMessage};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, Instant};

pub struct Harness {
    pub app: GitMapApp,
    tray: mpsc::Sender<TrayMessage>,
    ctx: egui::Context,
    pub focused: bool,
    /// Window size, normally that of the main page
    pub width: f32,
    pub height: f32,
    /// Whether macOS is in light or dark mode
    pub system_theme: egui::Theme,
    /// Input for the next frame
    pub events: Vec<egui::Event>,
}

impl Harness {
    /// The popover, open and focused.
    pub fn open() -> Self {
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
            width: 420.0,
            height: 340.0,
            system_theme: egui::Theme::Dark,
            events: Vec::new(),
        };
        harness.click_tray_icon();
        harness.frame();
        harness
    }

    /// The popover with settings showing.
    pub fn with_settings_open() -> Self {
        let mut harness = Self::open();
        harness.app.show_settings = true;
        harness.frame();
        assert!(harness.app.show_settings);
        harness
    }

    pub fn click_tray_icon(&self) {
        let icon_rect = tray_icon::Rect::default();
        self.tray.send(TrayMessage::ToggleWindow { icon_rect }).unwrap();
    }

    pub fn frame(&mut self) -> egui::FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(self.width, self.height),
            )),
            events: std::mem::take(&mut self.events),
            system_theme: Some(self.system_theme),
            ..Default::default()
        };
        input.viewports.entry(input.viewport_id).or_default().focused = Some(self.focused);
        let mut frame = eframe::Frame::_new_kittest();
        self.ctx.run(input, |ctx| self.app.update(ctx, &mut frame))
    }

    /// Text drawn fully inside the window.
    pub fn visible_text(&mut self) -> Vec<String> {
        self.frame()
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text)
                    if clipped
                        .clip_rect
                        .expand(1.0)
                        .contains_rect(text.visual_bounding_rect()) =>
                {
                    Some(text.galley.text().to_string())
                }
                _ => None,
            })
            .collect()
    }

    pub fn shows(&mut self, text: &str) -> bool {
        self.visible_text().iter().any(|t| t.contains(text))
    }

    /// Where text is drawn, whether or not it is scrolled into view.
    pub fn find_text(&mut self, text: &str) -> Option<egui::Pos2> {
        self.frame().shapes.iter().find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(shape) if shape.galley.text() == text => {
                Some(shape.visual_bounding_rect().center())
            }
            _ => None,
        })
    }

    pub fn press(&mut self, key: egui::Key) {
        self.events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        self.frame();
    }

    /// Click the first thing showing exactly this text.
    pub fn click_text(&mut self, text: &str) {
        let pos = self.find_text(text).unwrap_or_else(|| panic!("{text:?} is not shown"));
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for event in [egui::Event::PointerMoved(pos), button(true), button(false)] {
            self.events.push(event);
            self.frame();
        }
        self.frame();
    }

    pub fn run_until(&mut self, what: &str, done: impl Fn(&GitMapApp) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(&self.app) {
            assert!(Instant::now() < deadline, "timed out waiting until {what}");
            self.frame();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn assert_repo_is_live(&mut self, repo: &Path) {
        self.run_until("settings closed", |app| !app.show_settings);
        self.run_until("repo scanned", |app| commits(app) == 1);
        std::thread::sleep(Duration::from_millis(500));
        commit(repo);
        self.run_until("new commit noticed", |app| commits(app) == 2);
    }
}

pub fn commits(app: &GitMapApp) -> u32 {
    app.store.stats().values().map(|day| day.commits).sum()
}

pub fn git(repo: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

pub fn commit(repo: &Path) {
    git(repo, &["commit", "--allow-empty", "-m", "commit"]);
}

pub fn init_repo(root: &Path) -> PathBuf {
    let repo = root.join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init"]);
    git(&repo, &["config", "user.name", "Test User"]);
    git(&repo, &["config", "user.email", "test@example.com"]);
    commit(&repo);
    repo
}
