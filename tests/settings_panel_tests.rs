//! What the controls in the settings panel do.

mod common;

use common::{git, init_repo, Harness};
use eframe::egui;
use gitmap::ui::settings::Page;
use std::path::PathBuf;

/// Settings in a window tall enough to show everything.
fn open_settings() -> Harness {
    let mut harness = Harness::with_settings_open();
    harness.height = 2000.0;
    harness.frame();
    harness
}

/// One page of settings, in a window tall enough to show everything.
fn open_page(page: Page) -> Harness {
    let mut harness = open_settings();
    harness.app.settings_state.open_page(page);
    harness.frame();
    harness
}

fn type_color(harness: &mut Harness, color: &str) {
    let current = harness.app.settings_state.hex_input.clone();
    harness.click_text(&current);
    harness.events = vec![
        egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        },
        egui::Event::Text(color.to_string()),
    ];
    harness.frame();
    assert_eq!(harness.app.settings_state.hex_input, color);
}

fn press_enter(harness: &mut Harness) {
    press(harness, egui::Key::Enter);
}

fn press(harness: &mut Harness, key: egui::Key) {
    harness.events = vec![egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }];
    harness.frame();
}

#[test]
fn test_all_text_can_be_drawn_by_the_font() {
    let mut harness = open_settings();
    harness.app.config.tracked_repos.push("/x/tracked".into());
    harness.app.config.untracked_repos.push("/x/untracked".into());
    harness.app.config.auto_discover_roots.push("/x/watched".into());
    let mut text = harness.visible_text().concat();
    for page in [Page::TrackedRepos, Page::UntrackedRepos, Page::WatchDirectories] {
        harness.app.settings_state.open_page(page);
        harness.frame();
        text += &harness.visible_text().concat();
    }
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |_| {});
    ctx.fonts(|fonts| {
        for c in text.chars() {
            assert!(fonts.has_glyph(&egui::FontId::default(), c), "no glyph for {c:?}");
        }
    });
}

#[test]
fn test_remove_button_untracks_a_repo() {
    let mut harness = open_page(Page::TrackedRepos);
    harness.app.config.tracked_repos.push("/x/one".into());
    harness.click_text("\u{d7}");
    assert!(harness.app.config.tracked_repos.is_empty());
    assert_eq!(harness.app.config.untracked_repos, [PathBuf::from("/x/one")]);
}

#[test]
fn test_untrack_all_asks_first_and_track_all_undoes_it() {
    let repos = [PathBuf::from("/x/one"), PathBuf::from("/x/two")];
    let mut harness = open_page(Page::TrackedRepos);
    harness.app.config.tracked_repos = repos.to_vec();

    harness.click_text("Untrack all");
    assert!(harness.shows("Untrack 2 repositories?"));
    harness.click_text("Cancel");
    assert_eq!(harness.app.config.tracked_repos, repos);
    assert!(!harness.shows("Untrack 2 repositories?"));

    harness.click_text("Untrack all");
    harness.click_text("Yes, untrack");
    assert!(harness.app.config.tracked_repos.is_empty());

    harness.app.settings_state.open_page(Page::UntrackedRepos);
    harness.frame();
    harness.click_text("Track all");
    assert_eq!(harness.app.config.tracked_repos, repos);
    assert!(harness.app.config.untracked_repos.is_empty());
}

#[test]
fn test_unanswered_untrack_all_is_forgotten_when_leaving_the_page() {
    let mut harness = open_page(Page::TrackedRepos);
    harness.app.config.tracked_repos.push("/x/one".into());
    harness.click_text("Untrack all");
    harness.click_text("Back");
    harness.click_text("Tracked Repositories");
    assert!(!harness.shows("Untrack 1 repository?"));
    assert_eq!(harness.app.config.tracked_repos.len(), 1);
}

#[test]
fn test_repos_with_the_same_name_show_where_they_are() {
    let mut harness = open_page(Page::TrackedRepos);
    let home = dirs::home_dir().unwrap();
    harness.app.config.tracked_repos = vec![home.join("work/api"), "/client/api".into()];
    assert!(harness.shows("~/work"));
    assert!(harness.shows("/client"));
}

