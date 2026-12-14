// Settings window UI.
use crate::*;

impl crate::MyApp {
    pub(crate) fn show_settings_window(&self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }

        let settings_open = Arc::clone(&self.settings_open_shared);
        let file_info_visible = Arc::clone(&self.file_info_visible_shared);
        let convert_size_units = Arc::clone(&self.convert_size_units_shared);
        let calculate_folder_sizes = Arc::clone(&self.calculate_folder_sizes_shared);
        let close_window_on_last_tab = Arc::clone(&self.close_window_on_last_tab_shared);
        let viewport = egui::ViewportBuilder::default()
            .with_title("Настройки")
            .with_inner_size([360.0, 310.0])
            .with_min_inner_size([360.0, 310.0])
            .with_resizable(false);

        ctx.show_viewport_deferred(
            egui::ViewportId::from_hash_of("folder-page-settings"),
            viewport,
            move |ui, _| {
                if ui.input(|input| input.viewport().close_requested()) {
                    settings_open.store(false, Ordering::Relaxed);
                }

                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::new()
                            .fill(Color32::from_rgb(30, 30, 30))
                            .inner_margin(20.0),
                    )
                    .show(ui, |ui| {
                        ui.heading("Настройки");
                        ui.add_space(12.0);
                        let mut enabled = convert_size_units.load(Ordering::Relaxed);
                        if ui
                            .checkbox(&mut enabled, "Преобразовывать Б в КБ/МБ/ГБ")
                            .changed()
                        {
                            convert_size_units.store(enabled, Ordering::Relaxed);
                        }
                        let mut show_file_info = file_info_visible.load(Ordering::Relaxed);
                        if ui
                            .checkbox(&mut show_file_info, "Показывать сведения о файле")
                            .changed()
                        {
                            file_info_visible.store(show_file_info, Ordering::Relaxed);
                        }
                        let mut calculate_folders = calculate_folder_sizes.load(Ordering::Relaxed);
                        if ui
                            .checkbox(&mut calculate_folders, "Просчитывать вес папок")
                            .changed()
                        {
                            calculate_folder_sizes.store(calculate_folders, Ordering::Relaxed);
                        }
                        ui.add_space(12.0);
                        ui.label("При закрытии всех вкладок:");
                        let mut close_window = close_window_on_last_tab.load(Ordering::Relaxed);
                        let keep_this_pc = ui.radio_value(
                            &mut close_window,
                            false,
                            "оставить 1 открытую вкладку «Этот компьютер»",
                        );
                        let close_app = ui.radio_value(&mut close_window, true, "закрыть окно");
                        if keep_this_pc.changed() || close_app.changed() {
                            close_window_on_last_tab.store(close_window, Ordering::Relaxed);
                        }
                    });
            },
        );
    }
}
