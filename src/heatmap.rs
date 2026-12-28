use chrono::{Datelike, NaiveDate};

/// Generate the grid of dates for a given year.
/// Returns Vec<Vec<NaiveDate>> where outer = weeks (columns), inner = days Mon-Sun (rows).
/// Pads the first and last weeks to always have 7 entries.
pub fn grid_dates(year: i32) -> Vec<Vec<NaiveDate>> {
    let jan1 = NaiveDate::from_ymd_opt(year, 1, 1).unwrap();
    let dec31 = NaiveDate::from_ymd_opt(year, 12, 31).unwrap();

    // Find the Monday of the week containing Jan 1
    let start = jan1 - chrono::Duration::days(jan1.weekday().num_days_from_monday() as i64);
    // Find the Sunday of the week containing Dec 31
    let end = dec31 + chrono::Duration::days(6 - dec31.weekday().num_days_from_monday() as i64);

    let mut weeks = Vec::new();
    let mut current = start;

    while current <= end {
        let mut week = Vec::with_capacity(7);
        for _ in 0..7 {
            week.push(current);
            current += chrono::Duration::days(1);
        }
        weeks.push(week);
    }

    weeks
}

/// Generate the grid of dates for an arbitrary date range.
/// Returns Vec<Vec<NaiveDate>> where outer = weeks (columns), inner = days Mon-Sun (rows).
/// Pads first and last weeks to always have 7 entries.
pub fn grid_dates_range(start: NaiveDate, end: NaiveDate) -> Vec<Vec<NaiveDate>> {
    let first = start - chrono::Duration::days(start.weekday().num_days_from_monday() as i64);
    let last = end + chrono::Duration::days(6 - end.weekday().num_days_from_monday() as i64);

    let mut weeks = Vec::new();
    let mut current = first;

    while current <= last {
        let mut week = Vec::with_capacity(7);
        for _ in 0..7 {
            week.push(current);
            current += chrono::Duration::days(1);
        }
        weeks.push(week);
    }

    weeks
}

/// The last `weeks` weeks up to and including `end`, one per column.
/// Every column ends on the same weekday as `end`, so none is partly empty.
pub fn grid_dates_ending(end: NaiveDate, weeks: i64) -> Vec<Vec<NaiveDate>> {
    (0..weeks)
        .rev()
        .map(|weeks_ago| {
            (0..7)
                .rev()
                .map(|days| end - chrono::Duration::days(weeks_ago * 7 + days))
                .collect()
        })
        .collect()
}

/// Shorten a number to fit in a cell, such as 950, 1.2k, 72k or 1.4M.
pub fn compact_number(value: u32) -> String {
    let (scaled, unit) = match value {
        0..=999 => return value.to_string(),
        1_000..=999_999 => (value as f64 / 1_000.0, "k"),
        _ => (value as f64 / 1_000_000.0, "M"),
    };
    // Round down, so 999,999 is 999k and not 1000k
    if scaled < 10.0 {
        format!("{:.1}{unit}", (scaled * 10.0).floor() / 10.0)
    } else {
        format!("{}{unit}", scaled.floor())
    }
}

/// Map a value to a level 0-4 based on the maximum value in the dataset.
pub fn level_for_value(value: u32, max_value: u32) -> u8 {
    if value == 0 {
        return 0;
    }
    if max_value == 0 {
        return 0;
    }
    let ratio = value as f32 / max_value as f32;
    match ratio {
        r if r <= 0.25 => 1,
        r if r <= 0.50 => 2,
        r if r <= 0.75 => 3,
        _ => 4,
    }
}

/// Map a value to a level 0-4 by its rank among all `values`, which must be
/// sorted and without zeros. A quarter of them gets each level, so a few huge
/// values can't push all others down to level 1.
pub fn level_by_rank(value: u32, values: &[u32]) -> u8 {
    if value == 0 || values.is_empty() {
        return 0;
    }
    let up_to_value = values.partition_point(|v| *v <= value);
    (4 * up_to_value).div_ceil(values.len()).max(1) as u8
}

/// The color of a day without commits
pub const EMPTY_CELL: [u8; 4] = [128, 128, 128, 38];

const DEFAULT_ACCENT: [u8; 3] = [0x39, 0xd3, 0x53];

/// Parse a hex color string like "#39d353" into [r, g, b].
/// Returns None unless it is exactly six hex digits after an optional '#'.
pub fn parse_hex(hex: &str) -> Option<[u8; 3]> {
    let digits = hex.strip_prefix('#').unwrap_or(hex);
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    Some([(value >> 16) as u8, (value >> 8) as u8, value as u8])
}

/// Turn a typed color into the "#rrggbb" form that is saved.
/// The '#' is optional, and three digits are short for six, as in CSS.
pub fn normalize_hex(input: &str) -> Option<String> {
    let input = input.trim();
    let digits = input.strip_prefix('#').unwrap_or(input);
    let digits = match digits.chars().count() {
        3 => digits.chars().flat_map(|c| [c, c]).collect(),
        _ => digits.to_string(),
    };
    let [r, g, b] = parse_hex(&digits).filter(|_| !digits.starts_with('#'))?;
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// Return an RGBA color [r, g, b, a] for a given level (0-4) and base accent color.
/// Level 0 = faint gray, levels 1-4 = increasing intensity of the accent color.
/// Lower levels are see-through, so they fit both light and dark backgrounds.
/// An invalid accent color falls back to the default green.
pub fn color_for_level(level: u8, accent_hex: &str) -> [u8; 4] {
    let [r, g, b] = parse_hex(accent_hex).unwrap_or(DEFAULT_ACCENT);

    match level {
        0 => EMPTY_CELL,
        1 => [r, g, b, 77],
        2 => [r, g, b, 128],
        3 => [r, g, b, 184],
        _ => [r, g, b, 255],
    }
}
