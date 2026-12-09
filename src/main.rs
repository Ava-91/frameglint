#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod video;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([900.0, 680.0])
            .with_min_inner_size([720.0, 540.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Frameglint",
        options,
        Box::new(|creation_context| Ok(Box::new(app::FrameglintApp::new(creation_context)))),
    )
}
