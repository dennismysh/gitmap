//! The popover must open showing today.

mod common;

use chrono::Datelike;
use common::{commits, init_repo, Harness};
use eframe::egui;
use gitmap::config::{TimeRange, ViewMode};

fn this_year() -> i32 {
    chrono::Local::now().year()
}

/// Whether today's cell is drawn fully inside the visible area. Expects today
/// to be the only day with commits, so its cell is the only one in full color.
fn today_is_visible(harness: &mut Harness) -> bool {
    let accent = egui::Color32::from_rgb(0x39, 0xd3, 0x53);
    let output = harness.frame();
    let cells: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            // The legend uses the same color but smaller squares
            egui::Shape::Rect(r) if r.fill == accent && r.rect.height() > 13.0 => {
                // Allow for rounding: cells reach exactly to the edge
                Some(clipped.clip_rect.expand(0.1).contains_rect(r.rect))
            }
            _ => None,
        })
        .collect();
    assert_eq!(cells.len(), 1, "expected exactly one cell for today");
    cells[0]
}

/// The popover, open, with one commit made today.
fn harness_with_commit_today(dir: &std::path::Path) -> Harness {
    let mut harness = Harness::open();
    harness.app.config.tracked_repos.push(init_repo(dir));
    harness.app.rescan_all();
    harness.run_until("repo scanned", |app| commits(app) == 1);
    harness
}

fn reopen(harness: &mut Harness) {
    harness.click_tray_icon();
    harness.frame();
    harness.click_tray_icon();
    harness.frame();
}

#[test]
fn test_opens_on_current_year() {
    let mut harness = Harness::open();
    harness.app.config.selected_year = this_year() - 1;
    harness.frame();
    assert_eq!(harness.app.config.selected_year, this_year() - 1);
    reopen(&mut harness);
    assert_eq!(harness.app.config.selected_year, this_year());
}

#[test]
fn test_today_is_visible_in_every_view() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = harness_with_commit_today(dir.path());
    assert!(today_is_visible(&mut harness), "year view");

    // Coming back from another year
    harness.app.config.selected_year -= 1;
    harness.frame();
    harness.app.config.selected_year += 1;
    assert!(today_is_visible(&mut harness), "back to this year");

    harness.app.config.view_mode = ViewMode::Rolling;
    for &range in TimeRange::all() {
        harness.app.config.time_range = range;
        assert!(today_is_visible(&mut harness), "{}", range.label());
    }

    reopen(&mut harness);
    assert!(today_is_visible(&mut harness), "reopened");
}

#[test]
fn test_does_not_fight_manual_scrolling() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = harness_with_commit_today(dir.path());
    harness.app.config.view_mode = ViewMode::Rolling;
    harness.app.config.time_range = TimeRange::Months12;
    assert!(today_is_visible(&mut harness));

    // Scroll back to the oldest weeks, with the pointer over the heatmap
    harness.events = vec![
        egui::Event::PointerMoved(egui::pos2(200.0, 110.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(5000.0, 0.0),
            modifiers: egui::Modifiers::NONE,
        },
    ];
    for _ in 0..60 {
        harness.frame();
    }
    assert!(!today_is_visible(&mut harness), "scrolled away and stayed there");

    reopen(&mut harness);
    assert!(today_is_visible(&mut harness), "reopening returns to today");
}

#[test]
fn test_colors_scale_to_the_busiest_day_shown() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    // Far busier than today, but outside this year's view
    let long_ago = format!("{}-06-15T12:00:00Z", this_year() - 2);
    for _ in 0..10 {
        let status = std::process::Command::new("git")
            .args(["-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "old"])
            .env("GIT_AUTHOR_DATE", &long_ago)
            .current_dir(&repo)
            .status()
            .unwrap();
        assert!(status.success());
    }
    let mut harness = Harness::open();
    harness.app.config.tracked_repos.push(repo);
    harness.app.rescan_all();
    harness.run_until("repo scanned", |app| commits(app) == 11);
    // Fails if today's cell isn't drawn in full color
    assert!(today_is_visible(&mut harness));
}
