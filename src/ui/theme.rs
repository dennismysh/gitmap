//! Colors, fonts and controls that follow macOS, in light and dark mode.

use eframe::egui;
use egui::{Color32, CornerRadius, CursorIcon, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui};

/// Matches the corners of macOS menu bar windows
pub const WINDOW_RADIUS: u8 = 12;
const CARD_RADIUS: u8 = 8;
const CONTROL_RADIUS: u8 = 6;
const CONTROL_HEIGHT: f32 = 22.0;

/// The colors macOS uses for each purpose. Fills are see-through so they work
/// on top of the blurred desktop as well as on a plain window.
pub struct Palette {
    /// Behind everything, where the window can't be translucent
    pub window: Color32,
    /// Over the blurred desktop, where the window is translucent
    pub tint: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub tertiary: Color32,
    pub card: Color32,
    pub separator: Color32,
    pub control: Color32,
    pub control_hovered: Color32,
    pub control_pressed: Color32,
    /// The chosen part of a segmented control
    pub segment: Color32,
    pub menu: Color32,
    pub field: Color32,
    pub blue: Color32,
    pub green: Color32,
    pub red: Color32,
    pub orange: Color32,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        let white = Color32::from_white_alpha;
        let black = Color32::from_black_alpha;
        let rgb = Color32::from_rgb;
        if dark {
            Self {
                window: rgb(10, 16, 32),
                // The blur alone is a pale gray
                tint: Color32::from_rgba_unmultiplied(7, 13, 29, 225),
                text: white(222),
                secondary: white(150),
                tertiary: white(90),
                card: white(12),
                separator: white(24),
                control: white(26),
                control_hovered: white(38),
                control_pressed: white(52),
                segment: white(60),
                menu: rgb(25, 31, 47),
                field: black(60),
                blue: rgb(10, 132, 255),
                green: rgb(48, 209, 88),
                red: rgb(255, 105, 97),
                orange: rgb(255, 159, 10),
            }
        } else {
            Self {
                window: rgb(242, 242, 244),
                tint: Color32::TRANSPARENT,
                text: black(217),
                secondary: black(150),
                tertiary: black(90),
                card: black(9),
                separator: black(24),
                control: black(18),
                control_hovered: black(28),
                control_pressed: black(42),
                segment: rgb(255, 255, 255),
                menu: rgb(250, 250, 251),
                field: white(190),
                blue: rgb(0, 122, 255),
                green: rgb(20, 122, 48),
                red: rgb(196, 30, 22),
                orange: rgb(158, 84, 0),
            }
        }
    }

    pub fn of(ui: &Ui) -> Self {
        Self::new(ui.visuals().dark_mode)
    }
}

/// Style everything drawn from now on. The light or dark version is picked by
/// egui, which follows the system.
pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        ctx.style_mut_of(theme, |style| set_style(style, theme == egui::Theme::Dark));
    }
}

fn set_style(style: &mut egui::Style, dark: bool) {
    let p = Palette::new(dark);
    style.spacing.button_padding = egui::vec2(10.0, 3.0);
    style.spacing.interact_size.y = CONTROL_HEIGHT;
    style.interaction.selectable_labels = false;
    for (text_style, size) in [
        (egui::TextStyle::Body, 13.0),
        (egui::TextStyle::Button, 12.0),
        (egui::TextStyle::Small, 11.0),
        (egui::TextStyle::Heading, 15.0),
    ] {
        style.text_styles.insert(text_style, FontId::proportional(size));
    }

    let visuals = &mut style.visuals;
    visuals.override_text_color = Some(p.text);
    visuals.panel_fill = p.window;
    visuals.window_fill = p.menu;
    visuals.window_stroke = Stroke::new(1.0_f32, p.separator);
    visuals.menu_corner_radius = CornerRadius::same(CARD_RADIUS);
    visuals.window_corner_radius = CornerRadius::same(CARD_RADIUS);
    visuals.popup_shadow = egui::Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(70),
    };
    visuals.extreme_bg_color = p.field;
    visuals.selection.bg_fill = p.blue.gamma_multiply(0.45);
    visuals.selection.stroke = Stroke::new(2.0_f32, p.blue);
    let widgets = &mut visuals.widgets;
    for (widget, fill) in [
        (&mut widgets.inactive, p.control),
        (&mut widgets.hovered, p.control_hovered),
        (&mut widgets.active, p.control_pressed),
        (&mut widgets.open, p.control_pressed),
    ] {
        widget.corner_radius = CornerRadius::same(CONTROL_RADIUS);
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::NONE;
        widget.fg_stroke = Stroke::new(1.0_f32, p.text);
        widget.expansion = 0.0;
    }
    widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.card);
    widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.separator);
}

