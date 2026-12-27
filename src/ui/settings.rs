use crate::config::Config;
use crate::heatmap::{normalize_hex, parse_hex};
use crate::scanner::GitIdentity;
use crate::updater::UpdateInfo;
use eframe::egui;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub enum UpdateCheckStatus {
    Checking,
    UpToDate,
    Available { version: String, download_url: String },
    Error(String),
}

pub struct SettingsState {
    pub folder_picker_result: Arc<Mutex<Option<Vec<PathBuf>>>>,
    pub discover_root_picker_result: Arc<Mutex<Option<PathBuf>>>,
    pub hex_input: String,
    pub file_picker_active: Arc<AtomicBool>,
    update_check_result: Arc<Mutex<Option<UpdateCheckStatus>>>,
    pub update_check_status: Option<UpdateCheckStatus>,
    pub icon_changed: bool,
    pub update_triggered: Option<UpdateInfo>,
    /// Why the last folder picked in "Add Repository" was not added
    pub add_repo_error: Option<String>,
    /// "Untrack all" was clicked and is waiting for a yes or no
    confirm_untrack_all: bool,
    /// What is wrong with each repo, checked once per visit to settings
    repo_problems: HashMap<PathBuf, Option<String>>,
}

impl SettingsState {
    pub fn new(config: &Config) -> Self {
        Self {
            folder_picker_result: Arc::new(Mutex::new(None)),
            discover_root_picker_result: Arc::new(Mutex::new(None)),
            hex_input: config.accent_color.clone(),
            file_picker_active: Arc::new(AtomicBool::new(false)),
            update_check_result: Arc::new(Mutex::new(None)),
            update_check_status: None,
            icon_changed: false,
            update_triggered: None,
            add_repo_error: None,
            confirm_untrack_all: false,
            repo_problems: HashMap::new(),
        }
    }

    /// Finish anything half done when the panel closes.
    pub fn on_close(&mut self, config: &mut Config) {
        // Closing the window does not count as leaving the text field
        self.apply_hex_input(config);
        self.hex_input = config.accent_color.clone();
        self.add_repo_error = None;
        self.confirm_untrack_all = false;
        self.repo_problems.clear();
    }

    /// Use the typed accent color, if it is a valid one.
    fn apply_hex_input(&mut self, config: &mut Config) {
        if let Some(hex) = normalize_hex(&self.hex_input) {
            config.accent_color = hex.clone();
            self.hex_input = hex;
        }
    }

    /// Add folders chosen in a file picker to the config.
    /// Returns whether the config changed.
    pub fn apply_picked_folders(&mut self, config: &mut Config) -> bool {
        let root = self
            .discover_root_picker_result
            .try_lock()
            .ok()
            .and_then(|mut guard| guard.take());
        let repos = self
            .folder_picker_result
            .try_lock()
            .ok()
            .and_then(|mut guard| guard.take());
        let mut changed = root.is_some();

        if let Some(root) = root {
            if !config.auto_discover_roots.contains(&root) {
                config.auto_discover_roots.push(root);
            }
        }
        for repo in repos.unwrap_or_default() {
            if let Some(problem) = repo_problem(&repo) {
                self.add_repo_error = Some(format!(
                    "{} was not added: {problem}. To add every repo inside a folder, use Add \
                     Watch Directory.",
                    folder_name(&repo)
                ));
                continue;
            }
            self.add_repo_error = None;
            self.repo_problems.remove(&repo);
            changed = true;
            config.untracked_repos.retain(|p| p != &repo);
            if !config.tracked_repos.contains(&repo) {
                config.tracked_repos.push(repo);
            }
        }
        changed
    }
}

const PRESET_COLORS: [(&str, &str); 5] = [
    ("Green", "#39d353"),
    ("Blue", "#58a6ff"),
    ("Purple", "#7c3aed"),
    ("Orange", "#f97316"),
    ("Pink", "#ec4899"),
];

