//! The look and the controls that imitate macOS.

mod common;

use common::Harness;
use eframe::egui;
use gitmap::config::{DataMode, TimeRange, ViewMode};

/// The color that fills the window.
fn background(harness: &mut Harness) -> egui::Color32 {
    let window = egui::vec2(420.0, harness.height);
    let shapes = harness.frame().shapes;
    let fill = shapes.iter().find_map(|clipped| match &clipped.shape {
        egui::Shape::Rect(r) if r.rect.size() == window => Some(r.fill),
        _ => None,
    });
    fill.expect("the window has a background")
}

#[test]
fn test_follows_light_and_dark_mode() {
    let mut harness = Harness::open();
    assert!(background(&mut harness).r() < 60);
    harness.system_theme = egui::Theme::Light;
    harness.frame();
    assert!(background(&mut harness).r() > 200);
}

#[test]
fn test_leaves_a_translucent_window_to_the_system() {
    let mut harness = Harness::open();
    harness.app.window_is_translucent = true;
    let window = egui::vec2(420.0, harness.height);
    let painted = harness.frame().shapes.iter().any(|clipped| match &clipped.shape {
        egui::Shape::Rect(r) => r.rect.size() == window && r.fill.a() > 0,
        _ => false,
    });
    assert!(!painted);
}

#[test]
fn test_switches_between_commits_and_lines() {
    let mut harness = Harness::open();
    harness.click_text("Lines");
    assert_eq!(harness.app.config.data_mode, DataMode::LinesChanged);
    // The first "Commits" is the control, the second is in the stats
    harness.click_text("Commits");
    assert_eq!(harness.app.config.data_mode, DataMode::Commits);
}

#[test]
fn test_choosing_a_time_range_from_the_menu() {
    let mut harness = Harness::open();
    harness.app.config.view_mode = ViewMode::Year;
    let current = harness.app.config.time_range.label();
    harness.click_text(current);
    harness.click_text(TimeRange::Weeks2.label());
    assert_eq!(harness.app.config.time_range, TimeRange::Weeks2);
    assert_eq!(harness.app.config.view_mode, ViewMode::Rolling);
    assert!(!harness.shows(TimeRange::Days30.label()), "the menu closes");
}

#[test]
fn test_clicking_a_switch_row_flips_it() {
    let mut harness = Harness::with_settings_open();
    harness.height = 2000.0;
    harness.frame();
    let before = harness.app.config.count_all_branches;
    harness.click_text("Count all local branches");
    assert_eq!(harness.app.config.count_all_branches, !before);
}
