#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod scan;
mod treemap;

use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let root = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .or_else(|| {
            let roots = app::list_roots();
            roots.into_iter().next()
        })
        .unwrap_or_else(|| PathBuf::from("."));

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 720.0])
            .with_title("Rust-Sniffer"),
        ..Default::default()
    };

    eframe::run_native(
        "Rust-Sniffer",
        options,
        Box::new(move |_cc| Ok(Box::new(app::SnifferApp::new(root)))),
    )
}
