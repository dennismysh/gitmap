use chrono::Datelike;
use eframe::egui;
use notify::Watcher;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

use crate::config::{Config, DataMode, TimeRange, ViewMode};
use crate::heatmap::{
    color_for_level, compact_number, grid_dates, grid_dates_ending, grid_dates_range,
    level_by_rank, level_for_value,
};
use crate::scanner::DayStats;
use crate::store::CommitStore;
use crate::ui::settings::{self, SettingsState};
use crate::ui::stats::{self, StatsState};
use crate::ui::theme::{self, Direction, Palette};
use crate::scan_worker::{ScanMessage, ScanWorker};
use crate::discovery_watcher::DiscoveryWatcher;
use crate::watcher::RepoWatcher;

/// The popover, as `main` opens it
pub const WINDOW_SIZE: egui::Vec2 = egui::vec2(420.0, 340.0);
/// The stats page has far more to show
const STATS_SIZE: egui::Vec2 = egui::vec2(780.0, 660.0);

/// How long macOS can take to redraw the window after its size changed
const FRAMES_TO_SETTLE: u8 = 8;

const CELL_SIZE: f32 = 14.0;
const CELL_SPACING: f32 = 3.0;
const LABEL_WIDTH: f32 = 30.0;
const MONTH_LABEL_HEIGHT: f32 = 14.0;
const MONTH_LABEL_WIDTH: f32 = 24.0;
/// Views whose cells would be narrower than this scroll instead of shrinking
const MIN_CELL_WIDTH: f32 = 10.0;
/// The grid is this tall in every view, so nothing below it moves
const GRID_HEIGHT: f32 = MONTH_LABEL_HEIGHT + 7.0 * (CELL_SIZE + CELL_SPACING);
const CELL_RADIUS: u8 = 4;

/// What is written in each cell.
#[derive(Clone, Copy, PartialEq)]
enum CellText {
    /// Date, commits and lines
    Full,
    /// Date, and commits or lines
    Short,
    /// Day of the month, and a shortened number
    Compact,
    None,
}

/// Sizes that depend on the view and the space available.
struct GridLayout {
    cell: egui::Vec2,
    /// Space above the cells for month names, if any
    top: f32,
    text: CellText,
}

impl GridLayout {
    fn column_x(&self, column: usize) -> f32 {
        column as f32 * (self.cell.x + CELL_SPACING)
    }

    fn row_y(&self, row: usize) -> f32 {
        self.top + row as f32 * (self.cell.y + CELL_SPACING)
    }
}

#[derive(Debug)]
pub enum TrayMessage {
    ToggleWindow { icon_rect: tray_icon::Rect },
    Quit,
    UpdateIcon,
}

/// The settings that watchers and scans were last brought in line with.
struct AppliedSettings {
    tracked_repos: Vec<PathBuf>,
    auto_discover_roots: Vec<PathBuf>,
    count_all_branches: bool,
}

pub struct GitMapApp {
    tray_rx: mpsc::Receiver<TrayMessage>,
    visible: bool,
    pub config: Config,
    pub store: CommitStore,
    scan_worker: ScanWorker,
    /// A full rescan is running
    scanning: bool,
    /// Stats changed since history.json was last saved
    history_changed: bool,
    hovered_info: Option<String>,
    /// Shown until dismissed, if settings could not be loaded or applied
    pub config_warning: Option<String>,
    /// Why the last attempt to save the config failed
    save_error: Option<String>,
    /// The view last drawn, to scroll to today when it changes. None when the
    /// popover has just been opened.
    drawn_view: Option<(ViewMode, i32, TimeRange)>,
    pub show_settings: bool,
    pub settings_state: SettingsState,
    pub show_stats: bool,
    pub stats_state: StatsState,
    applied: AppliedSettings,
    watcher: Option<RepoWatcher>,
    last_icon_rect: Option<tray_icon::Rect>,
    focus_lost_at: Option<std::time::Instant>,
    file_picker_active: Arc<AtomicBool>,
    binary_path: Option<std::path::PathBuf>,
    binary_watcher_rx: Option<mpsc::Receiver<notify::Result<notify::Event>>>,
    _binary_watcher: Option<notify::RecommendedWatcher>,
    binary_changed_at: Option<std::time::Instant>,
    update_rx: Option<mpsc::Receiver<crate::updater::UpdateInfo>>,
    available_update: Option<crate::updater::UpdateInfo>,
    update_in_progress: bool,
    /// The update being installed, and where its result will arrive
    install: Option<(crate::updater::UpdateInfo, mpsc::Receiver<Result<(), String>>)>,
    /// Why the last install failed
    update_failed: Option<String>,
    last_update_check: std::time::Instant,
    discovery_watcher: Option<DiscoveryWatcher>,
    tray_icon: Option<tray_icon::TrayIcon>,
    /// The system draws the background of the window
    pub window_is_translucent: bool,
    /// The window's size and scale when last drawn, and whether it was open
    drawn_window: Option<(egui::Vec2, f32, bool)>,
    /// In how many more frames to refresh the surface
    surface_refreshes: u8,
    /// In how many frames to move the closed window off-screen, if not at once
    move_away_in: Option<u8>,
    /// Fonts and colors have been set
    styled: bool,
}

