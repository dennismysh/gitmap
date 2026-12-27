use chrono::Datelike;
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimeRange {
    Week1,
    Weeks2,
    Days30,
    Months3,
    Months6,
    Months12,
}

impl TimeRange {
    pub fn label(&self) -> &'static str {
        match self {
            TimeRange::Week1 => "1 week",
            TimeRange::Weeks2 => "2 weeks",
            TimeRange::Days30 => "30 days",
            TimeRange::Months3 => "3 months",
            TimeRange::Months6 => "6 months",
            TimeRange::Months12 => "12 months",
        }
    }

    pub fn days(&self) -> i64 {
        match self {
            TimeRange::Week1 => 7,
            TimeRange::Weeks2 => 14,
            TimeRange::Days30 => 30,
            TimeRange::Months3 => 90,
            TimeRange::Months6 => 180,
            TimeRange::Months12 => 365,
        }
    }

    pub fn all() -> &'static [TimeRange] {
        &[
            TimeRange::Week1,
            TimeRange::Weeks2,
            TimeRange::Days30,
            TimeRange::Months3,
            TimeRange::Months6,
            TimeRange::Months12,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewMode {
    Year,
    Rolling,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DataMode {
    Commits,
    LinesChanged,
}

impl DataMode {
    pub fn label(&self) -> &'static str {
        match self {
            DataMode::Commits => "Commits",
            DataMode::LinesChanged => "Lines changed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IconColor {
    Green,
    Blue,
    Purple,
    Orange,
    Pink,
    Bumblebee,
    Lemon,
}

impl Default for IconColor {
    fn default() -> Self {
        IconColor::Green
    }
}

impl IconColor {
    pub fn label(&self) -> &'static str {
        match self {
            IconColor::Green => "Green",
            IconColor::Blue => "Blue",
            IconColor::Purple => "Purple",
            IconColor::Orange => "Orange",
            IconColor::Pink => "Pink",
            IconColor::Bumblebee => "Bumblebee",
            IconColor::Lemon => "Lemon",
        }
    }

    pub fn all() -> &'static [IconColor] {
        &[
            IconColor::Green,
            IconColor::Blue,
            IconColor::Purple,
            IconColor::Orange,
            IconColor::Pink,
            IconColor::Bumblebee,
            IconColor::Lemon,
        ]
    }

    /// Representative RGB color for the settings UI swatch
    pub fn swatch_rgb(&self) -> [u8; 3] {
        match self {
            IconColor::Green => [57, 211, 83],
            IconColor::Blue => [88, 166, 255],
            IconColor::Purple => [124, 58, 237],
            IconColor::Orange => [249, 115, 22],
            IconColor::Pink => [236, 72, 153],
            IconColor::Bumblebee => [245, 158, 11],
            IconColor::Lemon => [234, 212, 30],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub tracked_repos: Vec<PathBuf>,
    pub auto_discover_roots: Vec<PathBuf>,
    pub accent_color: String,
    pub time_range: TimeRange,
    pub data_mode: DataMode,
    pub selected_year: i32,
    pub view_mode: ViewMode,
    pub auto_update: bool,
    #[serde(default)]
    pub last_updated_version: Option<String>,
    #[serde(default)]
    pub untracked_repos: Vec<PathBuf>,
    #[serde(default)]
    pub icon_color: IconColor,
    #[serde(default)]
    pub colored_tray_icon: bool,
    /// Count commits on every local branch, not just the checked-out one
    pub count_all_branches: bool,
    /// Open GitMap when the user logs in, such as after a restart
    pub open_at_login: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            tracked_repos: Vec::new(),
            auto_discover_roots: Vec::new(),
            accent_color: "#39d353".to_string(),
            time_range: TimeRange::Months12,
            data_mode: DataMode::Commits,
            selected_year: chrono::Local::now().year(),
            view_mode: ViewMode::Year,
            auto_update: false,
            last_updated_version: None,
            untracked_repos: Vec::new(),
            icon_color: IconColor::default(),
            colored_tray_icon: false,
            count_all_branches: true,
            open_at_login: true,
        }
    }
}

pub fn data_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("gitmap")
}

fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

impl Config {
    /// Load the saved config, or the defaults on first run.
    ///
    /// An unreadable config is moved aside rather than overwritten by the next
    /// save, and the returned message tells the user where it went.
    pub fn load() -> (Self, Option<String>) {
        Self::load_or_reset(&config_path())
    }

    pub fn load_or_reset(path: &Path) -> (Self, Option<String>) {
        match Self::load_from(path) {
            Ok(config) => return (config, None),
            Err(e) if e.kind() == ErrorKind::NotFound => return (Self::default(), None),
            Err(e) => eprintln!("Could not read {}: {}", path.display(), e),
        }
        let timestamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup = path.with_file_name(format!("config-unreadable-{timestamp}.json"));
        let message = match std::fs::rename(path, &backup) {
            Ok(()) => format!(
                "Your settings could not be read, so they were reset. The old file is {}",
                backup.display()
            ),
            Err(_) => "Your settings could not be read, so they were reset.".to_string(),
        };
        (Self::default(), Some(message))
    }

    pub fn load_from(path: &Path) -> std::io::Result<Self> {
        let contents = std::fs::read_to_string(path)?;
        serde_json::from_str(&contents).map_err(|e| std::io::Error::new(ErrorKind::InvalidData, e))
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&config_path())
    }

    /// Writes to a temporary file first, so being killed mid-save cannot leave
    /// a truncated config behind.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Write through a symlink instead of replacing it
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let json = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, &path)
    }
}