#[test]
fn test_folder_that_is_not_a_repo_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("plain");
    std::fs::create_dir(&plain).unwrap();
    let mut harness = open_page(Page::TrackedRepos);

    let picked = harness.app.settings_state.folder_picker_result.clone();
    *picked.lock().unwrap() = Some(vec![plain]);
    assert!(harness.shows("plain was not added: not a git repository"));
    assert!(harness.app.config.tracked_repos.is_empty());

    let repo = init_repo(dir.path());
    *picked.lock().unwrap() = Some(vec![repo.clone()]);
    assert!(!harness.shows("was not added"));
    assert_eq!(harness.app.config.tracked_repos, [repo]);
}

#[test]
fn test_unusable_tracked_repos_are_marked() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = open_page(Page::TrackedRepos);
    harness.app.config.tracked_repos = vec![init_repo(dir.path())];
    assert!(!harness.shows("not found"));
    harness.app.config.tracked_repos.push(dir.path().join("deleted"));
    assert!(harness.shows("folder not found"));
}

#[test]
fn test_typed_color_is_used_without_hash_or_in_short_form() {
    let mut harness = open_settings();
    for (typed, saved) in [("00ff00", "#00ff00"), ("#F0F", "#ff00ff")] {
        type_color(&mut harness, typed);
        press_enter(&mut harness);
        assert_eq!(harness.app.config.accent_color, saved);
        assert_eq!(harness.app.settings_state.hex_input, saved);
    }
}

#[test]
fn test_invalid_color_is_explained_and_not_used() {
    let mut harness = open_settings();
    type_color(&mut harness, "#zzzzzz");
    assert!(!harness.shows("Not a color"), "while still typing");
    press_enter(&mut harness);
    assert!(harness.shows("Not a color"));
    assert_eq!(harness.app.config.accent_color, "#39d353");

    harness.click_text("Back");
    assert_eq!(harness.app.settings_state.hex_input, "#39d353");
}

#[test]
fn test_typed_color_is_kept_on_click_outside() {
    let mut harness = open_settings();
    type_color(&mut harness, "#ff0000");
    harness.focused = false;
    harness.run_until("settings closed", |app| !app.show_settings);
    assert_eq!(harness.app.config.accent_color, "#ff0000");
}

#[test]
fn test_double_click_removes_only_one_repo() {
    let mut harness = open_page(Page::TrackedRepos);
    harness.app.config.tracked_repos = vec!["/x/one".into(), "/x/two".into(), "/x/three".into()];
    harness.click_text("\u{d7}");
    harness.click_text("\u{d7}");
    assert_eq!(harness.app.config.tracked_repos.len(), 2);

    // A separate click still works
    for _ in 0..60 {
        harness.frame();
    }
    harness.click_text("\u{d7}");
    assert_eq!(harness.app.config.tracked_repos.len(), 1);
}

#[test]
fn test_repo_pages_open_from_settings_and_lead_back() {
    let mut harness = open_settings();
    harness.app.config.tracked_repos.push("/x/website".into());
    assert!(!harness.shows("website"), "repos are not listed on the main page");
    assert!(harness.shows("1 of 1 can't be read"));

    harness.click_text("Tracked Repositories");
    assert!(harness.shows("website"));
    harness.click_text("Back");
    assert!(harness.app.show_settings);
    assert_eq!(harness.app.settings_state.page, Page::Main);

    // Escape leads back one page at a time
    harness.click_text("Watch Directories");
    assert_eq!(harness.app.settings_state.page, Page::WatchDirectories);
    press(&mut harness, egui::Key::Escape);
    assert!(harness.app.show_settings);
    harness.frame();
    press(&mut harness, egui::Key::Escape);
    assert!(!harness.app.show_settings);
}

#[test]
fn test_settings_reopen_on_the_main_page() {
    let mut harness = open_page(Page::UntrackedRepos);
    harness.focused = false;
    harness.run_until("settings closed", |app| !app.show_settings);
    assert_eq!(harness.app.settings_state.page, Page::Main);
}

