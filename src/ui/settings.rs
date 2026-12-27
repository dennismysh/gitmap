use crate::config::Config;
use crate::heatmap::parse_hex;
use crate::scanner::GitIdentity;
use crate::updater::UpdateInfo;
use eframe::egui;
use std::path::PathBuf;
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
        }
    }

    /// Add folders chosen in a file picker to the config.
    /// Returns whether there were any.
    pub fn apply_picked_folders(&self, config: &mut Config) -> bool {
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
        let any = root.is_some() || repos.is_some();

        if let Some(root) = root {
            if !config.auto_discover_roots.contains(&root) {
                config.auto_discover_roots.push(root);
            }
        }
        for repo in repos.unwrap_or_default() {
            config.untracked_repos.retain(|p| p != &repo);
            if !config.tracked_repos.contains(&repo) {
                config.tracked_repos.push(repo);
            }
        }
        any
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
                ui.horizontal(|ui| {
                    let display = root
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| root.display().to_string());
                    ui.label(
                        egui::RichText::new(&display)
                            .size(12.0)
                            .color(egui::Color32::from_rgb(200, 200, 200)),
                    );
                    if ui.small_button("\u{2715}").clicked() {
                        root_to_remove = Some(i);
                    }
                })
                .response
                .on_hover_text(root.display().to_string());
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
                if ui.small_button("Reset All").clicked() {
                    // Move all tracked repos to untracked
                    let all = std::mem::take(&mut config.tracked_repos);
                    for repo in all {
                        if !config.untracked_repos.contains(&repo) {
                            config.untracked_repos.push(repo);
                        }
                    }
                }
            });
        });
        ui.add_space(4.0);

        // List tracked repos with remove buttons
        let mut to_remove = None;
        for (i, repo) in config.tracked_repos.iter().enumerate() {
            ui.horizontal(|ui| {
                let display = repo
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| repo.display().to_string());
                ui.label(
                    egui::RichText::new(&display)
                        .size(12.0)
                        .color(egui::Color32::from_rgb(200, 200, 200)),
                );
                if ui.small_button("\u{2715}").clicked() {
                    to_remove = Some(i);
                }
            })
            .response
            .on_hover_text(repo.display().to_string());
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
        if ui.button("Add Repository...").clicked() {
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
            ui.label(egui::RichText::new("Untracked Repositories").strong().size(14.0));
            ui.add_space(4.0);

            let mut to_readd = None;
            for (i, repo) in config.untracked_repos.iter().enumerate() {
                ui.horizontal(|ui| {
                    let display = repo
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| repo.display().to_string());
                    ui.label(
                        egui::RichText::new(&display)
                            .size(12.0)
                            .color(egui::Color32::from_rgb(100, 110, 120)),
                    );
                    if ui.small_button("+").clicked() {
                        to_readd = Some(i);
                    }
                })
                .response
                .on_hover_text(repo.display().to_string());
            }
            if let Some(i) = to_readd {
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
            let trimmed = state.hex_input.trim();
            let custom_rgb = parse_hex(trimmed).filter(|_| trimmed.starts_with('#'));
            let valid_hex = custom_rgb.is_some();
            let [cr, cg, cb] = custom_rgb.unwrap_or([80, 80, 80]);
            let custom_selected = !is_preset && valid_hex && config.accent_color == trimmed;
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
            if response.clicked() && valid_hex {
                config.accent_color = trimmed.to_string();
            }
            response.on_hover_text("Custom");
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Custom:");
            let response = ui.text_edit_singleline(&mut state.hex_input);
            if response.lost_focus() {
                let trimmed = state.hex_input.trim();
                if trimmed.starts_with('#') && parse_hex(trimmed).is_some() {
                    config.accent_color = trimmed.to_string();
                }
            }
        });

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
