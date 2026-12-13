#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;
mod context_menu;
mod window_controls;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([800.0, 600.0])
            .with_decorations(false)
            .with_title("my-app"),
        ..Default::default()
    };

    eframe::run_native(
        "my-app",
        options,
        Box::new(|creation_context| {
            egui_extras::install_image_loaders(&creation_context.egui_ctx);
            Ok(Box::new(app::MyApp::default()))
        }),
    )
}