impl GitMapApp {
    pub fn new(tray_rx: mpsc::Receiver<TrayMessage>, config: Config, store: CommitStore) -> Self {
        let mut watcher = RepoWatcher::new().ok();
        if let Some(ref mut w) = watcher {
            for repo in &config.tracked_repos {
                let _ = w.watch_repo(repo);
            }
        }

        // Start watching discover roots
        let mut discovery_watcher = DiscoveryWatcher::new().ok();
        if let Some(ref mut dw) = discovery_watcher {
            for root in &config.auto_discover_roots {
                let _ = dw.watch_root(root);
            }
        }

        let settings_state = SettingsState::new(&config);
        let file_picker_active = Arc::clone(&settings_state.file_picker_active);

        // Watch own binary for updates
        let (binary_path, binary_watcher_rx, binary_watcher) = {
            if let Ok(exe) = std::env::current_exe() {
                let exe = exe.canonicalize().unwrap_or(exe);
                let (tx, rx) = mpsc::channel();
                let mut watcher = notify::recommended_watcher(tx).ok();
                if let Some(ref mut w) = watcher {
                    if let Some(parent) = exe.parent() {
                        let _ = w.watch(parent, notify::RecursiveMode::NonRecursive);
                    }
                }
                (Some(exe), Some(rx), watcher)
            } else {
                (None, None, None)
            }
        };

        // Check for updates in background
        let (update_tx, update_rx) = mpsc::channel();
        std::thread::spawn(move || {
            if let Ok(Some(info)) = crate::updater::check_for_update() {
                let _ = update_tx.send(info);
            }
        });

        Self {
            tray_rx,
            visible: false,
            config,
            store,
            scan_worker: ScanWorker::new(),
            scanning: false,
            history_changed: false,
            hovered_info: None,
            config_warning: None,
            save_error: None,
            drawn_view: None,
            show_settings: false,
            settings_state,
            show_stats: false,
            stats_state: StatsState::default(),
            // Nothing has been scanned yet
            applied: AppliedSettings {
                tracked_repos: Vec::new(),
                auto_discover_roots: Vec::new(),
                count_all_branches: true,
            },
            watcher,
            last_icon_rect: None,
            focus_lost_at: None,
            file_picker_active,
            binary_path,
            binary_watcher_rx,
            _binary_watcher: binary_watcher,
            binary_changed_at: None,
            update_rx: Some(update_rx),
            available_update: None,
            update_in_progress: false,
            install: None,
            update_failed: None,
            last_update_check: std::time::Instant::now(),
            discovery_watcher,
            tray_icon: None,
            window_is_translucent: false,
            drawn_window: None,
            surface_refreshes: 0,
            move_away_in: None,
            styled: false,
        }
    }

    pub fn set_tray_icon(&mut self, tray: tray_icon::TrayIcon) {
        self.tray_icon = Some(tray);
    }

    /// Leave the settings panel, if open, and apply what changed in it.
    /// Every way of closing settings must go through here.
    fn close_settings(&mut self) {
        if self.show_settings {
            self.show_settings = false;
            self.settings_state.on_close(&mut self.config);
            self.apply_settings();
        }
    }

    fn open_stats(&mut self, ctx: &egui::Context) {
        self.show_stats = true;
        self.place_window(ctx);
    }

    /// Leave the stats page, if open.
    fn close_stats(&mut self, ctx: &egui::Context) {
        if self.show_stats {
            self.show_stats = false;
            self.stats_state.on_close();
            self.place_window(ctx);
        }
    }

    /// Close the popover, by moving it off-screen.
    fn hide(&mut self, ctx: &egui::Context) {
        self.visible = false;
        self.close_settings();
        self.save_config();
        if self.show_stats {
            // Off-screen, macOS doesn't redraw the window at its smaller size,
            // so the next time it opened it would look wrong at first
            self.close_stats(ctx);
            crate::window::set_see_through(true);
            self.move_away_in = Some(FRAMES_TO_SETTLE);
        } else {
            move_away(ctx);
        }
    }

    fn count_down_to_move_away(&mut self, ctx: &egui::Context) {
        match self.move_away_in {
            Some(0) => {
                move_away(ctx);
                self.cancel_move_away();
            }
            Some(frames) => {
                self.move_away_in = Some(frames - 1);
                ctx.request_repaint();
            }
            None => {}
        }
    }

    fn cancel_move_away(&mut self) {
        if self.move_away_in.take().is_some() {
            crate::window::set_see_through(false);
        }
    }

    /// Refresh the surface for a few frames after the window changed, such as by
    /// moving to a screen with another scale.
    fn keep_surface_fitting(&mut self, ctx: &egui::Context) {
        let window = (ctx.screen_rect().size(), ctx.pixels_per_point(), self.visible);
        if self.drawn_window.replace(window) != Some(window) {
            self.surface_refreshes = FRAMES_TO_SETTLE;
        }
        if self.surface_refreshes > 0 {
            self.surface_refreshes -= 1;
            crate::window::refresh_surface();
            ctx.request_repaint();
        }
    }

    /// Fit the window to the current page and put it under the tray icon.
    fn place_window(&self, ctx: &egui::Context) {
        let mut size = WINDOW_SIZE;
        if self.show_stats {
            size = STATS_SIZE;
            if let Some(screen) = ctx.input(|i| i.viewport().monitor_size) {
                // Leaves room for the menu bar and the Dock
                size.y = size.y.min(screen.y - 100.0).max(WINDOW_SIZE.y);
            }
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));

