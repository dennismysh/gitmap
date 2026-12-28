//! The stats page: everything there is to know about the user's commits.

use chrono::NaiveDate;
use eframe::egui;
use egui::{Align2, Color32, Rect, RichText, Sense, Ui};
use std::path::{Path, PathBuf};

use crate::analysis::{
    analyze, benford, benford_chi_squared, AiWork, Analysis, Notable, Period, BENFORD_LIMIT,
    GAP_LABELS, RHYTHM_DAYS,
};
use crate::heatmap::{color_for_level, compact_number, level_for_value};
use crate::store::CommitStore;
use crate::ui::charts::{
    bar_row, clipped_text, legend_entry, share_bar, sparkline, split_bar, text, tooltip, Columns,
    ROW_HEIGHT,
};
use crate::ui::theme::{self, Palette};

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
/// Short forms of `GAP_LABELS`
const GAP_AXIS: [&str; GAP_LABELS.len()] =
    ["<1m", "1m+", "5m+", "15m+", "1h+", "4h+", "1d+", "3d+", "7d+"];
const MAX_REPO_ROWS: usize = 12;
const MAX_BAR_ROWS: usize = 8;
/// Narrower than this, cards go below each other
const TWO_COLUMN_WIDTH: f32 = 560.0;

#[derive(PartialEq)]
struct Inputs {
    revision: u64,
    period: Period,
    repo: Option<PathBuf>,
    today: NaiveDate,
}

pub struct StatsState {
    pub period: Period,
    /// The only repo to show, or None for all
    pub repo: Option<PathBuf>,
    /// The last result, and what it was computed from
    computed: Option<(Inputs, Option<Analysis>)>,
}

impl Default for StatsState {
    fn default() -> Self {
        Self {
            period: Period::Year,
            repo: None,
            computed: None,
        }
    }
}

impl StatsState {
    /// Free the results, which are only needed while the page is open.
    pub fn on_close(&mut self) {
        self.repo = None;
        self.computed = None;
    }

    fn update(&mut self, store: &CommitStore) {
        // The repo may have been removed meanwhile
        self.repo = self.repo.take().filter(|repo| store.repo(repo).is_some());
        let inputs = Inputs {
            revision: store.revision(),
            period: self.period,
            repo: self.repo.clone(),
            today: chrono::Local::now().date_naive(),
        };
        if self.computed.as_ref().is_none_or(|(computed_from, _)| *computed_from != inputs) {
            let analysis = analyze(store, inputs.repo.as_deref(), inputs.period, inputs.today);
            self.computed = Some((inputs, analysis));
        }
    }
}

/// Colors made from the user's accent color.
struct Accent {
    full: Color32,
    /// For the second of two related things
    half: Color32,
    hex: String,
}

impl Accent {
    fn new(hex: &str) -> Self {
        Self {
            full: level_color(4, hex),
            half: level_color(2, hex),
            hex: hex.to_string(),
        }
    }
}

