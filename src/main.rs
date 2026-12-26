#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adb;
mod audio;
mod config;
mod ops;
mod transfer;
mod ui;

use std::fs::{self, OpenOptions};
use std::io::Write;
use ui::AdbDeckApp;

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(dir) = config::AppConfig::log_dir() {
            let _ = fs::create_dir_all(&dir);
            let log_path = dir.join("crash.log");
            if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path) {
                let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
                let _ = writeln!(f, "[{ts}] PANIC: {info}");
            }
        }
        default_hook(info);
    }));
}

fn main() -> eframe::Result<()> {
    install_panic_hook();
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let icon_rgba = include_bytes!("../assets/icon_64.rgba").to_vec();
    let app_icon = egui::IconData {
        rgba: icon_rgba,
        width: 64,
        height: 64,
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("AdbDeck — Lightweight ADB File Manager")
            .with_inner_size([1340.0, 840.0])
            .with_min_inner_size([920.0, 600.0])
            .with_icon(app_icon),
        ..Default::default()
    };

    eframe::run_native(
        "AdbDeck",
        options,
        Box::new(|cc| Ok(Box::new(AdbDeckApp::new(cc)))),
    )
}