        // tray-icon gives physical pixels, egui expects logical points
        if let Some(ref rect) = self.last_icon_rect {
            let scale = ctx.pixels_per_point() as f64;
            let icon_center_x = (rect.position.x + rect.size.width as f64 / 2.0) / scale;
            // Menu bar icons are near the right edge of the screen, so a wider
            // page only grows to the left
            let right = icon_center_x + (WINDOW_SIZE.x / 2.0) as f64;
            let x = right - size.x as f64;
            let y = (rect.position.y + rect.size.height as f64) / scale;
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                x as f32, y as f32,
            )));
        }
    }

    /// Save the config, or keep the reason it failed to show to the user.
    fn save_config(&mut self) {
        self.save_error = self.config.save().err().map(|e| e.to_string());
    }

    fn save_history(&mut self) {
        self.history_changed = false;
        let _ = self.store.save_to(&crate::config::data_dir().join("history.json"));
    }

    /// Save the config and make watchers and stats match it, scanning only
    /// what changed.
    fn apply_settings(&mut self) {
        self.save_config();
        if let Some(warning) = crate::login_item::apply(&self.config) {
            self.config_warning = Some(warning);
        }

        // Watch added repos and stop watching removed ones
        if let Some(ref mut w) = self.watcher {
            w.sync(&self.config.tracked_repos);
        }

        let roots_changed = self.config.auto_discover_roots != self.applied.auto_discover_roots;
        if roots_changed {
            self.discovery_watcher = DiscoveryWatcher::new().ok();
            if let Some(ref mut dw) = self.discovery_watcher {
                for root in &self.config.auto_discover_roots {
                    let _ = dw.watch_root(root);
                }
            }
        }

        if self.config.count_all_branches != self.applied.count_all_branches {
            self.rescan_all();
            return;
        }

        for root in &self.config.auto_discover_roots {
            if !self.applied.auto_discover_roots.contains(root) {
                self.scan_worker.discover(root);
                self.scanning = true;
            }
        }
        for repo in &self.config.tracked_repos {
            // A repo without stats could not be read before, but may be back
            if !self.applied.tracked_repos.contains(repo) || self.store.repo(repo).is_none() {
                self.scan_worker.rescan(repo);
                self.scanning = true;
            }
        }
        if self.store.retain_repos(&self.config.tracked_repos) {
            self.history_changed = true;
            if !self.scanning {
                self.save_history();
            }
        }
        self.mark_applied();
    }

    fn mark_applied(&mut self) {
        self.applied = AppliedSettings {
            tracked_repos: self.config.tracked_repos.clone(),
            auto_discover_roots: self.config.auto_discover_roots.clone(),
            count_all_branches: self.config.count_all_branches,
        };
    }

    /// Search watch directories and rescan every repo in the background.
    /// Existing stats stay on screen until each repo's new ones arrive.
    pub fn rescan_all(&mut self) {
        self.store.retain_repos(&self.config.tracked_repos);
        self.scan_worker.rescan_all(
            self.config.tracked_repos.clone(),
            self.config.auto_discover_roots.clone(),
            self.config.count_all_branches,
        );
        self.scanning = true;
        self.history_changed = true;

        self.mark_applied();

        // Re-apply Finder icon if not default (handles auto-update resetting resource fork)
        if self.config.icon_color != crate::config::IconColor::Green {
            crate::icons::set_finder_icon(self.config.icon_color);
        }
    }

    /// Apply results from the scan worker.
    fn poll_scan_worker(&mut self) {
        while let Some(message) = self.scan_worker.try_recv() {
            match message {
                ScanMessage::Discovered { root, repos } => {
                    // The directory may have been removed in settings meanwhile
                    if self.config.auto_discover_roots.contains(&root) {
                        for repo in repos {
                            self.track_discovered(repo);
                        }
                    } else {
                        // Search it again if it is added back
                        self.applied.auto_discover_roots.retain(|r| *r != root);
                    }
                }
                ScanMessage::Scanned { repo, stats } => {
                    if !self.config.tracked_repos.contains(&repo) {
                        // Scan it again if it is added back
                        self.applied.tracked_repos.retain(|r| *r != repo);
                        continue;
                    }
                    match stats {
                        Some(stats) => self.store.set_repo(&repo, stats),
                        None => self.store.remove_repo(&repo),
                    }
                    self.history_changed = true;
                }
                ScanMessage::Idle => {
                    self.scanning = false;
                    if self.history_changed {
                        self.save_history();
                    }
                }
            }
        }
    }

    /// Track, watch and scan a discovered repo, unless it is already tracked
    /// or the user removed it.
    fn track_discovered(&mut self, repo: std::path::PathBuf) {
        if self.config.tracked_repos.contains(&repo) || self.config.untracked_repos.contains(&repo)
        {
            return;
        }
        if let Some(ref mut w) = self.watcher {
            let _ = w.watch_repo(&repo);
        }
        self.scan_worker.rescan(&repo);
        self.applied.tracked_repos.push(repo.clone());
        self.config.tracked_repos.push(repo);
        self.save_config();
    }

    /// Download and install an update in the background.
    fn start_update(&mut self, info: crate::updater::UpdateInfo) {
        if self.update_in_progress {
            return;
        }
        self.update_in_progress = true;
        self.update_failed = None;
        let url = info.download_url.clone();
        let (tx, rx) = mpsc::channel();
        self.install = Some((info, rx));
        std::thread::spawn(move || {
            let result = crate::updater::download_and_install(&url).map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
    }

    /// Relaunch once an update is installed, or offer it again if it failed.
    fn poll_install(&mut self, ctx: &egui::Context) {
        let result = match self.install {
            Some((_, ref rx)) => match rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => Err("installer stopped".to_string()),
            },
            None => return,
        };
        let Some((info, _)) = self.install.take() else {
            return;
        };
        match result {
            Ok(()) => {
                // Save before relaunching: the new process reads this config
                self.config.last_updated_version = Some(info.version);
                let _ = self.config.save();
                let _ = std::process::Command::new(crate::updater::INSTALLED_BINARY).spawn();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(e) => {
                eprintln!("Update to v{} failed: {}", info.version, e);
                self.update_in_progress = false;
                self.update_failed = Some(e);
                self.binary_changed_at = None;
                self.available_update = Some(info);
            }
        }
    }

    fn draw_header(&mut self, ui: &mut egui::Ui) {
        let p = Palette::of(ui);
        let year_active = self.config.view_mode == ViewMode::Year;

        ui.horizontal(|ui| {
            ui.heading("gitmap");
            ui.add_space(6.0);

            ui.spacing_mut().item_spacing.x = 2.0;
            if theme::chevron_button(ui, Direction::Left, "Previous year").clicked() {
                self.config.selected_year -= 1;
                self.config.view_mode = ViewMode::Year;
            }
            let year = egui::RichText::new(self.config.selected_year.to_string())
                .size(13.0)
                .color(if year_active { p.text } else { p.tertiary });
            if ui.add(egui::Label::new(year).sense(egui::Sense::click())).clicked() {
                self.config.selected_year = chrono::Local::now().naive_local().date().year();
                self.config.view_mode = ViewMode::Year;
            }
            if theme::chevron_button(ui, Direction::Right, "Next year").clicked() {
                self.config.selected_year += 1;
                self.config.view_mode = ViewMode::Year;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let ranges = TimeRange::all().iter().map(|&range| (range, range.label()));
                let range = self.config.time_range;
                if let Some(range) = theme::popup_button(ui, "time_range", range, ranges) {
                    self.config.time_range = range;
                    self.config.view_mode = ViewMode::Rolling;
                }

                let modes = [
                    (DataMode::Commits, "Commits", DataMode::Commits.label()),
                    (DataMode::LinesChanged, "Lines", DataMode::LinesChanged.label()),
                ];
                theme::segmented(ui, &mut self.config.data_mode, &modes);
            });
        });
    }

    /// Say so if the config can't be saved, until it can.
    fn draw_save_error(&mut self, ui: &mut egui::Ui) {
        let Some(ref reason) = self.save_error else {
            return;
        };
        ui.label(
            egui::RichText::new(format!(
                "Your settings can't be saved, so changes will be lost when GitMap quits: {reason}"
            ))
            .size(11.0)
            .color(Palette::of(ui).orange),
        );
        if ui.button("Try again").clicked() {
            self.save_config();
        }
        ui.add_space(4.0);
    }

    /// Problems the user needs to know about.
    fn draw_warnings(&mut self, ui: &mut egui::Ui) {
        let orange = Palette::of(ui).orange;
        let warning = |text: String| egui::RichText::new(text).size(11.0).color(orange);

        let mut dismissed = false;
        if let Some(ref message) = self.config_warning {
            ui.label(warning(message.clone()));
            dismissed = ui.button("Dismiss").clicked();
            ui.add_space(4.0);
        }
        if dismissed {
            self.config_warning = None;
        }

        self.draw_save_error(ui);

        let missing = self.store.repos_without_identity().len();
        if missing > 0 {
            let total = self.config.tracked_repos.len();
            ui.label(warning(format!(
                "Git has no name or email set for {missing} of {total} repos, so your commits \
                 there can't be found. In Terminal, run this with the email you commit with:"
            )));
            ui.label(
                egui::RichText::new("git config --global user.email \"you@example.com\"")
                    .monospace()
                    .size(11.0),
            );
            ui.add_space(4.0);
        }
    }

    /// The first and last day of the current view.
    fn visible_range(&self) -> (chrono::NaiveDate, chrono::NaiveDate) {
        match self.config.view_mode {
            ViewMode::Year => {
                let year = self.config.selected_year;
                (
                    chrono::NaiveDate::from_ymd_opt(year, 1, 1).unwrap(),
                    chrono::NaiveDate::from_ymd_opt(year, 12, 31).unwrap(),
                )
            }
            ViewMode::Rolling => {
                let today = chrono::Local::now().naive_local().date();
                // Today is one of the days
                let days = self.config.time_range.days() - 1;
                (today - chrono::Duration::days(days), today)
            }
        }
    }

    /// The weeks shown in the current view, one per column. The first and last
    /// can include days outside `visible_range`, which are left blank.
    fn visible_weeks(&self) -> Vec<Vec<chrono::NaiveDate>> {
        let (start, end) = self.visible_range();
        match (self.config.view_mode, self.config.time_range) {
            (ViewMode::Year, _) => grid_dates(self.config.selected_year),
            // Calendar weeks would leave much of so few columns blank
            (_, TimeRange::Week1) => grid_dates_ending(end, 1),
            (_, TimeRange::Weeks2) => grid_dates_ending(end, 2),
            _ => grid_dates_range(start, end),
        }
    }

    /// Stretch the cells to fill `width`, or let the grid scroll if there are
    /// too many weeks to fit.
    fn grid_layout(&self, columns: usize, width: f32) -> GridLayout {
        let text = match (self.config.view_mode, self.config.time_range) {
            (ViewMode::Year, _) => CellText::None,
            (_, TimeRange::Week1) => CellText::Full,
            (_, TimeRange::Weeks2) => CellText::Short,
            (_, TimeRange::Days30) => CellText::Compact,
            _ => CellText::None,
        };
        // Full dates in the cells already name the month
        let top = match text {
            CellText::Full | CellText::Short => 0.0,
            CellText::Compact | CellText::None => MONTH_LABEL_HEIGHT,
        };
        let cell_width = |columns: f32| (width + CELL_SPACING) / columns - CELL_SPACING;
        let mut fitted = cell_width(columns as f32);
        if fitted < MIN_CELL_WIDTH {
            // About square, with no week cut off at the edge
            fitted = cell_width(((width + CELL_SPACING) / (CELL_SIZE + CELL_SPACING)).floor());
        }
        GridLayout {
            cell: egui::vec2(
                fitted,
                (GRID_HEIGHT - top) / 7.0 - CELL_SPACING,
            ),
            top,
            text,
        }
    }

    /// Where to scroll the heatmap when the view has just changed, or None to
    /// leave it where the user put it.
    ///
    /// The grid can be wider than the window. This puts today at the right edge
    /// so the visible part is recent history, not future weeks.
    fn scroll_offset_for_new_view(
        &mut self,
        weeks: &[Vec<chrono::NaiveDate>],
        layout: &GridLayout,
        visible_width: f32,
    ) -> Option<f32> {
        let view = (
            self.config.view_mode,
            self.config.selected_year,
            self.config.time_range,
        );
        if self.drawn_view.replace(view) == Some(view) {
            return None;
        }
        let today = chrono::Local::now().naive_local().date();
        let column = weeks.iter().position(|week| week.contains(&today))?;
        Some((layout.column_x(column + 1) - CELL_SPACING - visible_width).max(0.0))
    }

    /// The heatmap, with the days of the week staying put while it scrolls.
    fn draw_heatmap(&mut self, ui: &mut egui::Ui) {
        let weeks = self.visible_weeks();
        self.hovered_info = None;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;

            let layout = self.grid_layout(weeks.len(), ui.available_width() - LABEL_WIDTH);
            let (labels, painter) =
                ui.allocate_painter(egui::vec2(LABEL_WIDTH, GRID_HEIGHT), egui::Sense::hover());
            for (row, date) in weeks[0].iter().enumerate() {
                painter.text(
                    labels.rect.min + egui::vec2(0.0, layout.row_y(row) + layout.cell.y / 2.0),
                    egui::Align2::LEFT_CENTER,
                    date.format("%a"),
                    egui::FontId::proportional(10.0),
                    Palette::of(ui).secondary,
                );
            }

            let mut scroll_area = egui::ScrollArea::horizontal();
            if let Some(offset) =
                self.scroll_offset_for_new_view(&weeks, &layout, ui.available_width())
            {
                scroll_area = scroll_area.horizontal_scroll_offset(offset);
            }
            scroll_area.show(ui, |ui| self.draw_cells(ui, &weeks, &layout));
        });
    }

    fn day_value(&self, stats: &DayStats) -> u32 {
        match self.config.data_mode {
            DataMode::Commits => stats.commits,
            DataMode::LinesChanged => stats.insertions + stats.deletions,
        }
    }

    fn draw_cells(
        &mut self,
        ui: &mut egui::Ui,
        weeks: &[Vec<chrono::NaiveDate>],
        layout: &GridLayout,
    ) {
        let p = Palette::of(ui);
        let (first_day, last_day) = self.visible_range();
        let in_range = |date: &chrono::NaiveDate| (first_day..=last_day).contains(date);

        // Scale colors to the days shown, not to the busiest day ever
        let mut values: Vec<u32> = weeks
            .iter()
            .flatten()
            .filter(|date| in_range(date))
            .filter_map(|date| self.store.get(*date))
            .map(|stats| self.day_value(stats))
            .filter(|value| *value > 0)
            .collect();
        values.sort_unstable();
        let level_of = |value| match self.config.data_mode {
            DataMode::Commits => level_for_value(value, values.last().copied().unwrap_or(1)),
            // One day can have hundreds of times the lines of any other
            DataMode::LinesChanged => level_by_rank(value, &values),
        };

        let width = layout.column_x(weeks.len()) - CELL_SPACING;
        let (response, painter) =
            ui.allocate_painter(egui::vec2(width, GRID_HEIGHT), egui::Sense::hover());
        let origin = response.rect.min;
        // Cells scrolled out of view, such as behind the day labels, can't be hovered
        let pointer_pos = ui
            .ctx()
            .input(|i| i.pointer.hover_pos())
            .filter(|pos| ui.clip_rect().contains(*pos));

        if layout.top > 0.0 {
            let scrolled =
                ui.clip_rect().left() + ui.visuals().clip_rect_margin - origin.x;
            let color = p.secondary;
            draw_month_labels(&painter, origin, scrolled, weeks, layout, color, in_range);
        }

        for (col, week) in weeks.iter().enumerate() {
            for (row, &date) in week.iter().enumerate() {
                if !in_range(&date) {
                    continue;
                }
                let cell_rect = egui::Rect::from_min_size(
                    origin + egui::vec2(layout.column_x(col), layout.row_y(row)),
                    layout.cell,
                );

                let stats = self.store.get(date);
                let value = stats.map_or(0, |s| self.day_value(s));
                let level = level_of(value);
                let [r, g, b, a] = color_for_level(level, &self.config.accent_color);
                let fill = egui::Color32::from_rgba_unmultiplied(r, g, b, a);

                painter.rect_filled(cell_rect, CELL_RADIUS, fill);
                self.draw_cell_text(&painter, &p, cell_rect, fill, layout.text, date, stats);

                if pointer_pos.is_some_and(|pos| cell_rect.contains(pos)) {
                    painter.rect_stroke(
                        cell_rect,
                        CELL_RADIUS,
                        egui::Stroke::new(1.5_f32, p.text),
                        egui::StrokeKind::Inside,
                    );
                    let info = describe_day(date, stats);
                    self.hovered_info = Some(info);
                }
            }
        }
    }

    /// The date on the left of a cell, and what happened that day on the right.
    fn draw_cell_text(
        &self,
        painter: &egui::Painter,
        p: &Palette,
        cell: egui::Rect,
        fill: egui::Color32,
        text: CellText,
        date: chrono::NaiveDate,
        stats: Option<&DayStats>,
    ) {
        let date_text = match text {
            CellText::None => return,
            CellText::Full | CellText::Short => date.format("%b %-d").to_string(),
            CellText::Compact => date.format("%-d").to_string(),
        };
        let value_text = stats.filter(|s| self.day_value(s) > 0).map(|s| {
            let commits = match s.commits {
                1 => "1 commit".to_string(),
                count => format!("{count} commits"),
            };
            let lines = format!("+{}  -{}", s.insertions, s.deletions);
            match (text, self.config.data_mode) {
                (CellText::Full, _) => format!("{commits}   {lines}"),
                (CellText::Short, DataMode::Commits) => commits,
                (CellText::Short, DataMode::LinesChanged) => lines,
                _ => compact_number(self.day_value(s)),
            }
        });

        // The accent color can be anything, so pick text that can be read on it
        let fill = p.window.blend(fill);
        let brightness =
            0.299 * fill.r() as f32 + 0.587 * fill.g() as f32 + 0.114 * fill.b() as f32;
        let color = if brightness > 110.0 {
            egui::Color32::from_black_alpha(217)
        } else {
            egui::Color32::from_white_alpha(230)
        };
        let date_color = if value_text.is_some() { color } else { p.secondary };

        let inner = cell.shrink2(egui::vec2(5.0, 0.0));
        let font = egui::FontId::proportional(10.0);
        painter.text(
            inner.left_center(),
            egui::Align2::LEFT_CENTER,
            date_text,
            font.clone(),
            date_color,
        );
        if let Some(value_text) = value_text {
            painter.text(
                inner.right_center(),
                egui::Align2::RIGHT_CENTER,
                value_text,
                font,
                color,
            );
        }
    }

    /// Everything in the current view added up.
    fn visible_total(&self) -> DayStats {
        let (start, end) = self.visible_range();
        self.store
            .stats()
            .iter()
            .filter(|(date, _)| (start..=end).contains(*date))
            .fold(DayStats::default(), |total, (_, day)| total.merge(day))
    }

    fn draw_stats(&self, ui: &mut egui::Ui) {
        let stats = self.store.stats();
        let today = chrono::Local::now().naive_local().date();

        let (range_start, range_end) = self.visible_range();

        let total = self.visible_total();
        let mut active_days: u32 = 0;
        let mut current_streak: u32 = 0;
        let mut longest_streak: u32 = 0;

        for (date, day) in stats {
            if *date >= range_start && *date <= range_end {
                if day.commits > 0 {
                    active_days += 1;
                }
            }
        }

        // Calculate current streak (consecutive days ending today or yesterday)
        let mut check_date = today;
        loop {
            if let Some(day) = stats.get(&check_date) {
                if day.commits > 0 {
                    current_streak += 1;
                    check_date -= chrono::Duration::days(1);
                    continue;
                }
            }
            if check_date == today && current_streak == 0 {
                check_date -= chrono::Duration::days(1);
                continue;
            }
            break;
        }

        // Calculate longest streak in the visible range
        let mut streak: u32 = 0;
        let mut d = range_start;
        while d <= range_end {
            if stats.get(&d).map(|s| s.commits > 0).unwrap_or(false) {
                streak += 1;
                longest_streak = longest_streak.max(streak);
            } else {
                streak = 0;
            }
            d += chrono::Duration::days(1);
        }

        let p = Palette::of(ui);
        let numbers = [
            (total.commits, "Commits"),
            (active_days, "Active days"),
            (current_streak, "Day streak"),
            (longest_streak, "Longest streak"),
        ];
        theme::card(ui, |ui| {
            // The last column holds two numbers side by side
            ui.columns(numbers.len() + 1, |columns| {
                let label = |ui: &mut egui::Ui, text: &str| {
                    ui.label(egui::RichText::new(text).size(10.0).color(p.secondary));
                };
                for (ui, (number, name)) in columns.iter_mut().zip(numbers) {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(egui::RichText::new(number.to_string()).size(17.0));
                    label(ui, name);
                }
                let ui = &mut columns[numbers.len()];
                ui.spacing_mut().item_spacing.y = 1.0;
                for (sign, lines, color) in
                    [("+", total.insertions, p.green), ("\u{2212}", total.deletions, p.red)]
                {
                    let text = format!("{sign}{}", compact_number(lines));
                    ui.label(egui::RichText::new(text).size(12.0).color(color))
                        .on_hover_text(format!("{sign}{lines} lines"));
                }
            });
        });
    }

    fn draw_stats_page(&mut self, ui: &mut egui::Ui) {
        let title = ui.max_rect().center_top() + egui::vec2(0.0, 11.0);
        let mut back = false;
        ui.horizontal(|ui| {
            back = theme::back_button(ui).clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                stats::draw_period_picker(ui, &mut self.stats_state);
            });
        });
        ui.painter().text(
            title,
            egui::Align2::CENTER_CENTER,
            "Stats",
            egui::TextStyle::Heading.resolve(ui.style()),
            ui.visuals().text_color(),
        );
        ui.add_space(8.0);
        stats::draw_stats_page(
            ui,
            &mut self.stats_state,
            &self.store,
            &self.config.accent_color,
            self.scanning,
        );
        if back || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.close_stats(ui.ctx());
        }
    }

    /// What the colors mean, and the day being pointed at. If there is none, the
    /// lines left out of the totals below.
    fn draw_legend(&self, ui: &mut egui::Ui) {
        let secondary = Palette::of(ui).secondary;
        let text = |text: &str| egui::RichText::new(text).size(11.0).color(secondary);
        ui.horizontal(|ui| {
            match &self.hovered_info {
                Some(info) => ui.label(text(info)),
                None => {
                    let library = library_lines(&self.visible_total());
                    let label = library.map_or(" ".to_string(), |lines| {
                        format!("Library and generated: {lines}")
                    });
                    ui.label(text(&label)).on_hover_text(LIBRARY_HELP)
                }
            };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.label(text("More"));
                for level in (0..=4).rev() {
                    let [r, g, b, a] = color_for_level(level, &self.config.accent_color);
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(11.0, 11.0), egui::Sense::hover());
                    let fill = egui::Color32::from_rgba_unmultiplied(r, g, b, a);
                    ui.painter().rect_filled(rect, 3, fill);
                }
                // A long description of a day can need the room
                if ui.available_width() > 24.0 {
                    ui.label(text("Less"));
                }
            });
        });
    }

    /// The settings button and what the app is doing, at the bottom of the window.
    fn draw_footer(&mut self, ui: &mut egui::Ui) {
        let p = Palette::of(ui);
        let text = |text: String| egui::RichText::new(text).size(11.0).color(p.secondary);

        let mut requested_update = None;
        if let Some(ref info) = self.available_update {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("Update available: v{}", info.version)).size(12.0),
                );
                if self.update_in_progress {
                    ui.label(text("Updating...".to_string()));
                    return;
                }
                if let Some(ref reason) = self.update_failed {
                    ui.label(egui::RichText::new("Update failed").size(12.0).color(p.red))
                        .on_hover_text(reason);
                }
                let label = if self.update_failed.is_some() { "Retry" } else { "Update" };
                if ui.button(label).clicked() {
                    requested_update = Some(info.clone());
                }
            });
            ui.add_space(4.0);
        }
        if let Some(info) = requested_update {
            self.start_update(info);
        }

        ui.horizontal(|ui| {
            if ui.button("\u{2699}  Settings").clicked() {
                self.show_settings = true;
            }
            if ui.button("Stats").clicked() {
                self.open_stats(ui.ctx());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(text(match self.config.tracked_repos.len() {
                    1 => "1 repo".to_string(),
                    count => format!("{count} repos"),
                }));
                if self.scanning {
                    ui.label(text("Scanning...".to_string()));
                }
            });
        });
    }
}

