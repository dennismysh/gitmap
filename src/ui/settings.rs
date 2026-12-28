use crate::config::Config;
use crate::heatmap::{normalize_hex, parse_hex};
use crate::scanner::GitIdentity;
use crate::updater::UpdateInfo;
use crate::ui::theme::{self, card, row_separator, swatch, switch_row, Palette};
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
    /// Whose commits each repo counts, or why it can't be scanned. Checked once
    /// per visit to settings.
    repo_checks: HashMap<PathBuf, Result<GitIdentity, String>>,
    /// The watch directory just removed, to offer untracking its repos too
    removed_root: Option<PathBuf>,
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
            repo_checks: HashMap::new(),
            removed_root: None,
        }
    }

    /// Finish anything half done when the panel closes.
    pub fn on_close(&mut self, config: &mut Config) {
        // Closing the window does not count as leaving the text field
        self.apply_hex_input(config);
        self.hex_input = config.accent_color.clone();
        self.add_repo_error = None;
        self.confirm_untrack_all = false;
        self.repo_checks.clear();
        self.removed_root = None;
    }

    fn check(&mut self, repo: &Path) -> &Result<GitIdentity, String> {
        self.repo_checks
            .entry(repo.to_path_buf())
            .or_insert_with(|| check_repo(repo))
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
            if let Err(problem) = check_repo(&repo) {
                self.add_repo_error = Some(format!(
                    "{} was not added: {problem}. To add every repo inside a folder, use Add \
                     Watch Directory.",
                    folder_name(&repo)
                ));
                continue;
            }
            self.add_repo_error = None;
            self.repo_checks.remove(&repo);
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

/// Whose commits a repo counts, or why it can't be scanned.
fn check_repo(repo: &Path) -> Result<GitIdentity, String> {
    if !repo.exists() {
        return Err("folder not found".to_string());
    }
    crate::scanner::detect_identity(repo).map_err(|e| match e.code() {
        git2::ErrorCode::NotFound => "not a git repository".to_string(),
        _ => format!("can't be read ({})", e.message()),
    })
}

fn count_repos(count: usize) -> String {
    match count {
        1 => "1 repo".to_string(),
        _ => format!("{count} repos"),
    }
}

/// Move the repos that match to the untracked list.
fn untrack(config: &mut Config, matches: impl Fn(&Path) -> bool) {
    let (removed, kept) = std::mem::take(&mut config.tracked_repos)
        .into_iter()
        .partition(|repo| matches(repo));
    config.tracked_repos = kept;
    for repo in removed {
        if !config.untracked_repos.contains(&repo) {
            config.untracked_repos.push(repo);
        }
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

/// Height of a folder list before it scrolls. Ends mid-row to show there's more.
const LIST_HEIGHT: f32 = 180.0;

/// A list that scrolls on its own, so a long one doesn't push the page down.
fn folder_list(ui: &mut egui::Ui, id: &str, add_rows: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(LIST_HEIGHT)
        .show(ui, add_rows);
}

/// The name of a group of settings, above its card.
fn section_title(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(13.0));
}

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
    let p = Palette::of(ui);
    let row = egui::vec2(ui.available_width(), 32.0);
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    ui.allocate_ui_with_layout(row, layout, |ui| {
        let response = theme::round_button(ui, button).on_hover_text(button_hint);
        response.widget_info(|| {
            let name = format!("{button_hint} {}", folder_name(path));
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name)
        });
        // Clicking a button removes its row and moves the next one under the
        // pointer, so the rest of a double-click must not count
        let repeated = response.double_clicked() || response.triple_clicked();
        let clicked = response.clicked() && !repeated;
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let full_path = path.display().to_string();
            let name = egui::RichText::new(folder_name(path)).size(13.0).color(name_color);
            ui.add(egui::Label::new(name).truncate().show_tooltip_when_elided(false))
                .on_hover_text(&full_path);
            let (detail, color) = match problem {
                Some(problem) => (format!("{problem}: {}", short_parent(path)), p.red),
                None => (short_parent(path), p.secondary),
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
    // Scroll bars grow when pointed at, so keep the buttons on the right clear
    let scroll = &mut ui.spacing_mut().scroll;
    scroll.floating_allocated_width = scroll.bar_width + 2.0;
    scroll.dormant_handle_opacity = 0.6;

    egui::ScrollArea::vertical().show(ui, |ui| {
        let p = Palette::of(ui);
        let gap = 14.0;

        // --- Git Identity ---
        // Each repo can set its own identity, so show all of them
        let mut identities: Vec<(GitIdentity, Vec<String>)> = Vec::new();
        for repo in &config.tracked_repos {
            if let Ok(identity) = state.check(repo) {
                match identities.iter_mut().find(|(known, _)| known == identity) {
                    Some((_, repos)) => repos.push(folder_name(repo)),
                    None => identities.push((identity.clone(), vec![folder_name(repo)])),
                }
            }
        }
        let title = if identities.len() > 1 { "Git Identities" } else { "Git Identity" };
        section_title(ui, title);
        card(ui, |ui| {
            if identities.is_empty() {
                let text = if config.tracked_repos.is_empty() {
                    "No repos tracked yet"
                } else {
                    "None of your repos can be read"
                };
                ui.label(egui::RichText::new(text).size(12.0).color(p.secondary));
            }
            let several = identities.len() > 1;
            for (identity, repos) in &identities {
                let mut text = identity_text(identity);
                if several {
                    text = format!("{text} ({})", count_repos(repos.len()));
                }
                ui.label(egui::RichText::new(text).size(12.0).color(p.secondary))
                    .on_hover_text(format!("Counts commits by this author in {}", repos.join(", ")));
            }
        });
        ui.add_space(gap);

        // --- Watch Directories ---
        section_title(ui, "Watch Directories");
        card(ui, |ui| {
            if config.auto_discover_roots.is_empty() {
                ui.label(
                    egui::RichText::new("No directories watched")
                        .size(11.0)
                        .color(p.secondary),
                );
            } else {
                let mut root_to_remove = None;
                folder_list(ui, "watch_directories", |ui| {
                    for (i, root) in config.auto_discover_roots.iter().enumerate() {
                        if folder_row(ui, root, None, p.text, "\u{d7}", "Stop watching") {
                            root_to_remove = Some(i);
                        }
                    }
                });
                if let Some(i) = root_to_remove {
                    state.removed_root = Some(config.auto_discover_roots.remove(i));
                }
            }

            if let Some(root) = state.removed_root.clone() {
                // Repos also under a directory that is still watched aren't affected
                let roots = config.auto_discover_roots.clone();
                let affected = |repo: &Path| {
                    repo.starts_with(&root) && !roots.iter().any(|other| repo.starts_with(other))
                };
                let count = config.tracked_repos.iter().filter(|repo| affected(repo)).count();
                if count > 0 {
                    let still = if count == 1 { "is" } else { "are" };
                    ui.label(
                        egui::RichText::new(format!(
                            "Stopped watching {}. {} from it {still} still tracked.",
                            folder_name(&root),
                            count_repos(count)
                        ))
                        .size(12.0),
                    );
                    ui.horizontal(|ui| {
                        let label = if count == 1 { "Untrack it too" } else { "Untrack them too" };
                        if ui.button(label).clicked() {
                            untrack(config, affected);
                            state.removed_root = None;
                        }
                        if ui.button("Keep").clicked() {
                            state.removed_root = None;
                        }
                    });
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
        });
        ui.add_space(gap);

        // --- Tracked Repos ---
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Tracked Repositories").size(13.0));
            if !config.tracked_repos.is_empty() {
                let count = config.tracked_repos.len().to_string();
                ui.label(egui::RichText::new(count).size(12.0).color(p.secondary));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !config.tracked_repos.is_empty()
                    && !state.confirm_untrack_all
                    && ui.button("Untrack all").clicked()
                {
                    state.confirm_untrack_all = true;
                }
            });
        });

        card(ui, |ui| {
            if state.confirm_untrack_all && !config.tracked_repos.is_empty() {
                let count = config.tracked_repos.len();
                let noun = if count == 1 { "repository" } else { "repositories" };
                ui.label(egui::RichText::new(format!("Untrack {count} {noun}?")).size(12.0));
                ui.horizontal(|ui| {
                    if ui.button("Yes, untrack").clicked() {
                        untrack(config, |_| true);
                        state.confirm_untrack_all = false;
                    }
                    if ui.button("Cancel").clicked() {
                        state.confirm_untrack_all = false;
                    }
                });
                ui.add_space(4.0);
            }

            // List tracked repos with remove buttons
            let mut to_remove = None;
            folder_list(ui, "tracked_repos", |ui| {
                for repo in &config.tracked_repos {
                    let problem = state.check(repo).as_ref().err().map(String::as_str);
                    if folder_row(ui, repo, problem, p.text, "\u{d7}", "Untrack") {
                        to_remove = Some(repo.clone());
                    }
                }
            });
            if let Some(removed) = to_remove {
                untrack(config, |repo| repo == removed);
            }

            if config.tracked_repos.is_empty() {
                ui.label(
                    egui::RichText::new("No repositories tracked")
                        .size(11.0)
                        .color(p.secondary),
                );
            }

            ui.add_space(4.0);
            if let Some(ref error) = state.add_repo_error {
                ui.label(egui::RichText::new(error).size(11.0).color(p.red));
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
            row_separator(ui);
            switch_row(ui, &mut config.count_all_branches, "Count all local branches")
                .on_hover_text("When off, only the checked-out branch of each repo is counted");
        });
        ui.add_space(gap);

        // --- Untracked Repos (removed repos available to re-add) ---
        if !config.untracked_repos.is_empty() {
            let mut track_all = false;
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Untracked Repositories").size(13.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    track_all = ui.button("Track all").clicked();
                });
            });
            card(ui, |ui| {
                let mut to_readd = None;
                folder_list(ui, "untracked_repos", |ui| {
                    for (i, repo) in config.untracked_repos.iter().enumerate() {
                        if folder_row(ui, repo, None, p.secondary, "+", "Track") {
                            to_readd = Some(i);
                        }
                    }
                });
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
            });
            ui.add_space(gap);
        }

        // --- Colors ---
        section_title(ui, "Logo Color");
        card(ui, |ui| {
            ui.horizontal(|ui| {
                for color in crate::config::IconColor::all() {
                    let name = format!("Logo color: {}", color.label());
                    let selected = config.icon_color == *color;
                    if swatch(ui, color.swatch_rgb(), selected, color.label(), &name) {
                        config.icon_color = *color;
                        state.icon_changed = true;
                    }
                }
            });
            row_separator(ui);
            if switch_row(ui, &mut config.colored_tray_icon, "Use colored tray icon").changed() {
                state.icon_changed = true;
            }
        });
        ui.add_space(gap);

        section_title(ui, "Accent Color");
        card(ui, |ui| {
            ui.horizontal(|ui| {
                for (name, hex) in &PRESET_COLORS {
                    let rgb = parse_hex(hex).unwrap_or_default();
                    let accessible_name = format!("Accent color: {name}");
                    if swatch(ui, rgb, config.accent_color == *hex, name, &accessible_name) {
                        config.accent_color = hex.to_string();
                        state.hex_input = hex.to_string();
                    }
                }

                // Custom hex color preview swatch
                let is_preset = PRESET_COLORS.iter().any(|(_, hex)| config.accent_color == *hex);
                let custom_hex = normalize_hex(&state.hex_input);
                let custom_rgb = custom_hex.as_deref().and_then(parse_hex).unwrap_or([80, 80, 80]);
                let custom_selected = !is_preset
                    && custom_hex.is_some_and(|hex| hex.eq_ignore_ascii_case(&config.accent_color));
                if swatch(ui, custom_rgb, custom_selected, "Custom", "Accent color: Custom") {
                    state.apply_hex_input(config);
                }
            });

            ui.add_space(4.0);
            let mut editing_hex = false;
            ui.horizontal(|ui| {
                let label = ui.label("Custom:");
                let response = ui.text_edit_singleline(&mut state.hex_input).labelled_by(label.id);
                if response.lost_focus() {
                    // Escape cancels the edit; taking the key keeps settings open
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                        state.hex_input = config.accent_color.clone();
                    }
                    state.apply_hex_input(config);
                }
                editing_hex = response.has_focus();
            });
            if !editing_hex && normalize_hex(&state.hex_input).is_none() {
                ui.label(
                    egui::RichText::new("Not a color. Use 6 or 3 hex digits, like #39d353 or #3d5")
                        .size(11.0)
                        .color(p.red),
                );
            }
        });
        ui.add_space(gap);

        // --- Startup ---
        section_title(ui, "Startup");
        card(ui, |ui| {
            ui.add_enabled_ui(crate::login_item::is_installed_app(), |ui| {
                switch_row(ui, &mut config.open_at_login, "Open at login")
                    .on_hover_text("Brings GitMap back after your computer restarts")
                    .on_disabled_hover_text(
                        "Move GitMap to the Applications folder to use this",
                    );
            });
        });
        ui.add_space(gap);

        // --- Updates ---
        // Poll for update check result from background thread
        if let Ok(mut guard) = state.update_check_result.try_lock() {
            if let Some(status) = guard.take() {
                state.update_check_status = Some(status);
            }
        }

        section_title(ui, "Updates");
        card(ui, |ui| {
            switch_row(ui, &mut config.auto_update, "Update automatically");
            row_separator(ui);
            ui.label(
                egui::RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                    .size(12.0)
                    .color(p.secondary),
            );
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
                            .color(p.secondary),
                    );
                    return;
                }

                match &state.update_check_status {
                    Some(UpdateCheckStatus::Checking) => {
                        ui.label(
                            egui::RichText::new("Checking...")
                                .size(12.0)
                                .color(p.secondary),
                        );
                    }
                    Some(UpdateCheckStatus::UpToDate) => {
                        ui.label(
                            egui::RichText::new("Up to date")
                                .size(12.0)
                                .color(p.green),
                        );
                    }
                    Some(UpdateCheckStatus::Available { version, download_url }) => {
                        ui.label(
                            egui::RichText::new(format!("v{} available", version))
                                .size(12.0)
                                .color(p.blue),
                        );
                        if let Some(reason) = install_error {
                            ui.label(
                                egui::RichText::new("Update failed")
                                    .size(12.0)
                                    .color(p.red),
                            )
                            .on_hover_text(reason);
                        }
                        let label = if install_error.is_some() { "Retry" } else { "Update" };
                        if ui.button(label).clicked() {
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
                                .color(p.red),
                        )
                        .on_hover_text(reason);
                    }
                    None => {}
                }
            });
        });
    });
}
