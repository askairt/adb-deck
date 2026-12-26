use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
    PipBoyGreen,
    PipBoyAmber,
    PipBoyCyan,
    PipBoyWhite,
}

impl ThemeMode {
    pub const ALL: [Self; 6] = [
        Self::Dark,
        Self::Light,
        Self::PipBoyGreen,
        Self::PipBoyAmber,
        Self::PipBoyCyan,
        Self::PipBoyWhite,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark Slate",
            Self::Light => "Light",
            Self::PipBoyGreen => "Pip-Boy Green",
            Self::PipBoyAmber => "Pip-Boy Amber",
            Self::PipBoyCyan => "Pip-Boy Vault Blue",
            Self::PipBoyWhite => "Pip-Boy White",
        }
    }

    pub fn is_dark(self) -> bool {
        !matches!(self, Self::Light)
    }

    pub fn next(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::PipBoyGreen,
            Self::PipBoyGreen => Self::PipBoyAmber,
            Self::PipBoyAmber => Self::PipBoyCyan,
            Self::PipBoyCyan => Self::PipBoyWhite,
            Self::PipBoyWhite => Self::Dark,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum CrtMode {
    #[default]
    Off,
    Static,
    Animated,
}

impl CrtMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Static => "Static",
            Self::Animated => "Animated",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Static,
            Self::Static => Self::Animated,
            Self::Animated => Self::Off,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ConflictPolicy {
    Ask,
    Overwrite,
    Skip,
    Rename,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snippet {
    pub label: String,
    pub command: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub adb_path: String,
    pub adb_host: String,
    pub adb_port: u16,
    pub theme: ThemeMode,
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f32,
    #[serde(default)]
    pub crt_mode: CrtMode,
    #[serde(default = "default_split_ratio")]
    pub dual_split_ratio: f32,
    pub dual_pane: bool,
    pub show_hidden: bool,
    pub local_start_dir: String,
    pub bookmarks: Vec<String>,
    pub root_bookmarks: Vec<String>,
    pub transfer_concurrency: usize,
    pub io_buffer_kib: usize,
    pub socket_timeout_secs: u64,
    pub default_conflict_policy: ConflictPolicy,
    pub tar_turbo_enabled: bool,
    pub tar_turbo_min_files: usize,
    pub tar_turbo_max_avg_kib: u64,
    pub terminal_max_lines: usize,
    pub logcat_max_lines: usize,
    #[serde(default)]
    pub auto_verify_sha256: bool,
    #[serde(default)]
    pub bandwidth_limit_mibs: f64,
    #[serde(default)]
    pub dual_remote: bool,
    #[serde(default = "default_true")]
    pub auto_scroll_active_transfer: bool,
    #[serde(default = "default_true")]
    pub audio_fx_enabled: bool,
    pub snippets: Vec<Snippet>,
}

impl Default for AppConfig {
    fn default() -> Self {
        let home = directories::UserDirs::new()
            .map(|u| u.home_dir().to_string_lossy().to_string())
            .unwrap_or_else(|| "C:\\".to_string());

        Self {
            adb_path: String::new(),
            adb_host: "127.0.0.1".to_string(),
            adb_port: 5037,
            theme: ThemeMode::Dark,
            ui_scale: default_ui_scale(),
            crt_mode: CrtMode::Off,
            dual_split_ratio: default_split_ratio(),
            dual_pane: true,
            show_hidden: false,
            local_start_dir: home,
            bookmarks: vec![
                "/sdcard".to_string(),
                "/sdcard/Download".to_string(),
                "/sdcard/DCIM".to_string(),
                "/sdcard/Documents".to_string(),
                "/sdcard/Android/data".to_string(),
                "/data/local/tmp".to_string(),
            ],
            root_bookmarks: vec![
                "/".to_string(),
                "/data".to_string(),
                "/data/data".to_string(),
                "/data/app".to_string(),
                "/system".to_string(),
                "/vendor".to_string(),
                "/product".to_string(),
                "/proc".to_string(),
            ],
            transfer_concurrency: 1,
            io_buffer_kib: 128,
            socket_timeout_secs: 15,
            default_conflict_policy: ConflictPolicy::Ask,
            tar_turbo_enabled: false,
            tar_turbo_min_files: 64,
            tar_turbo_max_avg_kib: 128,
            terminal_max_lines: 10_000,
            logcat_max_lines: 10_000,
            auto_verify_sha256: false,
            bandwidth_limit_mibs: 0.0,
            dual_remote: false,
            auto_scroll_active_transfer: true,
            audio_fx_enabled: true,
            snippets: vec![
                Snippet { label: "ls -la".into(), command: "ls -la".into() },
                Snippet { label: "df -h".into(), command: "df -h".into() },
                Snippet { label: "ps -A".into(), command: "ps -A | head -n 40".into() },
                Snippet { label: "battery".into(), command: "dumpsys battery".into() },
                Snippet { label: "ip addr".into(), command: "ip addr show wlan0".into() },
                Snippet { label: "selinux".into(), command: "getenforce".into() },
                Snippet { label: "props".into(), command: "getprop ro.build.version.release; getprop ro.product.model".into() },
            ],
        }
    }
}

fn default_ui_scale() -> f32 {
    1.05
}

fn default_split_ratio() -> f32 {
    0.5
}

fn default_true() -> bool {
    true
}

impl AppConfig {
    pub fn config_path() -> Option<PathBuf> {
        ProjectDirs::from("com", "adbdeck", "AdbDeck")
            .map(|dirs| dirs.config_dir().join("config.json"))
    }

    pub fn log_dir() -> Option<PathBuf> {
        ProjectDirs::from("com", "adbdeck", "AdbDeck")
            .map(|dirs| dirs.data_local_dir().join("logs"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(data) => serde_json::from_str(&data).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn socket_addr(&self) -> String {
        format!("{}:{}", self.adb_host, self.adb_port)
    }

    pub fn clamp_tunables(&mut self) {
        self.ui_scale = self.ui_scale.clamp(0.85, 1.40);
        self.dual_split_ratio = self.dual_split_ratio.clamp(0.25, 0.75);
        self.transfer_concurrency = self.transfer_concurrency.clamp(1, 4);
        self.io_buffer_kib = self.io_buffer_kib.clamp(64, 512);
        self.socket_timeout_secs = self.socket_timeout_secs.clamp(5, 120);
        self.terminal_max_lines = self.terminal_max_lines.clamp(500, 100_000);
        self.logcat_max_lines = self.logcat_max_lines.clamp(500, 100_000);
        self.tar_turbo_min_files = self.tar_turbo_min_files.clamp(8, 10_000);
        self.tar_turbo_max_avg_kib = self.tar_turbo_max_avg_kib.clamp(4, 4096);
        if !self.bandwidth_limit_mibs.is_finite() || self.bandwidth_limit_mibs < 0.0 {
            self.bandwidth_limit_mibs = 0.0;
        }
        self.bandwidth_limit_mibs = self.bandwidth_limit_mibs.min(10_000.0);
    }
}