const LIBRARY_HELP: &str = "Lines of libraries, lockfiles, build output and large data files. \
    They are not in the totals or colors. To correct a file, set linguist-generated or \
    -linguist-generated for it in the repo's .gitattributes.";

/// The lines of a day or total that aren't counted as the user's own, if any.
fn library_lines(stats: &DayStats) -> Option<String> {
    (stats.library_insertions > 0 || stats.library_deletions > 0).then(|| {
        format!(
            "+{} \u{2212}{}",
            compact_number(stats.library_insertions),
            compact_number(stats.library_deletions)
        )
    })
}

/// What happened on a day, in one line.
fn describe_day(date: chrono::NaiveDate, stats: Option<&DayStats>) -> String {
    let Some(s) = stats else {
        return format!("{}: No commits", date.format("%b %d, %Y"));
    };
    match library_lines(s) {
        // Shorter, to leave room for the library lines
        Some(library) => format!(
            "{}: {} commits, +{} \u{2212}{}, library {library}",
            date.format("%b %-d"),
            s.commits,
            compact_number(s.insertions),
            compact_number(s.deletions)
        ),
        None => format!(
            "{}: {} commits, +{} -{} lines",
            date.format("%b %d, %Y"),
            s.commits,
            s.insertions,
            s.deletions
        ),
    }
}