fn level_color(level: u8, accent: &str) -> Color32 {
    let [r, g, b, a] = color_for_level(level, accent);
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub fn draw_period_picker(ui: &mut Ui, state: &mut StatsState) {
    let periods = [
        (Period::Days30, "30 days", "Last 30 days"),
        (Period::Days90, "90 days", "Last 90 days"),
        (Period::Year, "12 months", "Last 12 months"),
        (Period::All, "All time", "Everything since your first commit"),
    ];
    theme::segmented(ui, &mut state.period, &periods);
}

pub fn draw_stats_page(
    ui: &mut Ui,
    state: &mut StatsState,
    store: &CommitStore,
    accent: &str,
    scanning: bool,
) {
    state.update(store);
    let secondary = Palette::of(ui).secondary;
    if scanning {
        let note = "Still reading your repos, so these numbers can go up.";
        ui.label(RichText::new(note).size(11.0).color(secondary));
    }
    if let Some(repo) = state.repo.clone() {
        ui.horizontal(|ui| {
            ui.label(format!("Only {}", repo_name(&repo))).on_hover_text(repo.display().to_string());
            if ui.button("Show all repos").clicked() {
                state.repo = None;
            }
        });
    }
    let Some((_, Some(a))) = &state.computed else {
        ui.label(RichText::new("No commits in this period.").color(secondary));
        return;
    };

    let accent = Accent::new(accent);
    let mut chosen_repo = None;
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        // Keeps the cards clear of the scroll bar
        ui.set_width(ui.available_width() - 8.0);
        ui.spacing_mut().item_spacing.y = 8.0;

        tiles(ui, a);
        card(ui, "Commits", &format!("Your commits {}", per_bucket(a)), |ui| timeline(ui, a, &accent));

        section(ui, "Made with AI");
        side_by_side(
            ui,
            |ui| card(ui, "Who made the commits", "Going by the marks AI tools leave in git", |ui| {
                ai_split(ui, a, &accent)
            }),
            |ui| card(ui, "Which AI", "Commits by tool and model", |ui| ai_tools(ui, a, &accent)),
        );

        if a.commits > 0 {
            section(ui, "When");
            card(ui, "Punch card", "Commits by weekday and hour, where you were at the time", |ui| {
                punch_card(ui, a, &accent)
            });
            side_by_side(
                ui,
                |ui| card(ui, "Time between commits", "From each commit to the next", |ui| {
                    gaps(ui, a, &accent)
                }),
                |ui| card(ui, "Sessions", "Commits less than 2 hours apart", |ui| sessions(ui, a)),
            );

            section(ui, "What");
            side_by_side(
                ui,
                |ui| card(ui, "Commit size", "Commits by lines changed", |ui| sizes(ui, a, &accent)),
                |ui| card(ui, "Languages", "Lines changed", |ui| languages(ui, a, &accent)),
            );
            side_by_side(
                ui,
                |ui| card(ui, "Commit types", "From messages like \"feat: ...\"", |ui| {
                    kinds(ui, a, &accent)
                }),
                |ui| card(ui, "Opening words", "How your messages start", |ui| words(ui, a, &accent)),
            );

            section(ui, "Where");
            let hint = if a.repos.len() == 1 { "" } else { "Click one to see only that repo" };
            card(ui, "Repos", hint, |ui| chosen_repo = repos(ui, a, &accent));

            section(ui, "Deep nerdery");
            side_by_side(
                ui,
                |ui| card(ui, "Rhythm", "How alike days are that lie this far apart", |ui| {
                    rhythm(ui, a, &accent)
                }),
                |ui| card(ui, "Benford's law", "First digit of the lines changed per commit", |ui| {
                    first_digits(ui, a, &accent)
                }),
            );
            side_by_side(
                ui,
                |ui| card(ui, "Theory", "", |ui| theory(ui, a)),
                |ui| card(ui, "Records", "", |ui| records(ui, a)),
            );
        }
        ui.add_space(4.0);
    });
    if chosen_repo.is_some() {
        state.repo = chosen_repo;
    }
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).size(15.0));
}

fn card(ui: &mut Ui, title: &str, subtitle: &str, contents: impl FnOnce(&mut Ui)) {
    theme::card(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        let p = Palette::of(ui);
        ui.label(RichText::new(title).size(13.0));
        if !subtitle.is_empty() {
            ui.label(RichText::new(subtitle).size(11.0).color(p.secondary));
        }
        ui.add_space(4.0);
        contents(ui);
    });
}

fn side_by_side(ui: &mut Ui, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    if ui.available_width() < TWO_COLUMN_WIDTH {
        left(ui);
        right(ui);
        return;
    }
    ui.columns(2, |columns| {
        // The columns' own layout would stretch lines of text to fill them
        columns[0].vertical(left);
        columns[1].vertical(right);
    });
}

/// A line below a chart that says what to make of it.
fn note(ui: &mut Ui, note: impl Into<String>) {
    let secondary = Palette::of(ui).secondary;
    ui.label(RichText::new(note).size(11.0).color(secondary));
}

/// A name on the left and its value on the right, explained when pointed at.
fn fact(ui: &mut Ui, name: &str, value: impl Into<String>, help: &str) {
    let p = Palette::of(ui);
    let value = value.into();
    let size = egui::vec2(ui.available_width(), ROW_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("{name}: {value}"))
    });
    let value_rect = text(ui, rect.right_center(), Align2::RIGHT_CENTER, &value, 12.0, p.text);
    let room = value_rect.left() - rect.left() - 8.0;
    clipped_text(ui, rect.left_center(), room, name, 12.0, p.secondary);
    if response.hovered() && !help.is_empty() {
        tooltip(&response, help);
    }
}

fn tiles(ui: &mut Ui, a: &Analysis) {
    let change = match a.previous_commits {
        Some(0) | None => format!("{} merges", a.merges),
        Some(before) => {
            let change = 100.0 * (f64::from(a.commits) / f64::from(before) - 1.0);
            format!("{}{:.0}% vs. before", if change < 0.0 { "\u{2212}" } else { "+" }, change.abs())
        }
    };
    let days = (a.end - a.start).num_days() + 1;
    let everyone = a.commits + a.by_ai;
    let tiles = [
        ("Commits", grouped(a.commits.into()), change),
        (
            "Lines changed",
            compact(a.insertions + a.deletions),
            format!("+{} \u{2212}{}", compact(a.insertions), compact(a.deletions)),
        ),
        ("Active days", a.active_days.to_string(), format!("{} of days", percent(a.active_days, days as u32))),
        (
            "Day streak",
            a.current_streak.to_string(),
            format!("longest {}", a.longest_streak.map_or(0, |(length, _, _)| length)),
        ),
        (
            "Repos",
            a.repos.len().to_string(),
            match a.repos.len() {
                0 | 1 => " ".to_string(),
                _ => format!("like {:.1} equal ones", a.effective_repos),
            },
        ),
        (
            "Involving AI",
            percent(a.with_ai + a.by_ai, everyone),
            format!("{} commits", grouped((a.with_ai + a.by_ai).into())),
        ),
    ];
    let per_row = if ui.available_width() < TWO_COLUMN_WIDTH { 3 } else { 6 };
    let p = Palette::of(ui);
    for row in tiles.chunks(per_row) {
        ui.columns(per_row, |columns| {
            for (ui, (name, value, detail)) in columns.iter_mut().zip(row) {
                theme::card(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(*name).size(11.0).color(p.secondary));
                    ui.label(RichText::new(value).size(20.0));
                    let detail = RichText::new(detail).size(10.0).color(p.secondary);
                    ui.add(egui::Label::new(detail).truncate());
                });
            }
        });
    }
}

