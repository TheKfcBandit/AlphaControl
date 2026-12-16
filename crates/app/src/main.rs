//! AlphaControl: control a Sony Alpha camera that is being used as a webcam,
//! without ever switching on USB live view.

// No console window behind the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bt;
mod store;
mod theme;
mod ui;
mod update;
mod worker;

use eframe::egui;

fn icon() -> egui::IconData {
    egui::IconData {
        rgba: include_bytes!("../assets/icon-64.rgba").to_vec(),
        width: 64,
        height: 64,
    }
}

fn main() -> eframe::Result {
    let level = match std::env::var("ALPHACONTROL_LOG").as_deref() {
        Ok("debug") => log::LevelFilter::Debug,
        Ok("trace") => log::LevelFilter::Trace,
        Ok("info") => log::LevelFilter::Info,
        _ => log::LevelFilter::Warn,
    };
    alphacontrol_core::log_to_stderr(level);

    if let Some(dir) = update::exe_dir() {
        update::clean_up(&dir);
    }
    let store = store::Store::open(store::default_path());
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("AlphaControl")
        .with_inner_size([440.0, 820.0])
        .with_min_inner_size([380.0, 420.0])
        .with_icon(icon());
    if store.settings().always_on_top {
        viewport = viewport.with_always_on_top();
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "AlphaControl",
        options,
        Box::new(|cc| Ok(Box::new(ui::App::new(cc, store)))),
    )
}