/// egui's fonts, with the system ones in front where there are any. The rest
/// still supply symbols that the system fonts lack.
fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    for (family, path) in [
        (egui::FontFamily::Proportional, "/System/Library/Fonts/SFNS.ttf"),
        (egui::FontFamily::Monospace, "/System/Library/Fonts/SFNSMono.ttf"),
    ] {
        if let Some(data) = std::fs::read(path).ok().filter(|data| is_usable_font(data)) {
            fonts.font_data.insert(path.to_string(), egui::FontData::from_owned(data).into());
            fonts.families.entry(family).or_default().insert(0, path.to_string());
        }
    }
    fonts
}

/// egui panics on a font it can't read, and draws nothing for letters stored
/// in a format it doesn't know, so a future macOS could break the app.
fn is_usable_font(data: &[u8]) -> bool {
    use ab_glyph::Font;
    ab_glyph::FontRef::try_from_slice(data)
        .is_ok_and(|font| "aZ0".chars().all(|c| font.outline(font.glyph_id(c)).is_some()))
}

#[derive(Clone, Copy)]
pub enum Direction {
    Left,
    Right,
}

fn paint_chevron(ui: &Ui, center: egui::Pos2, direction: Direction, color: Color32) {
    let x = match direction {
        Direction::Left => 2.0,
        Direction::Right => -2.0,
    };
    let points = [egui::vec2(x, -4.0), egui::vec2(-x, 0.0), egui::vec2(x, 4.0)];
    ui.painter().line(points.map(|v| center + v).to_vec(), Stroke::new(1.5_f32, color));
}

/// Paint a ring around a control that has keyboard focus.
fn paint_focus(ui: &Ui, rect: Rect, radius: u8, response: &Response) {
    if response.has_focus() {
        let stroke = Stroke::new(2.0_f32, Palette::of(ui).blue);
        ui.painter().rect_stroke(rect.expand(1.0), radius + 1, stroke, StrokeKind::Outside);
    }
}

/// A round button without a border until it is pointed at.
pub fn chevron_button(ui: &mut Ui, direction: Direction, name: &str) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::splat(CONTROL_HEIGHT), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name)
    });
    let p = Palette::of(ui);
    let radius = (CONTROL_HEIGHT / 2.0) as u8;
    if response.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, radius, p.control_pressed);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, radius, p.control);
    }
    paint_chevron(ui, rect.center(), direction, p.secondary);
    paint_focus(ui, rect, radius, &response);
    response
}

/// A button that leads back to the previous page.
pub fn back_button(ui: &mut Ui) -> Response {
    // Leaves room for the chevron
    let text = "Back";
    let p = Palette::of(ui);
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(13.0), p.text);
    let size = egui::vec2(galley.size().x + 26.0, CONTROL_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), text)
    });
    let fill = ui.style().interact(&response).weak_bg_fill;
    ui.painter().rect_filled(rect, CONTROL_RADIUS, fill);
    paint_chevron(ui, rect.left_center() + egui::vec2(10.0, 0.0), Direction::Left, p.text);
    let pos = rect.left_center() + egui::vec2(18.0, -galley.size().y / 2.0);
    ui.painter().galley(pos, galley, p.text);
    paint_focus(ui, rect, CONTROL_RADIUS, &response);
    response
}