fn per_bucket(a: &Analysis) -> &'static str {
    match a.buckets.iter().map(|b| (b.end - b.start).num_days() + 1).max().unwrap_or(1) {
        1 => "each day",
        2..=7 => "each week",
        8..=31 => "each month",
        32..=92 => "each quarter",
        _ => "each year",
    }
}

fn bucket_name(a: &Analysis, i: usize) -> String {
    let bucket = &a.buckets[i];
    if bucket.start == bucket.end {
        return bucket.start.format("%a, %b %-d, %Y").to_string();
    }
    date_range(bucket.start, bucket.end)
}

fn bucket_labels(a: &Analysis) -> Vec<(usize, String)> {
    let format = match (a.end - a.start).num_days() {
        ..=45 => "%b %-d",
        46..=400 => "%b",
        _ => "%Y",
    };
    let mut labels: Vec<(usize, String)> = Vec::new();
    for (i, bucket) in a.buckets.iter().enumerate() {
        let label = bucket.start.format(format).to_string();
        if labels.last().is_none_or(|(_, last)| *last != label) {
            labels.push((i, label));
        }
    }
    labels
}

fn timeline(ui: &mut Ui, a: &Analysis, accent: &Accent) {
    Columns {
        name: "Your commits over time",
        height: 130.0,
        values: a.buckets.iter().map(|bucket| vec![bucket.commits().into()]).collect(),
        colors: &[accent.full],
        labels: bucket_labels(a),
        expected: None,
        format_axis: axis_count,
    }
    .show(ui, |i| {
        let bucket = &a.buckets[i];
        format!(
            "{}\n{}, +{} \u{2212}{} lines",
            bucket_name(a, i),
            count(bucket.commits(), "commit"),
            grouped(bucket.insertions.into()),
            grouped(bucket.deletions.into())
        )
    });
}

fn ai_split(ui: &mut Ui, a: &Analysis, accent: &Accent) {
    let gray = Palette::of(ui).control_pressed;
    let alone = a.commits - a.with_ai;
    let total = a.commits + a.by_ai;
    let parts = [
        (a.by_ai, accent.full, "Made by AI"),
        (a.with_ai, accent.half, "You with AI"),
        (alone, gray, "Just you, as far as git shows"),
    ];
    split_bar(
        ui,
        "Commits made by AI, by you with AI and by just you",
        &parts.map(|(commits, color, _)| (commits.into(), color)),
    );
    ui.add_space(2.0);
    for (commits, color, name) in parts {
        ui.horizontal(|ui| {
            legend_entry(ui, color, name);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let value = format!("{}  ({})", grouped(commits.into()), percent(commits, total));
                ui.label(RichText::new(value).size(12.0));
            });
        });
    }
    ui.add_space(4.0);
    Columns {
        name: "Commits over time by who made them",
        height: 95.0,
        values: a
            .buckets
            .iter()
            .map(|b| vec![b.by_ai.into(), b.with_ai.into(), b.alone.into()])
            .collect(),
        colors: &[accent.full, accent.half, gray],
        labels: bucket_labels(a),
        expected: None,
        format_axis: axis_count,
    }
    .show(ui, |i| {
        let bucket = &a.buckets[i];
        format!(
            "{}\nMade by AI: {}\nYou with AI: {}\nJust you: {}",
            bucket_name(a, i),
            bucket.by_ai,
            bucket.with_ai,
            bucket.alone
        )
    });
    note(
        ui,
        "Commits made by AI are not in your totals or the grid. AI help that left no mark in git \
         can't be seen.",
    );
}

