pub mod app;
pub mod icons;
pub mod modeler;
pub mod painter;
pub mod theme;

use crate::gpu::GpuSceneRenderer;
use std::path::PathBuf;

pub fn launch(project_dir: PathBuf) -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Winter Engine")
            .with_inner_size([1420.0, 860.0])
            .with_min_inner_size([960.0, 620.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "Winter Engine",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            let mut gpu_enabled = false;
            if let Some(ref wgpu_state) = cc.wgpu_render_state {
                let renderer = GpuSceneRenderer::new(&wgpu_state.device, wgpu_state.target_format);
                wgpu_state
                    .renderer
                    .write()
                    .callback_resources
                    .insert(renderer);
                gpu_enabled = true;
            }
            Ok(Box::new(app::WinterStudio::new(project_dir, gpu_enabled)))
        }),
    )
    .map_err(|e| format!("Failed to start Winter Studio: {e}"))
}