fn move_away(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(-10000.0, -10000.0)));
}

/// Name each month above the first week that starts in it. A month that starts
/// left of `scrolled`, the edge of the visible part, is named at that edge.
fn draw_month_labels(
    painter: &egui::Painter,
    origin: egui::Pos2,
    scrolled: f32,
    weeks: &[Vec<chrono::NaiveDate>],
    layout: &GridLayout,
    color: egui::Color32,
    in_range: impl Fn(&chrono::NaiveDate) -> bool,
) {
    let mut labels: Vec<(f32, chrono::NaiveDate)> = Vec::new();
    for (col, week) in weeks.iter().enumerate() {
        let Some(&date) = week.iter().find(|date| in_range(date)) else {
            continue;
        };
        let x = layout.column_x(col);
        match labels.last() {
            Some((_, last)) if last.month() == date.month() => continue,
            // The view starts in the last days of a month: no room for its name
            Some((last_x, _)) if x - last_x < MONTH_LABEL_WIDTH => {
                labels.pop();
            }
            _ => {}
        }
        labels.push((x, date));
    }
    for (i, &(x, date)) in labels.iter().enumerate() {
        let x = x.max(scrolled);
        if labels.get(i + 1).is_some_and(|(next_x, _)| next_x - x < MONTH_LABEL_WIDTH) {
            continue;
        }
        painter.text(
            origin + egui::vec2(x, 0.0),
            egui::Align2::LEFT_TOP,
            date.format("%b"),
            egui::FontId::proportional(10.0),
            color,
        );
    }
}