fn ai_tools(ui: &mut Ui, a: &Analysis, accent: &Accent) {
    if a.ai_tools.is_empty() {
        note(ui, "No commit in this period names an AI tool.");
        return;
    }
    let p = Palette::of(ui);
    const MADE: f32 = 100.0;
    const HELPED: f32 = 42.0;

    let (header, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 13.0), Sense::hover());
    for (from_right, name) in [(MADE, "Made"), (HELPED, "Helped"), (0.0, "Lines")] {
        let pos = header.right_center() - egui::vec2(from_right, 0.0);
        text(ui, pos, Align2::RIGHT_CENTER, name, 10.0, p.secondary);
    }

    let most = a.ai_tools[0].total.commits();
    let row = |ui: &mut Ui, name: &str, work: &AiWork, is_model: bool| {
        let size = egui::vec2(ui.available_width(), ROW_HEIGHT + 5.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let lines = work.insertions + work.deletions;
        let details = format!(
            "{name}\n{} it made itself\n{} of yours that name it\n+{} \u{2212}{} lines",
            count(work.made, "commit"),
            count(work.helped, "commit"),
            grouped(work.insertions),
            grouped(work.deletions)
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, details.replace('\n', ", "))
        });
        let indent = if is_model { 12.0 } else { 0.0 };
        let color = if is_model { p.secondary } else { p.text };
        let left = rect.left_center() + egui::vec2(indent, -3.0);
        clipped_text(ui, left, rect.width() - MADE - 34.0 - indent, name, 12.0, color);
        for (from_right, value) in
            [(MADE, work.made.into()), (HELPED, work.helped.into()), (0.0, lines)]
        {
            let pos = rect.right_center() - egui::vec2(from_right, 3.0);
            text(ui, pos, Align2::RIGHT_CENTER, compact(value), 11.0, color);
        }
        let track = Rect::from_min_max(
            egui::pos2(rect.left() + indent, rect.bottom() - 6.0),
            egui::pos2(rect.right(), rect.bottom() - 2.0),
        );
        let bar_color = if is_model { accent.half } else { accent.full };
        share_bar(ui, track, f64::from(work.commits()) / f64::from(most), bar_color);
        if response.hovered() {
            tooltip(&response, details);
        }
    };
    for tool in &a.ai_tools {
        row(ui, tool.name, &tool.total, false);
        for (model, work) in &tool.models {
            match model {
                Some(model) => row(ui, model, work, true),
                // Alone it says nothing the row above doesn't
                None if tool.models.len() > 1 => row(ui, "Model not named", work, true),
                None => {}
            }
        }
    }
    note(ui, "\"Helped\" means one of your commits names it, such as in \"Co-Authored-By\".");
}

fn punch_card(ui: &mut Ui, a: &Analysis, accent: &Accent) {
    const LABEL_WIDTH: f32 = 30.0;
    const TOTAL_WIDTH: f32 = 90.0;
    const TOTAL_HEIGHT: f32 = 30.0;
    const ROW: f32 = 17.0;
    const GAP: f32 = 2.0;
    let p = Palette::of(ui);

    let size = egui::vec2(ui.available_width(), TOTAL_HEIGHT + 7.0 * ROW + 16.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| {
        let name = "Commits by weekday and hour";
        egui::WidgetInfo::labeled(egui::WidgetType::Image, true, name)
    });
    let origin = rect.min + egui::vec2(LABEL_WIDTH, TOTAL_HEIGHT);
    let slot = (rect.width() - LABEL_WIDTH - TOTAL_WIDTH) / 24.0;
    let cell_rect = |day: usize, hour: usize| {
        Rect::from_min_size(
            origin + egui::vec2(hour as f32 * slot, day as f32 * ROW),
            egui::vec2(slot - GAP, ROW - GAP),
        )
    };

    let by_day = a.punch_card.map(|hours| hours.iter().sum::<u32>());
    let by_hour: Vec<u32> =
        (0..24).map(|hour| a.punch_card.iter().map(|hours| hours[hour]).sum()).collect();
    let most = a.punch_card.iter().flatten().copied().max().unwrap_or(0);
    let most_in_day = by_day.iter().copied().max().unwrap_or(0).max(1);
    let most_in_hour = by_hour.iter().copied().max().unwrap_or(0).max(1);

    let mut hovered = None;
    for day in 0..7 {
        let row = cell_rect(day, 0);
        let label = egui::pos2(rect.left(), row.center().y);
        text(ui, label, Align2::LEFT_CENTER, WEEKDAYS[day], 10.0, p.secondary);
        for hour in 0..24 {
            let cell = cell_rect(day, hour);
            let commits = a.punch_card[day][hour];
            ui.painter().rect_filled(cell, 3, level_color(level_for_value(commits, most), &accent.hex));
            if response.hover_pos().is_some_and(|pos| cell.contains(pos)) {
                let stroke = egui::Stroke::new(1.5_f32, p.text);
                ui.painter().rect_stroke(cell, 3, stroke, egui::StrokeKind::Inside);
                hovered = Some(format!(
                    "{} {}\u{2013}{}: {}",
                    WEEKDAYS[day],
                    clock(hour),
                    clock((hour + 1) % 24),
                    count(commits, "commit")
                ));
            }
        }
        // Totals to the right
        let left = origin.x + 24.0 * slot + 6.0;
        let track = Rect::from_min_max(
            egui::pos2(left, row.top() + 3.0),
            egui::pos2(rect.right() - 32.0, row.bottom() - 3.0),
        );
        share_bar(ui, track, f64::from(by_day[day]) / f64::from(most_in_day), accent.half);
        let total = egui::pos2(rect.right(), row.center().y);
        text(ui, total, Align2::RIGHT_CENTER, compact(by_day[day].into()), 10.0, p.secondary);
    }
    for (hour, commits) in by_hour.iter().enumerate() {
        // and above
        let cell = cell_rect(0, hour);
        let height = (TOTAL_HEIGHT - 6.0) * *commits as f32 / most_in_hour as f32;
        let bar = Rect::from_min_max(
            egui::pos2(cell.left(), cell.top() - 4.0 - height),
            egui::pos2(cell.right(), cell.top() - 4.0),
        );
        ui.painter().rect_filled(bar, 2, accent.half);
        if response.hover_pos().is_some_and(|pos| {
            pos.y < origin.y && cell.x_range().contains(pos.x)
        }) {
            hovered = Some(format!("{}: {}", clock(hour), count(*commits, "commit")));
        }
        if hour % 3 == 0 {
            let label = egui::pos2(cell.left(), rect.bottom());
            text(ui, label, Align2::LEFT_BOTTOM, clock(hour), 10.0, p.secondary);
        }
    }
    if let Some(hovered) = hovered {
        tooltip(&response, hovered);
    }

    let hours = |range: std::ops::Range<usize>| percent(by_hour[range].iter().sum(), a.commits);
    let peak_hour = by_hour.iter().position(|commits| *commits == most_in_hour).unwrap_or(0);
    note(
        ui,
        format!(
            "Busiest hour: {}. Nights (12 AM\u{2013}5 AM): {}. Office hours (9 AM\u{2013}5 PM, \
             weekdays): {}. Weekends: {}.",
            clock(peak_hour),
            hours(0..5),
            percent(a.punch_card[..5].iter().flat_map(|hours| &hours[9..17]).sum(), a.commits),
            percent(by_day[5] + by_day[6], a.commits)
        ),
    );
}

