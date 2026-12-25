#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod bridge;
mod demo;
mod model;
mod publish;
mod schedule;
mod settings;
mod sheets;
mod store;
mod ui;

use eframe::egui;

fn main() -> eframe::Result {
    let demo = std::env::args().any(|a| a == "--demo");
    let title = if demo { "Employee Scheduler (demo)" } else { "Employee Scheduler" };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(title, options, Box::new(move |cc| Ok(Box::new(app::App::new(&cc.egui_ctx, demo)))))
}
