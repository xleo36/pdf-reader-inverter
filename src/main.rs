//! Entry point for PDF Reader Inverter, a native Rust lecture-slide viewer with full-slide RGB inversion.

mod app;
mod invert;
mod mask;
mod pdf;
mod thumbnails;

use std::path::PathBuf;

use eframe::egui;

fn main() -> Result<(), eframe::Error> {
    let initial_pdf = std::env::args_os().nth(1).map(PathBuf::from);

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PDF Reader Inverter")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 420.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };

    eframe::run_native(
        "PDF Reader Inverter",
        native_options,
        Box::new(move |cc| Ok(Box::new(app::SlideReaderApp::new(cc, initial_pdf)))),
    )
}