fn gaps(ui: &mut Ui, a: &Analysis, accent: &Accent) {
    let total: u32 = a.gaps.iter().sum();
    Columns {
        name: "Commits by the time since the one before",
        height: 110.0,
        values: a.gaps.iter().map(|gaps| vec![f64::from(*gaps)]).collect(),
        colors: &[accent.full],
        labels: GAP_AXIS.iter().enumerate().map(|(i, label)| (i, label.to_string())).collect(),
        expected: None,
        format_axis: axis_count,
    }
    .show(ui, |i| {
        format!("{}: {} of gaps ({})", GAP_LABELS[i], percent(a.gaps[i], total), a.gaps[i])
    });
    if let Some(median) = a.median_gap {
        note(ui, format!("Half of your commits come within {} of the last.", duration(median)));
    }
}

fn sessions(ui: &mut Ui, a: &Analysis) {
    fact(ui, "Sessions", grouped(a.sessions.into()), "Runs of commits with no break over 2 hours");
    let per_session = f64::from(a.commits) / f64::from(a.sessions.max(1));
    fact(ui, "Commits per session", format!("{per_session:.1}"), "");
    fact(
        ui,
        "Time in sessions",
        format!("at least {}", duration(a.session_seconds)),
        "From the first to the last commit of each session. The work before the first commit \
         leaves no trace, so the real time is longer.",
    );
    if let Some(session) = &a.longest_session {
        fact(
            ui,
            "Longest session",
            format!(
                "{} on {}",
                duration(session.seconds),
                short_date(session.date)
            ),
            &count(session.commits, "commit"),
        );
    }
    if let Some(burstiness) = a.burstiness {
        let meaning = match burstiness {
            b if b > 0.5 => "very bursty",
            b if b > 0.2 => "bursty",
            b if b > -0.2 => "random",
            _ => "steady",
        };
        fact(
            ui,
            "Burstiness",
            format!("{burstiness:.2}, {meaning}"),
            "From \u{2212}1 for commits at a steady beat, over 0 for a random (Poisson) process, \
             to 1 for everything in bursts: (\u{3c3} \u{2212} \u{3bc}) / (\u{3c3} + \u{3bc}) of \
             the times between commits.",
        );
    }
    if let Some((days, from, to)) = a.longest_break {
        fact(
            ui,
            "Longest break",
            count(days, "day"),
            &format!("Between {} and {}", long_date(from), long_date(to)),
        );
    }
}