#[test]
fn test_every_identity_in_use_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = open_settings();
    for name in ["a", "b", "c"] {
        let parent = dir.path().join(name);
        std::fs::create_dir(&parent).unwrap();
        harness.app.config.tracked_repos.push(init_repo(&parent));
    }
    let work = &harness.app.config.tracked_repos[2];
    git(work, &["config", "user.email", "me@work.example"]);
    assert!(harness.shows("Git Identities"));
    assert!(harness.shows("Test User <test@example.com> (2 repos)"));
    assert!(harness.shows("Test User <me@work.example> (1 repo)"));
}

#[test]
fn test_removing_a_watch_directory_offers_to_untrack_its_repos() {
    let mut harness = open_page(Page::WatchDirectories);
    let config = &mut harness.app.config;
    config.tracked_repos = vec!["/dev/one".into(), "/dev/work/two".into(), "/other/three".into()];
    config.auto_discover_roots = vec!["/dev".into(), "/dev/work".into()];

    harness.click_text("\u{d7}");
    assert_eq!(harness.app.config.tracked_repos.len(), 3, "nothing is untracked unasked");
    // two is still under a watched directory
    assert!(harness.shows("Stopped watching dev. 1 repo from it is still tracked."));
    harness.click_text("Untrack it too");
    assert_eq!(harness.app.config.untracked_repos, [PathBuf::from("/dev/one")]);
    assert!(!harness.shows("Stopped watching"));
}

#[test]
fn test_escape_cancels_a_color_then_closes_settings() {
    let mut harness = open_settings();
    type_color(&mut harness, "#ff0000");
    press(&mut harness, egui::Key::Escape);
    assert!(harness.app.show_settings);
    assert_eq!(harness.app.config.accent_color, "#39d353");
    assert_eq!(harness.app.settings_state.hex_input, "#39d353");
    harness.frame();
    press(&mut harness, egui::Key::Escape);
    assert!(!harness.app.show_settings);
}

#[test]
fn test_every_control_has_a_name_for_screen_readers() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut config = gitmap::config::Config {
        tracked_repos: vec!["/x/one".into()],
        untracked_repos: vec!["/x/two".into()],
        auto_discover_roots: vec!["/x".into()],
        ..Default::default()
    };
    let mut state = gitmap::ui::settings::SettingsState::new(&config);
    let mut names = Vec::new();
    for page in [Page::Main, Page::TrackedRepos, Page::UntrackedRepos, Page::WatchDirectories] {
        state.open_page(page);
        let mut draw = || {
            let size = egui::vec2(420.0, 2000.0);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    gitmap::ui::settings::draw_settings(ui, &mut config, &mut state, false, None)
                });
            })
        };
        draw();
        let nodes = draw().platform_output.accesskit_update.unwrap().nodes;
        let controls = nodes
            .iter()
            .map(|(_, node)| node)
            .filter(|node| node.supports_action(egui::accesskit::Action::Focus));
        for node in controls {
            let named = node.label().is_some() || !node.labelled_by().is_empty();
            assert!(named, "unnamed: {node:?}");
            names.extend(node.label().map(str::to_string));
        }
    }
    for name in [
        "Logo color: Lemon",
        "Accent color: Custom",
        "Untrack one",
        "Track two",
        "Untracked Repositories, 1",
    ] {
        assert!(names.iter().any(|n| n == name), "{name} is not in {names:?}");
    }
}

#[test]
fn test_scroll_bars_do_not_cover_the_remove_buttons() {
    let mut harness = Harness::with_settings_open(); // the real, small window
    harness.app.settings_state.open_page(Page::WatchDirectories);
    harness.app.config.auto_discover_roots = vec!["/x/watched".into()];
    harness.frame();
    let button = harness.find_text("\u{d7}").unwrap();
    // Pointing near the edge is what makes the page's scroll bar grow
    harness.events = vec![egui::Event::PointerMoved(button)];
    for _ in 0..30 {
        harness.frame();
    }
    harness.click_text("\u{d7}");
    assert!(harness.app.config.auto_discover_roots.is_empty());
}
