#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod scan;
mod theme;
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

    let icon = image::load_from_memory(include_bytes!("../assets/icon.ico"))
        .expect("valid icon")
        .to_rgba8();
    let (width, height) = icon.dimensions();

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 720.0])
            .with_title("Rust-Sniffer")
            .with_icon(eframe::egui::IconData {
                rgba: icon.into_raw(),
                width,
                height,
            }),
        ..Default::default()
    };

    eframe::run_native(
        "Rust-Sniffer",
        options,
        Box::new(move |cc| Ok(Box::new(app::SnifferApp::new(root, cc)))),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_decodes_to_rgba() {
        let icon = image::load_from_memory(include_bytes!("../assets/icon.ico"))
            .expect("valid icon")
            .to_rgba8();
        let (width, height) = icon.dimensions();
        assert!(width > 0 && height > 0);
        assert_eq!(icon.into_raw().len(), (width * height * 4) as usize);
    }
}