fn sizes(ui: &mut Ui, a: &Analysis, accent: &Accent) {
    if a.sizes.is_empty() {
        note(ui, "No commit in this period changed lines of yours.");
        return;
    }
    let total: u32 = a.sizes.iter().sum();
    let range = |i: usize| (1u64 << i, (1u64 << (i + 1)) - 1);
    Columns {
        name: "Commits by lines changed",
        height: 126.0,
        values: a.sizes.iter().map(|commits| vec![f64::from(*commits)]).collect(),
        colors: &[accent.full],
        labels: (0..a.sizes.len()).map(|i| (i, axis_count(range(i).0 as f64))).collect(),
        expected: None,
        format_axis: axis_count,
    }
    .show(ui, |i| {
        let lines = match range(i) {
            (1, _) => "1 line".to_string(),
            (from, to) => format!("{}\u{2013}{} lines", grouped(from), grouped(to)),
        };
        format!("{lines}: {} ({})", count(a.sizes[i], "commit"), percent(a.sizes[i], total))
    });
    note(
        ui,
        format!(
            "Median {}, 90% are under {}, 99% under {}. Each column doubles the one before.",
            count(a.size.median, "line"),
            grouped(u64::from(a.size.p90) + 1),
            grouped(u64::from(a.size.p99) + 1)
        ),
    );
}

fn languages(ui: &mut Ui, a: &Analysis, accent: &Accent) {
    let total: u64 = a.languages.iter().map(|(_, lines)| lines).sum();
    let Some((_, most)) = a.languages.first() else {
        note(ui, "No commit in this period changed lines of yours.");
        return;
    };
    for (name, lines) in a.languages.iter().take(MAX_BAR_ROWS) {
        let share = *lines as f64 / total as f64;
        let bar = *lines as f64 / *most as f64;
        let row = bar_row(ui, name, 90.0, bar, &percent_of(share), accent.full);
        if row.hovered() {
            tooltip(&row, format!("{name}: {} lines", grouped(*lines)));
        }
    }
    let rest = a.languages.len().saturating_sub(MAX_BAR_ROWS);
    if rest > 0 {
        note(ui, format!("and {rest} more"));
    }
}

fn kinds(ui: &mut Ui, a: &Analysis, accent: &Accent) {
    let typed: u32 = a.kinds.iter().map(|(_, commits)| commits).sum();
    let Some((_, most)) = a.kinds.first() else {
        note(ui, "None of your messages start with a type, such as \"fix:\".");
        return;
    };
    for (name, commits) in a.kinds.iter().take(MAX_BAR_ROWS) {
        let share = f64::from(*commits) / f64::from(*most);
        let row = bar_row(ui, name, 70.0, share, &grouped((*commits).into()), accent.full);
        if row.hovered() {
            tooltip(&row, format!("{} of commits with a type", percent(*commits, typed)));
        }
    }
    note(ui, format!("{} of your messages have a type.", percent(typed, a.messages)));
}

fn words(ui: &mut Ui, a: &Analysis, accent: &Accent) {
    let Some((_, most)) = a.opening_words.first() else {
        return;
    };
    for (word, commits) in a.opening_words.iter().take(MAX_BAR_ROWS) {
        let share = f64::from(*commits) / f64::from(*most);
        let row = bar_row(ui, word, 90.0, share, &grouped((*commits).into()), accent.full);
        if row.hovered() {
            tooltip(&row, format!("{} of messages", percent(*commits, a.messages)));
        }
    }
    note(
        ui,
        format!(
            "Half of your first lines are {} characters or shorter. {} go over 72.",
            a.median_subject,
            percent(a.long_subjects, a.messages)
        ),
    );
}

/// Returns the repo that was clicked, if any.
fn repos(ui: &mut Ui, a: &Analysis, accent: &Accent) -> Option<PathBuf> {
    let p = Palette::of(ui);
    let mut clicked = None;
    let wide = ui.available_width() > 500.0;
    let most = a.repos.first().map_or(1, |repo| repo.commits);
    for repo in a.repos.iter().take(MAX_REPO_ROWS) {
        let size = egui::vec2(ui.available_width(), ROW_HEIGHT + 3.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let name = repo_name(&repo.path);
        response.widget_info(|| {
            let name = format!("{name}, {}", count(repo.commits, "commit"));
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name)
        });
        if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(rect.expand2(egui::vec2(5.0, 0.0)), 5, p.control);
        }
        let right = |x: f32| egui::pos2(rect.right() - x, rect.center().y);
        clipped_text(ui, rect.left_center(), 150.0, &name, 12.0, p.text);
        let bar = Rect::from_min_max(
            egui::pos2(rect.left() + 160.0, rect.center().y - 4.0),
            egui::pos2(if wide { right(400.0).x } else { right(130.0).x }, rect.center().y + 4.0),
        );
        share_bar(ui, bar, f64::from(repo.commits) / f64::from(most), accent.full);
        let commits = if wide { 350.0 } else { 80.0 };
        text(ui, right(commits), Align2::RIGHT_CENTER, grouped(repo.commits.into()), 12.0, p.text);
        text(ui, right(0.0), Align2::RIGHT_CENTER, ago(repo.last, a.end), 11.0, p.secondary);
        if wide {
            let trend = Rect::from_min_max(
                egui::pos2(right(330.0).x, rect.top() + 3.0),
                egui::pos2(right(200.0).x, rect.bottom() - 3.0),
            );
            sparkline(ui, trend, &repo.trend, accent.half);
            let lines =
                format!("+{} \u{2212}{}", compact(repo.insertions), compact(repo.deletions));
            text(ui, right(85.0), Align2::RIGHT_CENTER, lines, 11.0, p.secondary);
        }
        if response.hovered() {
            tooltip(&response, format!(
                "{}\n{} ({}), +{} \u{2212}{} lines\nLast commit {}",
                repo.path.display(),
                count(repo.commits, "commit"),
                percent(repo.commits, a.commits),
                grouped(repo.insertions),
                grouped(repo.deletions),
                long_date(repo.last)
            ));
        }
        if response.clicked() {
            clicked = Some(repo.path.clone());
        }
    }
    let rest = a.repos.iter().skip(MAX_REPO_ROWS);
    let more = rest.clone().count() as u32;
    if more > 0 {
        let commits = rest.map(|repo| repo.commits).sum();
        note(ui, format!("and {} with {}", count(more, "more repo"), count(commits, "commit")));
    }
    clicked
}

