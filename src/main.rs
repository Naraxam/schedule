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
mod update;

use eframe::egui;

/// The window and taskbar icon. build.rs gives the .exe file the same one.
fn icon() -> egui::IconData {
    let bytes = include_bytes!("../assets/icon.ico");
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Ico)
        .expect("the bundled icon is valid")
        .into_rgba8();
    egui::IconData { width: image.width(), height: image.height(), rgba: image.into_raw() }
}

fn main() -> eframe::Result {
    let demo = std::env::args().any(|a| a == "--demo");
    let title = if demo { "Employee Scheduler (demo)" } else { "Employee Scheduler" };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_icon(icon())
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(title, options, Box::new(move |cc| Ok(Box::new(app::App::new(&cc.egui_ctx, demo)))))
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_decodes() {
        let icon = super::icon();
        assert!(icon.width >= 32 && icon.width == icon.height);
    }
}
