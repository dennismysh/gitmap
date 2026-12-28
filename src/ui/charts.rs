//! The charts on the stats page.

use eframe::egui;
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, Ui};

use crate::ui::theme::Palette;

const LABEL_SIZE: f32 = 10.0;
const MAX_COLUMN_WIDTH: f32 = 24.0;
/// Space left of a column chart for the numbers on its axis
const AXIS_WIDTH: f32 = 30.0;
const AXIS_HEIGHT: f32 = 15.0;
pub const ROW_HEIGHT: f32 = 19.0;

/// Shown right away, unlike egui's own tooltips, and next to the pointer.
pub fn tooltip(response: &Response, text: impl Into<String>) {
    let mut tooltip = egui::Tooltip::for_widget(response).at_pointer();
    tooltip.popup = tooltip.popup.open(response.contains_pointer());
    tooltip.show(|ui| {
        ui.set_max_width(320.0);
        ui.label(egui::RichText::new(text).size(11.0));
    });
}

fn describe(response: &Response, name: &str) {
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, name));
}

pub fn text(ui: &Ui, pos: Pos2, align: Align2, text: impl ToString, size: f32, color: Color32) -> Rect {
    ui.painter().text(pos, align, text, FontId::proportional(size), color)
}

/// Text on one line that ends in "…" if it is wider than `width`.
pub fn clipped_text(ui: &Ui, left_center: Pos2, width: f32, text: &str, size: f32, color: Color32) {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::proportional(size), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let galley = ui.fonts(|fonts| fonts.layout_job(job));
    ui.painter().galley(left_center - egui::vec2(0.0, galley.size().y / 2.0), galley, color);
}

/// The lowest even digit times a power of ten that is at least `max`, so that
/// half of it is a whole number too.
fn axis_top(max: f64) -> f64 {
    let mut unit = 1.0;
    loop {
        for step in [2.0, 4.0, 6.0, 8.0, 10.0] {
            if step * unit >= max {
                return step * unit;
            }
        }
        unit *= 10.0;
    }
}

pub struct Columns<'a> {
    /// What the chart shows, for screen readers
    pub name: &'a str,
    pub height: f32,
    /// Each column's parts, from the bottom up. A lone part can be negative.
    pub values: Vec<Vec<f64>>,
    /// The color of each part
    pub colors: &'a [Color32],
    /// Text under some of the columns
    pub labels: Vec<(usize, String)>,
    /// Marks to compare each column with
    pub expected: Option<Vec<f64>>,
    pub format_axis: fn(f64) -> String,
}

impl Columns<'_> {
    pub fn show(&self, ui: &mut Ui, describe_column: impl Fn(usize) -> String) {
        let p = Palette::of(ui);
        let size = egui::vec2(ui.available_width(), self.height);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        describe(&response, self.name);
        if self.values.is_empty() || !ui.is_rect_visible(rect) {
            return;
        }

        let totals = self.values.iter().map(|parts| parts.iter().sum::<f64>());
        let expected = self.expected.iter().flatten().copied();
        let max = totals.clone().chain(expected).fold(0.0, f64::max);
        let min = totals.fold(0.0, f64::min);
        // Numbers below 1, such as shares, have no whole halves to keep
        let scale = |value: f64| if max > 1.0 { axis_top(value) } else { axis_top(value * 100.0) / 100.0 };
        let top = scale(max.max(-min));
        let bottom = if min < 0.0 { -top } else { 0.0 };

        let plot = Rect::from_min_max(
            rect.min + egui::vec2(AXIS_WIDTH, 5.0),
            rect.max - egui::vec2(0.0, AXIS_HEIGHT),
        );
        let y = |value: f64| egui::remap(value as f32, bottom as f32..=top as f32, plot.bottom()..=plot.top());

        for value in [bottom, (bottom + top) / 2.0, top] {
            let line_y = ui.painter().round_to_pixel_center(y(value));
            let color = if value == 0.0 { p.tertiary } else { p.separator };
            ui.painter().hline(plot.x_range(), line_y, Stroke::new(1.0_f32, color));
            let label = (self.format_axis)(value);
            let pos = egui::pos2(plot.left() - 6.0, line_y);
            text(ui, pos, Align2::RIGHT_CENTER, label, LABEL_SIZE, p.secondary);
        }

        let slot = plot.width() / self.values.len() as f32;
        let gap = if slot > 6.0 { 2.0 } else { 0.5 };
        let width = (slot - gap).clamp(1.0, MAX_COLUMN_WIDTH);
        let center = |i: usize| plot.left() + (i as f32 + 0.5) * slot;

        let hovered = response
            .hover_pos()
            .filter(|pos| pos.x >= plot.left())
            .map(|pos| (((pos.x - plot.left()) / slot) as usize).min(self.values.len() - 1));
        if let Some(i) = hovered {
            let band = Rect::from_center_size(
                egui::pos2(center(i), plot.center().y),
                egui::vec2(slot.max(4.0), plot.height()),
            );
            ui.painter().rect_filled(band, 3, p.control);
        }

        for (i, parts) in self.values.iter().enumerate() {
            let mut base = 0.0;
            let last = parts.iter().rposition(|part| *part != 0.0);
            for (part, (&value, &color)) in parts.iter().zip(self.colors).enumerate() {
                if value == 0.0 {
                    continue;
                }
                let mut bar = Rect::from_two_pos(
                    egui::pos2(center(i) - width / 2.0, y(base)),
                    egui::pos2(center(i) + width / 2.0, y(base + value)),
                );
                base += value;
                let mut corners = CornerRadius::ZERO;
                if last == Some(part) {
                    let radius = (width / 2.0).min(4.0).min(bar.height()) as u8;
                    corners = match value > 0.0 {
                        true => CornerRadius { nw: radius, ne: radius, sw: 0, se: 0 },
                        false => CornerRadius { nw: 0, ne: 0, sw: radius, se: radius },
                    };
                } else if bar.height() > 3.0 {
                    // Separates it from the part above
                    bar.min.y += 1.0;
                }
                ui.painter().rect_filled(bar, corners, color);
            }
            if let Some(expected) = self.expected.as_ref().and_then(|expected| expected.get(i)) {
                let half = (width / 2.0 + 3.0).min(slot / 2.0);
                let range = center(i) - half..=center(i) + half;
                ui.painter().hline(range, y(*expected), Stroke::new(2.0_f32, p.text));
            }
        }

        let mut free_from = rect.left();
        for (i, label) in &self.labels {
            let galley = ui.painter().layout_no_wrap(
                label.clone(),
                FontId::proportional(LABEL_SIZE),
                p.secondary,
            );
            let half = galley.size().x / 2.0;
            let x = center(*i).clamp(rect.left() + half, (rect.right() - half).max(rect.left() + half));
            if x - half < free_from {
                continue;
            }
            free_from = x + half + 6.0;
            ui.painter().galley(egui::pos2(x - half, plot.bottom() + 3.0), galley, p.secondary);
        }
        if let Some(i) = hovered {
            tooltip(&response, describe_column(i));
        }
    }
}