/// Choices side by side, with a raised one that is chosen. Each has a short
/// text and a longer name.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, choices: &[(T, &str, &str)]) {
    let p = Palette::of(ui);
    let padding = egui::vec2(9.0, 0.0);
    let galleys: Vec<_> = choices
        .iter()
        .map(|(_, text, _)| {
            ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(12.0), p.text)
        })
        .collect();
    let width = galleys.iter().map(|galley| galley.size().x + 2.0 * padding.x).sum();
    let (track, group) =
        ui.allocate_exact_size(egui::vec2(width, CONTROL_HEIGHT), Sense::hover());
    ui.painter().rect_filled(track, CONTROL_RADIUS, p.control);

    let mut left = track.left();
    for (&(choice, _, name), galley) in choices.iter().zip(galleys) {
        let size = egui::vec2(galley.size().x + 2.0 * padding.x, CONTROL_HEIGHT);
        let rect = Rect::from_min_size(egui::pos2(left, track.top()), size);
        left = rect.right();
        let response = ui.interact(rect, group.id.with(name), Sense::click());
        if response.clicked() {
            *value = choice;
        }
        let selected = *value == choice;
        response.widget_info(|| {
            let kind = egui::WidgetType::RadioButton;
            egui::WidgetInfo::selected(kind, ui.is_enabled(), selected, name)
        });
        if selected {
            let segment = rect.shrink(2.0);
            if !ui.visuals().dark_mode {
                let shadow = egui::Shadow {
                    offset: [0, 1],
                    blur: 2,
                    spread: 0,
                    color: Color32::from_black_alpha(40),
                };
                ui.painter().add(shadow.as_shape(segment, CONTROL_RADIUS - 1));
            }
            ui.painter().rect_filled(segment, CONTROL_RADIUS - 1, p.segment);
        }
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, p.text);
        paint_focus(ui, rect, CONTROL_RADIUS, &response);
    }
}

/// The two small arrows on a pop-up button.
fn paint_popup_arrows(ui: &Ui, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.3_f32, color);
    for y in [-1.0, 1.0] {
        let points = [egui::vec2(-2.5, 2.0 * y), egui::vec2(0.0, 4.5 * y), egui::vec2(2.5, 2.0 * y)];
        ui.painter().line(points.map(|v| rect.center() + v).to_vec(), stroke);
    }
}

/// A button showing the current choice that opens a menu of all of them.
/// Returns the choice made in the menu, even if it is the current one.
pub fn popup_button<T: PartialEq + Copy>(
    ui: &mut Ui,
    id: &str,
    current: T,
    choices: impl Iterator<Item = (T, &'static str)> + Clone,
) -> Option<T> {
    let text = choices.clone().find(|(choice, _)| *choice == current).map_or("", |(_, text)| text);
    let mut chosen = None;
    egui::ComboBox::from_id_salt(id)
        .selected_text(egui::RichText::new(text).size(12.0))
        .width(84.0)
        .icon(|ui, rect, _, _| paint_popup_arrows(ui, rect, Palette::of(ui).secondary))
        .show_ui(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (choice, text) in choices {
                if menu_item(ui, text, choice == current).clicked() {
                    chosen = Some(choice);
                    ui.close();
                }
            }
        });
    chosen
}

/// A menu row, with a checkmark if chosen, that turns blue when pointed at.
fn menu_item(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let size = egui::vec2(ui.available_width().max(100.0), CONTROL_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        let kind = egui::WidgetType::SelectableLabel;
        egui::WidgetInfo::selected(kind, ui.is_enabled(), selected, text)
    });
    let p = Palette::of(ui);
    let mut color = p.text;
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, CONTROL_RADIUS - 1, p.blue);
        color = Color32::WHITE;
    }
    if selected {
        let center = rect.left_center() + egui::vec2(11.0, 0.0);
        let points = [egui::vec2(-3.5, 0.5), egui::vec2(-1.0, 3.0), egui::vec2(3.5, -3.5)];
        let stroke = Stroke::new(1.5_f32, color);
        ui.painter().line(points.map(|v| center + v).to_vec(), stroke);
    }
    ui.painter().text(
        rect.left_center() + egui::vec2(21.0, 0.0),
        egui::Align2::LEFT_CENTER,
        text,
        FontId::proportional(12.0),
        color,
    );
    response
}