fn rhythm(ui: &mut Ui, a: &Analysis, accent: &Accent) {
    let Some(rhythm) = &a.rhythm else {
        note(ui, format!("Needs at least {} days with 10 active ones.", 3 * RHYTHM_DAYS));
        return;
    };
    let days = ((a.end - a.start).num_days() + 1) as f64;
    Columns {
        name: "Autocorrelation of commits per day",
        height: 126.0,
        values: rhythm.iter().map(|similarity| vec![*similarity]).collect(),
        colors: &[accent.full],
        labels: [1, 7, 14, 21, 28].map(|lag| (lag - 1, format!("{lag}d"))).to_vec(),
        expected: None,
        format_axis: |value| format!("{value:.2}").replace('-', "\u{2212}"),
    }
    .show(ui, |i| format!("{}: {:.2}", count(i as u32 + 1, "day") + " apart", rhythm[i]));

    // White noise stays below this 95% of the time
    let noise = 1.96 / days.sqrt();
    let weekly = rhythm[6];
    let meaning = match weekly > noise && weekly > rhythm[5] && weekly > rhythm[7] {
        true => "The bump at 7 days is your weekly routine.",
        false => "No bump at 7 days, so weekdays don't rule you.",
    };
    note(ui, format!("{meaning} Autocorrelation; under {noise:.2} is noise."));
}

fn first_digits(ui: &mut Ui, a: &Analysis, accent: &Accent) {
    let total: u32 = a.first_digits.iter().sum();
    if total < 100 {
        note(ui, "Needs at least 100 commits that changed lines.");
        return;
    }
    let shares = a.first_digits.map(|commits| f64::from(commits) / f64::from(total));
    Columns {
        name: "First digits of lines changed, compared with Benford's law",
        height: 126.0,
        values: shares.iter().map(|share| vec![*share]).collect(),
        colors: &[accent.full],
        labels: (0..9).map(|i| (i, (i + 1).to_string())).collect(),
        expected: Some((1..=9).map(benford).collect()),
        format_axis: percent_of,
    }
    .show(ui, |i| {
        format!(
            "{}: {} of commits, {} expected",
            i + 1,
            percent_of(shares[i]),
            percent_of(benford(i + 1))
        )
    });
    let chi_squared = benford_chi_squared(&a.first_digits);
    let verdict = match chi_squared < BENFORD_LIMIT {
        true => "You fit",
        false => "You don't fit",
    };
    note(
        ui,
        format!(
            "The marks are what the law expects. {verdict}: \u{3c7}\u{b2} is {chi_squared:.1}, and the \
             limit is {BENFORD_LIMIT:.1}."
        ),
    );
}

fn theory(ui: &mut Ui, a: &Analysis) {
    fact(
        ui,
        "Eddington number",
        a.eddington.to_string(),
        &format!(
            "You had {0} days with at least {0} commits. For {1} you need {2} with {1} or more.",
            a.eddington,
            a.eddington + 1,
            count(a.eddington_needs, "more day"),
        ),
    );
    if let (Some(active), Some(idle)) = (a.after_active, a.after_idle) {
        let help = "A two-state Markov chain: how likely you are to commit on a day, given only \
                    whether you did the day before";
        fact(ui, "Chance of commits after an active day", percent_of(active), help);
        fact(ui, "Chance of commits after a day off", percent_of(idle), help);
    }
    if a.repos.len() > 1 {
        fact(
            ui,
            "Effective number of repos",
            format!("{:.1} of {}", a.effective_repos, a.repos.len()),
            "How many equally busy repos would be as spread out as yours: e to the power of the \
             Shannon entropy",
        );
    }
    if a.insertions > 0 {
        let churn = a.deletions as f64 / a.insertions as f64;
        fact(ui, "Lines deleted per line added", format!("{churn:.2}"), "");
    }
    if let Some(milestone) = &a.milestone {
        let commits = grouped(milestone.commits.into());
        fact(
            ui,
            &format!("Commit {commits}"),
            format!("around {}", long_date(milestone.date)),
            "The next round number of all your commits, at the pace of this period",
        );
    }
    let pages = a.insertions.div_ceil(55);
    let height = pages as f64 * 0.01;
    fact(
        ui,
        "Your added lines on paper",
        match height {
            h if h < 1.0 => count(pages as u32, "page"),
            h if h < 100.0 => format!("{h:.0} cm tall"),
            h => format!("{:.1} m tall", h / 100.0),
        },
        &format!("{} single-sided pages of 55 lines, 0.1 mm each", grouped(pages)),
    );
}