/// A row with a name, a bar and a number. `width` is that of the name.
pub fn bar_row(ui: &mut Ui, name: &str, width: f32, share: f64, value: &str, color: Color32) -> Response {
    let p = Palette::of(ui);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_HEIGHT), Sense::hover());
    describe(&response, &format!("{name}, {value}"));
    clipped_text(ui, rect.left_center(), width - 8.0, name, 12.0, p.text);
    let value_width = 50.0;
    let track = Rect::from_min_max(
        egui::pos2(rect.left() + width, rect.center().y - 4.0),
        egui::pos2(rect.right() - value_width, rect.center().y + 4.0),
    );
    share_bar(ui, track, share, color);
    text(ui, rect.right_center(), Align2::RIGHT_CENTER, value, 11.0, p.secondary);
    response
}

/// A bar that starts square at the left of `track`.
pub fn share_bar(ui: &Ui, track: Rect, share: f64, color: Color32) {
    if share > 0.0 {
        let mut bar = track;
        bar.set_width((track.width() * share as f32).max(2.0));
        ui.painter().rect_filled(bar, CornerRadius { nw: 0, sw: 0, ne: 4, se: 4 }, color);
    }
}

/// One whole split into parts, with 2 points between them.
pub fn split_bar(ui: &mut Ui, name: &str, parts: &[(f64, Color32)]) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 8.0), Sense::hover());
    describe(&response, name);
    let parts: Vec<_> = parts.iter().filter(|(value, _)| *value > 0.0).collect();
    let total: f64 = parts.iter().map(|(value, _)| value).sum();
    let room = rect.width() - 2.0 * parts.len().saturating_sub(1) as f32;
    let mut left = rect.left();
    for (value, color) in parts {
        let width = room * (value / total) as f32;
        let part = Rect::from_min_size(egui::pos2(left, rect.top()), egui::vec2(width, 8.0));
        ui.painter().rect_filled(part, 4, *color);
        left += width + 2.0;
    }
    response
}

/// Names what a color means.
pub fn legend_entry(ui: &mut Ui, color: Color32, name: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let (dot, _) = ui.allocate_exact_size(egui::Vec2::splat(9.0), Sense::hover());
        ui.painter().rect_filled(dot, 3, color);
        ui.label(egui::RichText::new(name).size(11.0).color(Palette::of(ui).secondary));
    });
}

/// Tiny columns without an axis.
pub fn sparkline(ui: &Ui, rect: Rect, values: &[u32], color: Color32) {
    let max = values.iter().copied().max().unwrap_or(0).max(1) as f32;
    let slot = rect.width() / values.len().max(1) as f32;
    for (i, value) in values.iter().enumerate().filter(|(_, value)| **value > 0) {
        let height = (rect.height() * *value as f32 / max).max(1.5);
        let left = rect.left() + i as f32 * slot;
        let bar = Rect::from_min_max(
            egui::pos2(left, rect.bottom() - height),
            egui::pos2(left + (slot - 1.0).clamp(1.0, 6.0), rect.bottom()),
        );
        ui.painter().rect_filled(bar, 0, color);
    }
}

#[cfg(test)]
mod tests {
    use super::axis_top;

    #[test]
    fn axis_ends_on_a_number_that_halves_well() {
        for (max, top) in [(0.0, 2.0), (1.0, 2.0), (3.0, 4.0), (5.0, 6.0), (11.0, 20.0), (430.0, 600.0)] {
            assert_eq!(axis_top(max), top);
        }
    }
}
