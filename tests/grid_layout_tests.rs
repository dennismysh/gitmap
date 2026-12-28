//! How the grid uses the popover in each timeframe.

mod common;

use chrono::{Datelike, Duration, NaiveDate};
use common::Harness;
use eframe::egui;
use gitmap::config::{TimeRange, ViewMode};
use gitmap::heatmap::{compact_number, grid_dates_ending, EMPTY_CELL};

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
/// Popover width less its margins
const RIGHT_EDGE: f32 = 420.0 - 16.0;

fn show(harness: &mut Harness, range: TimeRange) {
    harness.app.config.view_mode = ViewMode::Rolling;
    harness.app.config.time_range = range;
    harness.frame();
}

/// The cells of days without commits, whether or not they are scrolled into view.
fn cells(harness: &mut Harness) -> Vec<egui::Rect> {
    let [r, g, b, a] = EMPTY_CELL;
    let empty = egui::Color32::from_rgba_unmultiplied(r, g, b, a);
    harness
        .frame()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            // The legend's squares are smaller
            egui::Shape::Rect(r) if r.fill == empty && r.rect.height() > 13.0 => Some(r.rect),
            _ => None,
        })
        .collect()
}

#[test]
fn test_shows_exactly_the_days_in_the_range() {
    let mut harness = Harness::open();
    for &range in TimeRange::all() {
        show(&mut harness, range);
        assert_eq!(cells(&mut harness).len() as i64, range.days(), "{}", range.label());
    }
}

#[test]
fn test_grid_fills_the_width_up_to_six_months() {
    let mut harness = Harness::open();
    for &range in TimeRange::all().iter().filter(|r| **r != TimeRange::Months12) {
        show(&mut harness, range);
        let right = cells(&mut harness).iter().map(|c| c.right()).fold(0.0, f32::max);
        assert!((right - RIGHT_EDGE).abs() < 1.0, "{}: ends at {right}", range.label());
    }
}

#[test]
fn test_no_week_is_cut_off_when_the_grid_scrolls() {
    let mut harness = Harness::open();
    show(&mut harness, TimeRange::Months12);
    // The left edge of the grid, after the weekdays
    let edge = 16.0 + 30.0;
    for cell in cells(&mut harness) {
        assert!(cell.right() < edge + 0.1 || cell.left() > edge - 0.1, "{cell:?} is cut off");
    }
}

#[test]
fn test_weekdays_stay_visible_in_every_view() {
    let mut harness = Harness::open();
    let assert_weekdays = |harness: &mut Harness, view: &str| {
        let text = harness.visible_text();
        for day in WEEKDAYS {
            assert!(text.iter().any(|t| t == day), "{view}: {day} is missing");
        }
    };
    assert_weekdays(&mut harness, "year");
    for &range in TimeRange::all() {
        show(&mut harness, range);
        assert_weekdays(&mut harness, range.label());
    }
}

#[test]
fn test_cells_scrolled_behind_the_weekdays_cannot_be_hovered() {
    let mut harness = Harness::open();
    show(&mut harness, TimeRange::Months12);
    let label = harness.find_text("Wed").unwrap();
    // Two points, since one can be in the gap between two cells, depending on the font
    let points = [label.x, label.x + 4.0];
    let hidden = cells(&mut harness)
        .iter()
        .any(|cell| points.iter().any(|&x| cell.x_range().contains(x)));
    assert!(hidden, "a cell is scrolled behind the label");

    for x in points {
        harness.events.push(egui::Event::PointerMoved(egui::pos2(x, label.y)));
        harness.frame();
        assert!(!harness.shows("No commits"));
    }
}

#[test]
fn test_grid_dates_ending_has_no_gaps() {
    let end = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
    let weeks = grid_dates_ending(end, 2);
    assert_eq!(weeks.len(), 2);
    let days: Vec<_> = weeks.concat();
    assert_eq!(days.len(), 14);
    assert_eq!(days[0], end - Duration::days(13));
    assert_eq!(days[13], end);
    assert_eq!(weeks[0][0].weekday(), weeks[1][0].weekday());
}

#[test]
fn test_compact_number() {
    for (value, expected) in [
        (0, "0"),
        (999, "999"),
        (1_000, "1.0k"),
        (1_999, "1.9k"),
        (72_345, "72k"),
        (999_999, "999k"),
        (1_400_000, "1.4M"),
    ] {
        assert_eq!(compact_number(value), expected);
    }
}
