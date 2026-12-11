pub mod app;
pub mod icons;
pub mod theme;

use std::path::PathBuf;

pub fn launch(project_dir: PathBuf) -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Winter Engine")
            .with_inner_size([1420.0, 860.0])
            .with_min_inner_size([960.0, 620.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Winter Engine",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(app::WinterStudio::new(project_dir)))
        }),
    )
    .map_err(|e| format!("Failed to start Winter Studio: {e}"))
}