/// A row with a name on the left and a switch on the right.
/// Clicking anywhere on it flips the switch.
pub fn switch_row(ui: &mut Ui, on: &mut bool, text: &str) -> Response {
    let size = egui::vec2(ui.available_width(), CONTROL_HEIGHT);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *on, text)
    });

    let p = Palette::of(ui);
    let track = Rect::from_center_size(
        rect.right_center() - egui::vec2(15.0, 0.0),
        egui::vec2(30.0, 18.0),
    );
    let amount = ui.ctx().animate_bool_responsive(response.id, *on);
    let painter = ui.painter();
    painter.text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        text,
        FontId::proportional(13.0),
        p.text,
    );
    painter.rect_filled(track, 9, p.control_pressed.lerp_to_gamma(p.blue, amount));
    let knob = egui::lerp(track.left() + 9.0..=track.right() - 9.0, amount);
    painter.circle_filled(egui::pos2(knob, track.center().y), 7.5, Color32::WHITE);
    paint_focus(ui, track, 9, &response);
    response
}

/// A row that opens another page, with a detail such as a count on the right.
pub fn page_row(ui: &mut Ui, text: &str, detail: &str, detail_color: Color32) -> Response {
    let size = egui::vec2(ui.available_width(), CONTROL_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        let name = format!("{text}, {detail}");
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name)
    });
    let p = Palette::of(ui);
    if response.hovered() {
        ui.painter().rect_filled(rect.expand2(egui::vec2(5.0, 0.0)), CONTROL_RADIUS, p.card);
    }
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        text,
        FontId::proportional(13.0),
        p.text,
    );
    ui.painter().text(
        rect.right_center() - egui::vec2(14.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        detail,
        FontId::proportional(12.0),
        detail_color,
    );
    let chevron = rect.right_center() - egui::vec2(4.0, 0.0);
    paint_chevron(ui, chevron, Direction::Right, p.tertiary);
    paint_focus(ui, rect, CONTROL_RADIUS, &response);
    response
}

/// A small round button at the end of a list row.
pub fn round_button(ui: &mut Ui, text: &str) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::Vec2::ZERO;
        ui.spacing_mut().interact_size.y = 0.0;
        let text = egui::RichText::new(text).size(13.0);
        ui.add(egui::Button::new(text).corner_radius(9).min_size(egui::Vec2::splat(18.0)))
    })
    .inner
}

/// A color to pick. Returns whether it was picked.
pub fn swatch(
    ui: &mut Ui,
    rgb: [u8; 3],
    selected: bool,
    hint: &str,
    accessible_name: &str,
) -> bool {
    let [r, g, b] = rgb;
    let color = Color32::from_rgb(r, g, b);
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(22.0), Sense::click());
    response.widget_info(|| {
        let kind = egui::WidgetType::RadioButton;
        egui::WidgetInfo::selected(kind, ui.is_enabled(), selected, accessible_name)
    });
    let painter = ui.painter();
    let edge = Stroke::new(1.0_f32, Palette::of(ui).separator);
    painter.circle(rect.center(), 8.0, color, edge);
    if selected {
        painter.circle_stroke(rect.center(), 10.5, Stroke::new(2.0_f32, color));
    }
    paint_focus(ui, rect, 11, &response);
    response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(hint).clicked()
}

/// A rounded box that groups related rows, as in System Settings.
pub fn card<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(Palette::of(ui).card)
        .corner_radius(CARD_RADIUS)
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui)
        })
        .inner
}

/// A hairline between two rows of a card.
pub fn row_separator(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0, Palette::of(ui).separator);
}
