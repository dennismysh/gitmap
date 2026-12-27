use chrono::Datelike;
use eframe::egui;
use notify::Watcher;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

use crate::config::{Config, DataMode, TimeRange, ViewMode};
use crate::heatmap::{color_for_level, grid_dates, grid_dates_range, level_for_value};
use crate::store::CommitStore;
use crate::ui::settings::{self, SettingsState};
use crate::scan_worker::{ScanMessage, ScanWorker};
use crate::discovery_watcher::DiscoveryWatcher;
use crate::watcher::RepoWatcher;

const CELL_SIZE: f32 = 14.0;
const CELL_SPACING: f32 = 3.0;
const LABEL_WIDTH: f32 = 30.0;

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
        let dim = egui::Color32::from_rgb(100, 110, 120);
        let bright = egui::Color32::from_rgb(230, 237, 243);
        let year_active = self.config.view_mode == ViewMode::Year;
        let year_color = if year_active { bright } else { dim };

        ui.horizontal(|ui| {
            ui.heading("gitmap");

            ui.add_space(16.0);

            if ui.small_button("\u{25C0}").clicked() {
                self.config.selected_year -= 1;
                self.config.view_mode = ViewMode::Year;
            }
            let year_label = ui.label(
                egui::RichText::new(format!("{}", self.config.selected_year))
                    .strong()
                    .size(16.0)
                    .color(year_color),
            );
            if year_label.interact(egui::Sense::click()).clicked() {
                self.config.selected_year = chrono::Local::now().naive_local().date().year();
                self.config.view_mode = ViewMode::Year;
            }
            if ui.small_button("\u{25B6}").clicked() {
                self.config.selected_year += 1;
                self.config.view_mode = ViewMode::Year;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::ComboBox::from_id_salt("time_range")
                    .selected_text(self.config.time_range.label())
                    .width(90.0)
                    .show_ui(ui, |ui| {
                        for &range in TimeRange::all() {
                            if ui.selectable_value(
                                &mut self.config.time_range,
                                range,
                                range.label(),
                            ).clicked() {
                                self.config.view_mode = ViewMode::Rolling;
                            }
                        }
                    });

                egui::ComboBox::from_id_salt("data_mode")
                    .selected_text(self.config.data_mode.label())
                    .width(110.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.config.data_mode,
                            DataMode::Commits,
                            DataMode::Commits.label(),
                        );
                        ui.selectable_value(
                            &mut self.config.data_mode,
                            DataMode::LinesChanged,
                            DataMode::LinesChanged.label(),
                        );
                    });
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
            .color(egui::Color32::from_rgb(210, 153, 34)),
        );
        if ui.small_button("Try again").clicked() {
            self.save_config();
        }
        ui.add_space(4.0);
    }

    /// Problems the user needs to know about.
    fn draw_warnings(&mut self, ui: &mut egui::Ui) {
        let warning = |text: String| {
            egui::RichText::new(text)
                .size(11.0)
                .color(egui::Color32::from_rgb(210, 153, 34))
        };

        let mut dismissed = false;
        if let Some(ref message) = self.config_warning {
            ui.label(warning(message.clone()));
            dismissed = ui.small_button("Dismiss").clicked();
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

    /// The weeks shown in the current view, one per column.
    fn visible_weeks(&self) -> Vec<Vec<chrono::NaiveDate>> {
        match self.config.view_mode {
            ViewMode::Year => grid_dates(self.config.selected_year),
            ViewMode::Rolling => {
                let today = chrono::Local::now().naive_local().date();
                let start = today - chrono::Duration::days(self.config.time_range.days());
                grid_dates_range(start, today)
            }
        }
    }

    /// Where to scroll the heatmap when the view has just changed, or None to
    /// leave it where the user put it.
    ///
    /// The grid can be wider than the window. This puts today at the right edge
    /// so the visible part is recent history, not future weeks.
    fn scroll_offset_for_new_view(&mut self, visible_width: f32) -> Option<f32> {
        let view = (
            self.config.view_mode,
            self.config.selected_year,
            self.config.time_range,
        );
        if self.drawn_view.replace(view) == Some(view) {
            return None;
        }
        let today = chrono::Local::now().naive_local().date();
        let column = self
            .visible_weeks()
            .iter()
            .position(|week| week.contains(&today))?;
        let right_edge = LABEL_WIDTH + (column + 1) as f32 * (CELL_SIZE + CELL_SPACING);
        Some((right_edge - visible_width).max(0.0))
    }

    fn draw_heatmap(&mut self, ui: &mut egui::Ui) {
        let weeks = self.visible_weeks();
        let cell_size = CELL_SIZE;
        let cell_spacing = CELL_SPACING;
        let label_width = LABEL_WIDTH;

        // Scale colors to the busiest day shown, not the busiest ever
        let max_value = weeks
            .iter()
            .flatten()
            .filter_map(|date| self.store.get(*date))
            .map(|s| match self.config.data_mode {
                DataMode::Commits => s.commits,
                DataMode::LinesChanged => s.insertions + s.deletions,
            })
            .max()
            .unwrap_or(1)
            .max(1);

        let day_labels = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

        let total_width = label_width + weeks.len() as f32 * (cell_size + cell_spacing);
        let total_height = 7.0 * (cell_size + cell_spacing);

        let (response, painter) =
            ui.allocate_painter(egui::vec2(total_width, total_height), egui::Sense::hover());

        let origin = response.rect.min;
        let pointer_pos = ui.ctx().input(|i| i.pointer.hover_pos());
        self.hovered_info = None;

        // Draw day labels
        for (row, label) in day_labels.iter().enumerate() {
            let y = origin.y + row as f32 * (cell_size + cell_spacing) + cell_size / 2.0;
            painter.text(
                egui::pos2(origin.x, y),
                egui::Align2::LEFT_CENTER,
                label,
                egui::FontId::proportional(10.0),
                egui::Color32::from_rgb(139, 148, 158),
            );
        }

        // Draw cells
        for (col, week) in weeks.iter().enumerate() {
            for (row, &date) in week.iter().enumerate() {
                let x = origin.x + label_width + col as f32 * (cell_size + cell_spacing);
                let y = origin.y + row as f32 * (cell_size + cell_spacing);

                let cell_rect = egui::Rect::from_min_size(
                    egui::pos2(x, y),
                    egui::vec2(cell_size, cell_size),
                );

                let stats = self.store.get(date);
                let value = stats
                    .map(|s| match self.config.data_mode {
                        DataMode::Commits => s.commits,
                        DataMode::LinesChanged => s.insertions + s.deletions,
                    })
                    .unwrap_or(0);

                let level = level_for_value(value, max_value);
                let [r, g, b, a] = color_for_level(level, &self.config.accent_color);

                painter.rect_filled(
                    cell_rect,
                    egui::CornerRadius::same(3),
                    egui::Color32::from_rgba_unmultiplied(r, g, b, a),
                );

                if let Some(pos) = pointer_pos {
                    if cell_rect.contains(pos) {
                        painter.rect_stroke(
                            cell_rect,
                            egui::CornerRadius::same(3),
                            egui::Stroke::new(1.5, egui::Color32::WHITE),
                            egui::StrokeKind::Outside,
                        );
                        let info = if let Some(s) = stats {
                            format!(
                                "{}: {} commits, +{} -{} lines",
                                date.format("%b %d, %Y"),
                                s.commits,
                                s.insertions,
                                s.deletions
                            )
                        } else {
                            format!("{}: No commits", date.format("%b %d, %Y"))
                        };
                        self.hovered_info = Some(info);
                    }
                }
            }
        }
    }

    fn draw_stats(&self, ui: &mut egui::Ui) {
        let stats = self.store.stats();
        let today = chrono::Local::now().naive_local().date();

        let (range_start, range_end) = match self.config.view_mode {
            ViewMode::Year => {
                let year = self.config.selected_year;
                (
                    chrono::NaiveDate::from_ymd_opt(year, 1, 1).unwrap(),
                    chrono::NaiveDate::from_ymd_opt(year, 12, 31).unwrap(),
                )
            }
            ViewMode::Rolling => {
                let start = today - chrono::Duration::days(self.config.time_range.days());
                (start, today)
            }
        };

        let mut total_commits: u32 = 0;
        let mut total_insertions: u32 = 0;
        let mut total_deletions: u32 = 0;
        let mut active_days: u32 = 0;
        let mut current_streak: u32 = 0;
        let mut longest_streak: u32 = 0;

        for (date, day) in stats {
            if *date >= range_start && *date <= range_end {
                total_commits += day.commits;
                total_insertions += day.insertions;
                total_deletions += day.deletions;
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

        let dim = egui::Color32::from_rgb(139, 148, 158);

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("{}", total_commits)).strong().size(13.0));
            ui.label(egui::RichText::new("commits").size(11.0).color(dim));
            ui.add_space(8.0);
            ui.label(egui::RichText::new(format!("+{}", total_insertions)).size(11.0).color(egui::Color32::from_rgb(63, 185, 80)));
            ui.label(egui::RichText::new(format!("-{}", total_deletions)).size(11.0).color(egui::Color32::from_rgb(248, 81, 73)));
        });
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("{}", active_days)).strong().size(13.0));
            ui.label(egui::RichText::new("active days").size(11.0).color(dim));
            ui.add_space(8.0);
            ui.label(egui::RichText::new(format!("{}", current_streak)).strong().size(13.0));
            ui.label(egui::RichText::new("day streak").size(11.0).color(dim));
            ui.add_space(8.0);
            ui.label(egui::RichText::new(format!("{}", longest_streak)).strong().size(13.0));
            ui.label(egui::RichText::new("longest").size(11.0).color(dim));
        });
    }

    fn draw_legend(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Less")
                    .size(11.0)
                    .color(egui::Color32::from_rgb(139, 148, 158)),
            );
            for level in 0..=4 {
                let [r, g, b, a] = color_for_level(level, &self.config.accent_color);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                ui.painter().rect_filled(
                    rect,
                    egui::CornerRadius::same(2),
                    egui::Color32::from_rgba_unmultiplied(r, g, b, a),
                );
            }
            ui.label(
                egui::RichText::new("More")
                    .size(11.0)
                    .color(egui::Color32::from_rgb(139, 148, 158)),
            );
        });
    }
}