impl eframe::App for GitMapApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // Outside the rounded corners
        [0.0; 4]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.config.save();
        // Settings may still be open
        let _ = crate::login_item::apply(&self.config);
        let history_path = crate::config::data_dir().join("history.json");
        let _ = self.store.save_to(&history_path);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.styled {
            self.styled = true;
            theme::apply(ctx);
        }

        // A folder picker can finish after settings has already closed
        if self.settings_state.apply_picked_folders(&mut self.config) && !self.show_settings {
            self.apply_settings();
        }

        // Poll file watcher for changed repos
        let changed_repos = self
            .watcher
            .as_ref()
            .map(|w| w.poll_changed_repos())
            .unwrap_or_default();

        for repo in &changed_repos {
            // A repo removed in settings is still watched until settings closes
            if self.config.tracked_repos.contains(repo) {
                self.scan_worker.scan(repo);
            } else {
                // Scan it again if it is added back
                self.applied.tracked_repos.retain(|r| r != repo);
            }
        }

        // Poll discovery watcher for new repos
        let new_repos = self
            .discovery_watcher
            .as_mut()
            .map(|dw| dw.poll_new_repos())
            .unwrap_or_default();
        for repo in new_repos {
            self.track_discovered(repo);
        }

        self.poll_scan_worker();

        // Check for binary update (auto-relaunch)
        if let Some(ref rx) = self.binary_watcher_rx {
            while let Ok(Ok(event)) = rx.try_recv() {
                if let Some(ref exe) = self.binary_path {
                    if event.paths.iter().any(|p| p == exe)
                        && self.binary_changed_at.is_none()
                    {
                        self.binary_changed_at = Some(std::time::Instant::now());
                    }
                }
            }
        }

        // Debounced relaunch after binary change (500ms for copy to finish)
        // Skip if an auto-update is in progress — it handles its own relaunch
        if let Some(changed_at) = self.binary_changed_at.filter(|_| !self.update_in_progress) {
            if changed_at.elapsed() >= std::time::Duration::from_millis(500) {
                let _ = self.config.save();
                let history_path = crate::config::data_dir().join("history.json");
                let _ = self.store.save_to(&history_path);

                if let Some(ref exe) = self.binary_path {
                    let _ = std::process::Command::new(exe).spawn();
                }

                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
        }

        // Poll for update check result
        if let Some(ref rx) = self.update_rx {
            if let Ok(info) = rx.try_recv() {
                // Skip if we already updated to this version
                let already_updated = self
                    .config
                    .last_updated_version
                    .as_ref()
                    .map(|v| v == &info.version)
                    .unwrap_or(false);
                if already_updated {
                    // Don't show banner or auto-update
                } else if self.config.auto_update {
                    self.start_update(info);
                } else {
                    self.available_update = Some(info);
                }
            }
        }

        self.poll_install(ctx);

        // Periodic update check (every 6 hours). With auto-update on, keep checking
        // after a failed install so it is retried.
        if (self.available_update.is_none() || self.config.auto_update)
            && !self.update_in_progress
            && self.last_update_check.elapsed() >= std::time::Duration::from_secs(6 * 60 * 60)
        {
            self.last_update_check = std::time::Instant::now();
            let (tx, rx) = mpsc::channel();
            self.update_rx = Some(rx);
            std::thread::spawn(move || {
                if let Ok(Some(info)) = crate::updater::check_for_update() {
                    let _ = tx.send(info);
                }
            });
        }

        // Track focus loss for click-outside-to-hide
        let focused = ctx.input(|i| i.viewport().focused);
        match focused {
            Some(true) => {
                self.focus_lost_at = None;
            }
            Some(false) if self.visible && self.focus_lost_at.is_none() => {
                self.focus_lost_at = Some(std::time::Instant::now());
            }
            _ => {}
        }

        while let Ok(msg) = self.tray_rx.try_recv() {
            match msg {
                TrayMessage::ToggleWindow { icon_rect } => {
                    self.last_icon_rect = Some(icon_rect);
                    self.focus_lost_at = None;
                    self.visible = !self.visible;
                    if self.visible {
                        // Always open on the present, including after New Year
                        self.config.selected_year = chrono::Local::now().year();
                        self.drawn_view = None;

                        // Git config isn't watched, so check if it's been set since
                        for repo in self.store.repos_without_identity() {
                            self.scan_worker.scan(&repo);
                        }

                        self.cancel_move_away();
                        self.place_window(ctx);
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    } else {
                        self.hide(ctx);
                    }
                }
                TrayMessage::Quit => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                TrayMessage::UpdateIcon => {
                    if let Some(ref tray) = self.tray_icon {
                        let (icon, as_template) = crate::icons::tray_icon_for_config(
                            self.config.icon_color,
                            self.config.colored_tray_icon,
                        );
                        let _ = tray.set_icon(Some(icon));
                        let _ = tray.set_icon_as_template(as_template);
                    }
                    crate::icons::set_finder_icon(self.config.icon_color);
                }
            }
        }

        // Debounced click-outside-to-hide
        if let Some(lost_at) = self.focus_lost_at {
            if lost_at.elapsed() >= std::time::Duration::from_millis(150)
                && !self.file_picker_active.load(Ordering::Relaxed)
            {
                self.focus_lost_at = None;
                self.hide(ctx);
            }
        }

        self.count_down_to_move_away(ctx);
        self.keep_surface_fitting(ctx);
        ctx.request_repaint_after(std::time::Duration::from_millis(100));

        // Always render content (window lives off-screen when hidden)
        let background = match self.window_is_translucent {
            true => Palette::new(ctx.style().visuals.dark_mode).tint,
            false => ctx.style().visuals.panel_fill,
        };
        let frame = egui::Frame::new()
            .fill(background)
            .inner_margin(16.0)
            .corner_radius(theme::WINDOW_RADIUS);

        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            if self.show_settings {
                let title = ui.max_rect().center_top() + egui::vec2(0.0, 11.0);
                let page = self.settings_state.page;
                let mut back = theme::back_button(ui).clicked();
                ui.painter().text(
                    title,
                    egui::Align2::CENTER_CENTER,
                    page.title(),
                    egui::TextStyle::Heading.resolve(ui.style()),
                    ui.visuals().text_color(),
                );
                ui.add_space(8.0);
                self.draw_save_error(ui);
                settings::draw_settings(
                    ui,
                    &mut self.config,
                    &mut self.settings_state,
                    self.update_in_progress,
                    self.update_failed.as_deref(),
                );

                // The color field handles Escape itself while it is being edited
                back |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
                if back && page == settings::Page::Main {
                    self.close_settings();
                } else if back {
                    self.settings_state.open_page(settings::Page::Main);
                }

                if self.settings_state.icon_changed {
                    self.settings_state.icon_changed = false;
                    if let Some(ref tray) = self.tray_icon {
                        let (icon, as_template) = crate::icons::tray_icon_for_config(
                            self.config.icon_color,
                            self.config.colored_tray_icon,
                        );
                        let _ = tray.set_icon(Some(icon));
                        let _ = tray.set_icon_as_template(as_template);
                    }
                    crate::icons::set_finder_icon(self.config.icon_color);
                }

                if let Some(info) = self.settings_state.update_triggered.take() {
                    // Keep showing progress in the main view after leaving settings
                    self.available_update = Some(info.clone());
                    self.start_update(info);
                }
            } else if self.show_stats {
                self.draw_stats_page(ui);
            } else {
                // Placed first so that nothing can push it out of the window
                egui::TopBottomPanel::bottom("footer")
                    .frame(egui::Frame::new())
                    .show_separator_line(false)
                    .show_inside(ui, |ui| self.draw_footer(ui));

                self.draw_header(ui);
                ui.add_space(12.0);
                // Warnings can take more room than there is
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.draw_warnings(ui);
                    self.draw_heatmap(ui);
                    ui.add_space(6.0);
                    self.draw_legend(ui);
                    ui.add_space(8.0);
                    self.draw_stats(ui);
                });
            }
        });
    }
}
