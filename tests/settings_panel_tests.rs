//! What the controls in the settings panel do.

mod common;

use common::{init_repo, Harness};
use eframe::egui;
use std::path::PathBuf;

/// Settings in a window tall enough to show everything.
fn open_settings() -> Harness {
    let mut harness = Harness::with_settings_open();
    harness.height = 2000.0;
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
    harness.events = vec![egui::Event::Key {
        key: egui::Key::Enter,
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
    let text = harness.visible_text().concat();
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
    let mut harness = open_settings();
    harness.app.config.tracked_repos.push("/x/one".into());
    harness.click_text("\u{d7}");
    assert!(harness.app.config.tracked_repos.is_empty());
    assert_eq!(harness.app.config.untracked_repos, [PathBuf::from("/x/one")]);
}

#[test]
fn test_untrack_all_asks_first_and_track_all_undoes_it() {
    let repos = [PathBuf::from("/x/one"), PathBuf::from("/x/two")];
    let mut harness = open_settings();
    harness.app.config.tracked_repos = repos.to_vec();

    harness.click_text("Untrack all");
    assert!(harness.shows("Untrack 2 repositories?"));
    harness.click_text("Cancel");
    assert_eq!(harness.app.config.tracked_repos, repos);
    assert!(!harness.shows("Untrack 2 repositories?"));

    harness.click_text("Untrack all");
    harness.click_text("Yes, untrack");
    assert!(harness.app.config.tracked_repos.is_empty());

    harness.click_text("Track all");
    assert_eq!(harness.app.config.tracked_repos, repos);
    assert!(harness.app.config.untracked_repos.is_empty());
}

#[test]
fn test_unanswered_untrack_all_is_forgotten_when_settings_close() {
    let mut harness = open_settings();
    harness.app.config.tracked_repos.push("/x/one".into());
    harness.click_text("Untrack all");
    harness.click_text("\u{25C0} Back");
    harness.app.show_settings = true;
    assert!(!harness.shows("Untrack 1 repository?"));
    assert_eq!(harness.app.config.tracked_repos.len(), 1);
}

#[test]
fn test_repos_with_the_same_name_show_where_they_are() {
    let mut harness = open_settings();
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
    let mut harness = open_settings();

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
    let mut harness = open_settings();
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

    harness.click_text("\u{25C0} Back");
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