impl eframe::App for GitMapApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // Match our dark background: rgb(13, 17, 23)
        [13.0 / 255.0, 17.0 / 255.0, 23.0 / 255.0, 1.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.config.save();
        // Settings may still be open
        let _ = crate::login_item::apply(&self.config);
        let history_path = crate::config::data_dir().join("history.json");
        let _ = self.store.save_to(&history_path);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.set_visuals(egui::Visuals::dark());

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

                        // Position under the tray icon
                        // tray-icon gives physical pixels, egui expects logical points
                        if let Some(ref rect) = self.last_icon_rect {
                            let scale = ctx.pixels_per_point() as f64;
                            let icon_center_x =
                                (rect.position.x + rect.size.width as f64 / 2.0) / scale;
                            let popover_width = 420.0_f64;
                            let x = icon_center_x - (popover_width / 2.0);
                            let y = (rect.position.y + rect.size.height as f64) / scale;

                            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(
                                egui::pos2(x as f32, y as f32),
                            ));
                        }
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    } else {
                        // Hide by moving off-screen
                        self.close_settings();
                        self.save_config();
                        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(
                            egui::pos2(-10000.0, -10000.0),
                        ));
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
                self.visible = false;
                self.close_settings();
                self.focus_lost_at = None;
                self.save_config();
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(
                    egui::pos2(-10000.0, -10000.0),
                ));
            }
        }

        ctx.request_repaint_after(std::time::Duration::from_millis(100));

        // Always render content (window lives off-screen when hidden)
        let frame = egui::Frame::new()
            .fill(egui::Color32::from_rgb(13, 17, 23))
            .inner_margin(16.0)
            .corner_radius(12.0);

        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            ui.visuals_mut().override_text_color =
                Some(egui::Color32::from_rgb(230, 237, 243));

            if self.show_settings {
                if ui.button("\u{25C0} Back").clicked() {
                    self.close_settings();
                }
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
                if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.close_settings();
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
            } else {
                self.draw_header(ui);
                ui.add_space(12.0);
                self.draw_warnings(ui);

                let mut scroll_area = egui::ScrollArea::horizontal();
                if let Some(offset) = self.scroll_offset_for_new_view(ui.available_width()) {
                    scroll_area = scroll_area.horizontal_scroll_offset(offset);
                }
                scroll_area.show(ui, |ui| {
                    self.draw_heatmap(ui);
                });

                ui.add_space(8.0);
                self.draw_legend(ui);

                ui.add_space(4.0);
                if let Some(ref info) = self.hovered_info {
                    ui.label(
                        egui::RichText::new(info)
                            .size(12.0)
                            .color(egui::Color32::from_rgb(139, 148, 158)),
                    );
                } else {
                    ui.label(egui::RichText::new(" ").size(12.0));
                }

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    if ui.button("\u{2699} Settings").clicked() {
                        self.show_settings = true;
                    }
                    ui.label(
                        egui::RichText::new(match self.config.tracked_repos.len() {
                            1 => "1 repo".to_string(),
                            count => format!("{count} repos"),
                        })
                            .size(11.0)
                            .color(egui::Color32::from_rgb(100, 110, 120)),
                    );
                    if self.scanning {
                        ui.label(
                            egui::RichText::new("Scanning...")
                                .size(11.0)
                                .color(egui::Color32::from_rgb(100, 110, 120)),
                        );
                    }
                });

                self.draw_stats(ui);

                // Update banner
                let mut requested_update = None;
                if let Some(ref info) = self.available_update {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("Update available: v{}", info.version))
                                .size(12.0)
                                .color(egui::Color32::from_rgb(88, 166, 255)),
                        );
                        if self.update_in_progress {
                            ui.label(
                                egui::RichText::new("Updating...")
                                    .size(12.0)
                                    .color(egui::Color32::from_rgb(139, 148, 158)),
                            );
                        } else {
                            if let Some(ref reason) = self.update_failed {
                                ui.label(
                                    egui::RichText::new("Update failed")
                                        .size(12.0)
                                        .color(egui::Color32::from_rgb(248, 81, 73)),
                                )
                                .on_hover_text(reason);
                            }
                            let label = if self.update_failed.is_some() { "Retry" } else { "Update" };
                            if ui.small_button(label).clicked() {
                                requested_update = Some(info.clone());
                            }
                        }
                    });
                }
                if let Some(info) = requested_update {
                    self.start_update(info);
                }
            }
        });
    }
}
