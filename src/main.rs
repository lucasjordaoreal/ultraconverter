#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod conversion;
mod ffmpeg_cli;
mod hardware;
mod logging;
mod media_probe;
mod profiles;
mod queue;
mod settings;
mod util;

fn main() -> eframe::Result {
    logging::initialize();
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_inner_size([1048.0, 843.0])
        .with_min_inner_size([800.0, 680.0])
        .with_title("UltraConverter");

    if let Ok(icon) =
        image::load_from_memory_with_format(include_bytes!("../icon.ico"), image::ImageFormat::Ico)
    {
        let icon = icon.into_rgba8();
        viewport = viewport.with_icon(eframe::egui::IconData {
            width: icon.width(),
            height: icon.height(),
            rgba: icon.into_raw(),
        });
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "UltraConverter",
        options,
        Box::new(|cc| Ok(Box::new(app::UltraConverterApp::new(cc)))),
    )
}