fn identity_text(identity: &GitIdentity) -> String {
    match (identity.name.as_str(), identity.email.as_str()) {
        ("", "") => "Not set: git has no name or email".to_string(),
        (name, "") => name.to_string(),
        ("", email) => email.to_string(),
        (name, email) => format!("{name} <{email}>"),
    }
}

/// Why a repo can't be scanned, or None if it can.
fn repo_problem(repo: &Path) -> Option<String> {
    if !repo.exists() {
        return Some("folder not found".to_string());
    }
    match git2::Repository::open(repo) {
        Ok(_) => None,
        Err(e) if e.code() == git2::ErrorCode::NotFound => Some("not a git repository".to_string()),
        Err(e) => Some(format!("can't be read ({})", e.message())),
    }
}

fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

/// The folder a path is in, with the home folder shortened to "~".
fn short_parent(path: &Path) -> String {
    let parent = path.parent().unwrap_or(path);
    match dirs::home_dir().and_then(|home| parent.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~/{}", rest.display()),
        None => parent.display().to_string(),
    }
}

const SECONDARY: egui::Color32 = egui::Color32::from_rgb(139, 148, 158);
const ERROR: egui::Color32 = egui::Color32::from_rgb(248, 81, 73);

/// One folder in a list: its name over its location, with a button on the right.
/// Returns whether the button was clicked.
fn folder_row(
    ui: &mut egui::Ui,
    path: &Path,
    problem: Option<&str>,
    name_color: egui::Color32,
    button: &str,
    button_hint: &str,
) -> bool {
    let row = egui::vec2(ui.available_width(), 30.0);
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    ui.allocate_ui_with_layout(row, layout, |ui| {
        let clicked = ui.small_button(button).on_hover_text(button_hint).clicked();
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let full_path = path.display().to_string();
            let name = egui::RichText::new(folder_name(path)).size(12.0).color(name_color);
            ui.add(egui::Label::new(name).truncate().show_tooltip_when_elided(false))
                .on_hover_text(&full_path);
            let (detail, color) = match problem {
                Some(problem) => (format!("{problem}: {}", short_parent(path)), ERROR),
                None => (short_parent(path), SECONDARY),
            };
            let detail = egui::RichText::new(detail).size(10.0).color(color);
            ui.add(egui::Label::new(detail).truncate().show_tooltip_when_elided(false))
                .on_hover_text(&full_path);
        });
        clicked
    })
    .inner
}