fn records(ui: &mut Ui, a: &Analysis) {
    let describe = |notable: &Notable| {
        format!(
            "{}\n{} in {}, {}",
            notable.commit.subject,
            &notable.commit.id.to_string()[..7],
            repo_name(&notable.repo),
            notable.commit.local_time.format("%b %-d, %Y, %-I:%M %p")
        )
    };
    if let Some((date, commits)) = a.busiest_day {
        fact(ui, "Busiest day", format!("{commits} on {}", short_date(date)), &long_date(date));
    }
    if let Some((days, from, to)) = a.longest_streak {
        fact(ui, "Longest streak", count(days, "day"), &date_range(from, to));
    }
    if let Some(biggest) = &a.biggest {
        let lines = count(biggest.commit.lines(), "line");
        fact(ui, "Biggest commit", lines, &describe(biggest));
    }
    if let Some((repos, date)) = a.most_repos_in_a_day.filter(|(repos, _)| *repos > 1) {
        fact(ui, "Most repos in a day", format!("{repos} on {}", short_date(date)), &long_date(date));
    }
    if let Some(latest) = &a.latest_at_night {
        let time = latest.commit.local_time.format("%-I:%M %p").to_string();
        fact(ui, "Latest night", time, &describe(latest));
    }
    if let Some((commit, zeros)) = &a.luckiest_hash {
        fact(
            ui,
            "Luckiest hash",
            commit.commit.id.to_string()[..8].to_string(),
            &format!(
                "{}\nStarting with {} is a 1 in {} chance.",
                describe(commit),
                count(*zeros, "zero"),
                grouped(16u64.saturating_pow(*zeros))
            ),
        );
    }
    if let Some((commit, word)) = &a.hash_word {
        let hash = commit.commit.id.to_string();
        fact(ui, "Word hidden in a hash", *word, &format!("{}\n{hash}", describe(commit)));
    }
}

fn repo_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// "1 commit" or "1,234 commits".
fn count(count: u32, thing: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{} {thing}{plural}", grouped(count.into()))
}

/// With a comma for every thousand.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut grouped = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

fn compact(number: u64) -> String {
    compact_number(u32::try_from(number).unwrap_or(u32::MAX))
}

fn axis_count(value: f64) -> String {
    // A round number, so 1k rather than 1.0k
    compact(value as u64).replace(".0", "")
}

fn percent(part: u32, whole: u32) -> String {
    percent_of(f64::from(part) / f64::from(whole.max(1)))
}

fn percent_of(share: f64) -> String {
    match share * 100.0 {
        percent if 0.0 < percent && percent < 1.0 => "<1%".to_string(),
        percent => format!("{percent:.0}%"),
    }
}

fn clock(hour: usize) -> String {
    let half = if hour < 12 { "AM" } else { "PM" };
    format!("{} {half}", (hour + 11) % 12 + 1)
}

fn duration(seconds: i64) -> String {
    match seconds {
        ..=59 => format!("{seconds} s"),
        60..=3_599 => format!("{} min", seconds / 60),
        3_600..=35_999 => format!("{} h {} min", seconds / 3_600, seconds % 3_600 / 60),
        _ => format!("{} h", grouped(seconds as u64 / 3_600)),
    }
}

fn short_date(date: NaiveDate) -> String {
    date.format("%b %-d, %Y").to_string()
}

fn long_date(date: NaiveDate) -> String {
    date.format("%a, %b %-d, %Y").to_string()
}

fn date_range(from: NaiveDate, to: NaiveDate) -> String {
    format!("{} \u{2013} {}", short_date(from), short_date(to))
}

fn ago(date: NaiveDate, today: NaiveDate) -> String {
    match (today - date).num_days() {
        0 => "today".to_string(),
        1 => "yesterday".to_string(),
        days @ 2..=59 => format!("{days} days ago"),
        days @ 60..=729 => format!("{} months ago", days / 30),
        days => format!("{} years ago", days / 365),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_for_people() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(1_234_567), "1,234,567");
        assert_eq!(count(1, "commit"), "1 commit");
        assert_eq!(percent(1, 1_000), "<1%");
        assert_eq!(percent(0, 0), "0%");
        assert_eq!([clock(0), clock(11), clock(12), clock(23)], ["12 AM", "11 AM", "12 PM", "11 PM"]);
        assert_eq!(duration(59), "59 s");
        assert_eq!(duration(3_660), "1 h 1 min");
    }
}
