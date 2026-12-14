mod app;
mod conversion;
mod hardware;
mod logging;
mod media_probe;
mod profiles;
mod queue;
mod settings;

fn main() -> eframe::Result {
    logging::initialize();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1040.0, 720.0])
            .with_min_inner_size([760.0, 560.0])
            .with_title("UltraConverter"),
        ..Default::default()
    };
    eframe::run_native(
        "UltraConverter",
        options,
        Box::new(|cc| Ok(Box::new(app::UltraConverterApp::new(cc)))),
    )
}