pub fn draw_settings(
    ui: &mut egui::Ui,
    config: &mut Config,
    state: &mut SettingsState,
    installing_update: bool,
    install_error: Option<&str>,
) {
    // Wrap entire settings in a vertical scroll area
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Settings");
        ui.add_space(12.0);

        // --- Git Identity ---
        ui.label(egui::RichText::new("Git Identity").strong().size(14.0));
        ui.add_space(4.0);

        let identity_text = match config.tracked_repos.first() {
            Some(repo) => match crate::scanner::detect_identity(repo) {
                Ok(id) => identity_text(&id),
                Err(_) => format!("Could not read {}", repo.display()),
            },
            None => "No repos tracked yet".to_string(),
        };
        ui.label(
            egui::RichText::new(identity_text)
                .size(12.0)
                .color(egui::Color32::from_rgb(139, 148, 158)),
        );

        ui.add_space(12.0);

        // --- Watch Directories ---
        ui.label(egui::RichText::new("Watch Directories").strong().size(14.0));
        ui.add_space(4.0);

        if config.auto_discover_roots.is_empty() {
            ui.label(
                egui::RichText::new("No directories watched")
                    .size(11.0)
                    .color(egui::Color32::from_rgb(100, 100, 100)),
            );
        } else {
            let mut root_to_remove = None;
            for (i, root) in config.auto_discover_roots.iter().enumerate() {
                if folder_row(ui, root, None, egui::Color32::from_rgb(200, 200, 200), "\u{d7}", "Stop watching") {
                    root_to_remove = Some(i);
                }
            }
            if let Some(i) = root_to_remove {
                config.auto_discover_roots.remove(i);
            }
        }

        ui.add_space(4.0);
        if ui.button("Add Watch Directory...").clicked() {
            let result = Arc::clone(&state.discover_root_picker_result);
            let ctx = ui.ctx().clone();
            let picker_flag = Arc::clone(&state.file_picker_active);
            picker_flag.store(true, Ordering::Relaxed);
            std::thread::spawn(move || {
                let folder = rfd::FileDialog::new()
                    .set_title("Select Directory to Watch for Repos")
                    .pick_folder();
                if let Ok(mut guard) = result.lock() {
                    *guard = folder;
                }
                picker_flag.store(false, Ordering::Relaxed);
                ctx.request_repaint();
            });
        }

        ui.add_space(12.0);

        // --- Tracked Repos ---
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Tracked Repositories").strong().size(14.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !config.tracked_repos.is_empty()
                    && !state.confirm_untrack_all
                    && ui.small_button("Untrack all").clicked()
                {
                    state.confirm_untrack_all = true;
                }
            });
        });
        ui.add_space(4.0);

        if state.confirm_untrack_all && !config.tracked_repos.is_empty() {
            let count = config.tracked_repos.len();
            let noun = if count == 1 { "repository" } else { "repositories" };
            ui.label(egui::RichText::new(format!("Untrack {count} {noun}?")).size(12.0));
            ui.horizontal(|ui| {
                if ui.small_button("Yes, untrack").clicked() {
                    for repo in std::mem::take(&mut config.tracked_repos) {
                        if !config.untracked_repos.contains(&repo) {
                            config.untracked_repos.push(repo);
                        }
                    }
                    state.confirm_untrack_all = false;
                }
                if ui.small_button("Cancel").clicked() {
                    state.confirm_untrack_all = false;
                }
            });
            ui.add_space(4.0);
        }

        // List tracked repos with remove buttons
        let mut to_remove = None;
        for (i, repo) in config.tracked_repos.iter().enumerate() {
            let problem = state
                .repo_problems
                .entry(repo.clone())
                .or_insert_with(|| repo_problem(repo));
            let color = egui::Color32::from_rgb(200, 200, 200);
            if folder_row(ui, repo, problem.as_deref(), color, "\u{d7}", "Untrack") {
                to_remove = Some(i);
            }
        }
        if let Some(i) = to_remove {
            let removed = config.tracked_repos.remove(i);
            if !config.untracked_repos.contains(&removed) {
                config.untracked_repos.push(removed);
            }
        }

        if config.tracked_repos.is_empty() {
            ui.label(
                egui::RichText::new("No repositories tracked")
                    .size(11.0)
                    .color(egui::Color32::from_rgb(100, 100, 100)),
            );
        }

        ui.add_space(4.0);
        if let Some(ref error) = state.add_repo_error {
            ui.label(egui::RichText::new(error).size(11.0).color(ERROR));
        }
        if ui.button("Add Repository...").clicked() {
            state.add_repo_error = None;
            let result = Arc::clone(&state.folder_picker_result);
            let ctx = ui.ctx().clone();
            let picker_flag = Arc::clone(&state.file_picker_active);
            picker_flag.store(true, Ordering::Relaxed);
            std::thread::spawn(move || {
                let folder = rfd::FileDialog::new()
                    .set_title("Select Git Repository")
                    .pick_folder();
                if let Ok(mut guard) = result.lock() {
                    *guard = folder.map(|p| vec![p]);
                }
                picker_flag.store(false, Ordering::Relaxed);
                ctx.request_repaint();
            });
        }

        ui.add_space(4.0);
        ui.checkbox(&mut config.count_all_branches, "Count all local branches")
            .on_hover_text("When off, only the checked-out branch of each repo is counted");

        // --- Untracked Repos (removed repos available to re-add) ---
        if !config.untracked_repos.is_empty() {
            ui.add_space(12.0);
            let mut track_all = false;
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Untracked Repositories").strong().size(14.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    track_all = ui.small_button("Track all").clicked();
                });
            });
            ui.add_space(4.0);

            let mut to_readd = None;
            for (i, repo) in config.untracked_repos.iter().enumerate() {
                if folder_row(ui, repo, None, SECONDARY, "+", "Track") {
                    to_readd = Some(i);
                }
            }
            if track_all {
                for repo in std::mem::take(&mut config.untracked_repos) {
                    if !config.tracked_repos.contains(&repo) {
                        config.tracked_repos.push(repo);
                    }
                }
            } else if let Some(i) = to_readd {
                let repo = config.untracked_repos.remove(i);
                if !config.tracked_repos.contains(&repo) {
                    config.tracked_repos.push(repo);
                }
            }
        }

        ui.add_space(12.0);

        // --- Logo Color ---
        ui.label(egui::RichText::new("Logo Color").strong().size(14.0));
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            for color in crate::config::IconColor::all() {
                let [r, g, b] = color.swatch_rgb();
                let selected = config.icon_color == *color;
                let size = if selected { 24.0 } else { 20.0 };
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
                ui.painter().rect_filled(
                    rect,
                    egui::CornerRadius::same(4),
                    egui::Color32::from_rgb(r, g, b),
                );
                if selected {
                    ui.painter().rect_stroke(
                        rect,
                        egui::CornerRadius::same(4),
                        egui::Stroke::new(2.0, egui::Color32::WHITE),
                        egui::StrokeKind::Outside,
                    );
                }
                if response.clicked() {
                    config.icon_color = *color;
                    state.icon_changed = true;
                }
                response.on_hover_text(color.label());
            }
        });

        ui.add_space(4.0);
        if ui.checkbox(&mut config.colored_tray_icon, "Use colored tray icon").changed() {
            state.icon_changed = true;
        }

        ui.add_space(12.0);

        // --- Accent Color ---
        ui.label(egui::RichText::new("Accent Color").strong().size(14.0));
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            for (name, hex) in &PRESET_COLORS {
                let [r, g, b] = parse_hex(hex).unwrap_or_default();
                let selected = config.accent_color == *hex;
                let size = if selected { 24.0 } else { 20.0 };
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
                ui.painter().rect_filled(
                    rect,
                    egui::CornerRadius::same(4),
                    egui::Color32::from_rgb(r, g, b),
                );
                if selected {
                    ui.painter().rect_stroke(
                        rect,
                        egui::CornerRadius::same(4),
                        egui::Stroke::new(2.0, egui::Color32::WHITE),
                        egui::StrokeKind::Outside,
                    );
                }
                if response.clicked() {
                    config.accent_color = hex.to_string();
                    state.hex_input = hex.to_string();
                }
                response.on_hover_text(*name);
            }

            // Custom hex color preview swatch
            let is_preset = PRESET_COLORS.iter().any(|(_, hex)| config.accent_color == *hex);
            let custom_hex = normalize_hex(&state.hex_input);
            let [cr, cg, cb] = custom_hex.as_deref().and_then(parse_hex).unwrap_or([80, 80, 80]);
            let custom_selected = !is_preset
                && custom_hex.is_some_and(|hex| hex.eq_ignore_ascii_case(&config.accent_color));
            let size = if custom_selected { 24.0 } else { 20.0 };
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
            ui.painter().rect_filled(
                rect,
                egui::CornerRadius::same(4),
                egui::Color32::from_rgb(cr, cg, cb),
            );
            if custom_selected {
                ui.painter().rect_stroke(
                    rect,
                    egui::CornerRadius::same(4),
                    egui::Stroke::new(2.0, egui::Color32::WHITE),
                    egui::StrokeKind::Outside,
                );
            }
            if response.clicked() {
                state.apply_hex_input(config);
            }
            response.on_hover_text("Custom");
        });

        ui.add_space(4.0);
        let mut editing_hex = false;
        ui.horizontal(|ui| {
            ui.label("Custom:");
            let response = ui.text_edit_singleline(&mut state.hex_input);
            if response.lost_focus() {
                state.apply_hex_input(config);
            }
            editing_hex = response.has_focus();
        });
        if !editing_hex && normalize_hex(&state.hex_input).is_none() {
            ui.label(
                egui::RichText::new("Not a color. Use 6 or 3 hex digits, like #39d353 or #3d5")
                    .size(11.0)
                    .color(ERROR),
            );
        }

        ui.add_space(12.0);

        // --- Startup ---
        ui.label(egui::RichText::new("Startup").strong().size(14.0));
        ui.add_space(4.0);
        ui.add_enabled(
            crate::login_item::is_installed_app(),
            egui::Checkbox::new(&mut config.open_at_login, "Open at login"),
        )
        .on_hover_text("Brings GitMap back after your computer restarts")
        .on_disabled_hover_text("Move GitMap to the Applications folder to use this");

        ui.add_space(12.0);

        // --- Updates ---
        ui.label(egui::RichText::new("Updates").strong().size(14.0));
        ui.add_space(4.0);

        ui.label(
            egui::RichText::new(format!("Version: v{}", env!("CARGO_PKG_VERSION")))
                .size(12.0)
                .color(egui::Color32::from_rgb(139, 148, 158)),
        );

        ui.add_space(4.0);
        ui.checkbox(&mut config.auto_update, "Auto-update (silent)");

        // Poll for update check result from background thread
        if let Ok(mut guard) = state.update_check_result.try_lock() {
            if let Some(status) = guard.take() {
                state.update_check_status = Some(status);
            }
        }

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let checking = matches!(state.update_check_status, Some(UpdateCheckStatus::Checking));
            let button = egui::Button::new("Check for Updates");
            if ui.add_enabled(!checking && !installing_update, button).clicked() {
                state.update_check_status = Some(UpdateCheckStatus::Checking);
                let result = Arc::clone(&state.update_check_result);
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let status = match crate::updater::check_for_update() {
                        Ok(Some(info)) => UpdateCheckStatus::Available {
                            version: info.version,
                            download_url: info.download_url,
                        },
                        Ok(None) => UpdateCheckStatus::UpToDate,
                        Err(e) => UpdateCheckStatus::Error(e.to_string()),
                    };
                    if let Ok(mut guard) = result.lock() {
                        *guard = Some(status);
                    }
                    ctx.request_repaint();
                });
            }

            if installing_update {
                ui.label(
                    egui::RichText::new("Updating...")
                        .size(12.0)
                        .color(egui::Color32::from_rgb(139, 148, 158)),
                );
                return;
            }

            match &state.update_check_status {
                Some(UpdateCheckStatus::Checking) => {
                    ui.label(
                        egui::RichText::new("Checking...")
                            .size(12.0)
                            .color(egui::Color32::from_rgb(139, 148, 158)),
                    );
                }
                Some(UpdateCheckStatus::UpToDate) => {
                    ui.label(
                        egui::RichText::new("Up to date")
                            .size(12.0)
                            .color(egui::Color32::from_rgb(63, 185, 80)),
                    );
                }
                Some(UpdateCheckStatus::Available { version, download_url }) => {
                    ui.label(
                        egui::RichText::new(format!("v{} available", version))
                            .size(12.0)
                            .color(egui::Color32::from_rgb(88, 166, 255)),
                    );
                    if let Some(reason) = install_error {
                        ui.label(
                            egui::RichText::new("Update failed")
                                .size(12.0)
                                .color(egui::Color32::from_rgb(248, 81, 73)),
                        )
                        .on_hover_text(reason);
                    }
                    let label = if install_error.is_some() { "Retry" } else { "Update" };
                    if ui.small_button(label).clicked() {
                        state.update_triggered = Some(UpdateInfo {
                            version: version.clone(),
                            download_url: download_url.clone(),
                        });
                    }
                }
                Some(UpdateCheckStatus::Error(reason)) => {
                    ui.label(
                        egui::RichText::new("Check failed")
                            .size(12.0)
                            .color(egui::Color32::from_rgb(248, 81, 73)),
                    )
                    .on_hover_text(reason);
                }
                None => {}
            }
        });
    });
}
