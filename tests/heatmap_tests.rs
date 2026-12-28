use chrono::Datelike;
use gitmap::heatmap::{
    color_for_level, grid_dates, level_by_rank, level_for_value, normalize_hex, parse_hex,
};

#[test]
fn test_grid_dates_for_year() {
    let dates = grid_dates(2026);
    assert!(!dates.is_empty());
    assert!(dates.len() >= 52);
    for week in &dates {
        assert_eq!(week.len(), 7);
    }
    assert_eq!(dates[0][0].weekday(), chrono::Weekday::Mon);
}

#[test]
fn test_level_for_value_zero_is_level_0() {
    assert_eq!(level_for_value(0, 10), 0);
}

#[test]
fn test_level_for_value_max_is_level_4() {
    assert_eq!(level_for_value(10, 10), 4);
}

#[test]
fn test_level_for_value_distributes_evenly() {
    let level = level_for_value(5, 20);
    assert!(level >= 1 && level <= 3);
}

#[test]
fn test_level_by_rank_is_not_skewed_by_a_huge_value() {
    let values = [10, 20, 30, 40, 50, 60, 70, 600_000];
    let levels = values.map(|value| level_by_rank(value, &values));
    assert_eq!(levels, [1, 1, 2, 2, 3, 3, 4, 4]);
    assert_eq!(level_by_rank(0, &values), 0);
    assert_eq!(level_by_rank(0, &[]), 0);
    // The only active day is the busiest one
    assert_eq!(level_by_rank(5, &[5]), 4);
}

#[test]
fn test_color_for_level_returns_5_levels() {
    let base = "#39d353";
    for level in 0..=4 {
        let color = color_for_level(level, base);
        assert_eq!(color.len(), 4);
    }
}

#[test]
fn test_parse_hex_accepts_only_six_hex_digits() {
    assert_eq!(parse_hex("#39d353"), Some([0x39, 0xd3, 0x53]));
    assert_eq!(parse_hex("39D353"), Some([0x39, 0xd3, 0x53]));
    // "#aéaé" is 7 bytes long, so it used to pass the length check and then panic
    for bad in ["", "#", "#fff", "#zzzzzz", "#+1+1+1", "#aéaé", "##39d353"] {
        assert_eq!(parse_hex(bad), None, "{bad:?}");
    }
}

#[test]
fn test_invalid_accent_falls_back_to_default() {
    assert_eq!(color_for_level(4, "#aéaé"), color_for_level(4, "#39d353"));
}

#[test]
fn test_normalize_hex_accepts_common_ways_to_type_a_color() {
    for typed in ["#39d353", "39D353", " #39d353 "] {
        assert_eq!(normalize_hex(typed).as_deref(), Some("#39d353"), "{typed:?}");
    }
    assert_eq!(normalize_hex("#0f0").as_deref(), Some("#00ff00"));
    assert_eq!(normalize_hex("0F0").as_deref(), Some("#00ff00"));
    for bad in ["", "#", "#ab", "#abcd", "#zzz", "##39d353", "##0f", "\u{e9}\u{e9}\u{e9}"] {
        assert_eq!(normalize_hex(bad), None, "{bad:?}");
    }
}
