use eframe::egui::{self, Color32};
use std::path::PathBuf;

pub(crate) struct MyApp {
    file_path: String,
    folder_path: String,
    drive_letter: char,
    quick_access_folders: Vec<crate::context_menu::QuickAccessFolder>,
    selected_quick_access_folder: usize,
    quick_access_loaded: bool,
    error: Option<String>,
}

impl Default for MyApp {
    fn default() -> Self {
        Self {
            file_path: String::from(r"C:\Windows\System32\notepad.exe"),
            folder_path: String::from(r"C:\Windows"),
            drive_letter: 'C',
            quick_access_folders: Vec::new(),
            selected_quick_access_folder: 0,
            quick_access_loaded: false,
            error: None,
        }
    }
}

impl eframe::App for MyApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ctx.set_visuals(egui::Visuals::dark());
        crate::window_controls::show_title_bar(ui);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(30, 30, 30))
                    .inner_margin(20.0),
            )
            .show(ui, |ui| self.show_context_menu_buttons(ui));
    }
}

impl MyApp {
    fn show_context_menu_buttons(&mut self, ui: &mut egui::Ui) {
        if !self.quick_access_loaded {
            self.refresh_quick_access_folders();
        }

        ui.label("Путь к файлу");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.file_path).desired_width(520.0));
            if ui.button("Обзор...").clicked() {
                self.choose_file();
            }
        });
        if ui.button("Контекстное меню файла").clicked() {
            self.run_menu(crate::context_menu::show_item(&PathBuf::from(
                &self.file_path,
            )));
        }

        ui.add_space(12.0);
        ui.label("Путь к папке");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.folder_path).desired_width(520.0));
            if ui.button("Обзор...").clicked() {
                self.choose_folder();
            }
        });
        if ui.button("Контекстное меню папки").clicked() {
            self.run_menu(crate::context_menu::show_item(&PathBuf::from(
                &self.folder_path,
            )));
        }

        ui.add_space(8.0);
        if ui.button("Контекстное меню пустого места папки").clicked()
        {
            self.run_menu(crate::context_menu::show_folder_background(&PathBuf::from(
                &self.folder_path,
            )));
        }

        ui.add_space(12.0);
        if ui.button("Контекстное меню Корзины").clicked() {
            self.run_menu(crate::context_menu::show_shell_item(
                "::{645FF040-5081-101B-9F08-00AA002F954E}",
            ));
        }
        if ui.button("Контекстное меню «Этот компьютер»").clicked() {
            self.run_menu(crate::context_menu::show_shell_item(
                "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
            ));
        }
        ui.horizontal(|ui| {
            ui.label("Диск:");
            egui::ComboBox::from_id_salt("drive_selector")
                .selected_text(format!("{}:", self.drive_letter))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.drive_letter, 'C', "C:");
                    ui.selectable_value(&mut self.drive_letter, 'D', "D:");
                });
        });
        if ui.button("Контекстное меню диска").clicked() {
            let drive_path = PathBuf::from(format!("{}:\\", self.drive_letter));
            self.run_menu(crate::context_menu::show_item(&drive_path));
        }

        ui.add_space(12.0);
        ui.label("Папка из Быстрого доступа");
        ui.horizontal(|ui| {
            if self.quick_access_folders.is_empty() {
                ui.label("Папки не найдены");
            } else {
                let selected = &self.quick_access_folders[self.selected_quick_access_folder];
                egui::ComboBox::from_id_salt("quick_access_folder_selector")
                    .selected_text(format!("{} — {}", selected.name, selected.path))
                    .show_ui(ui, |ui| {
                        for (index, folder) in self.quick_access_folders.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.selected_quick_access_folder,
                                index,
                                format!("{} — {}", folder.name, folder.path),
                            );
                        }
                    });
            }
            if ui.button("Обновить").clicked() {
                self.refresh_quick_access_folders();
            }
        });
        if ui
            .add_enabled(
                !self.quick_access_folders.is_empty(),
                egui::Button::new("Контекстное меню выбранной папки"),
            )
            .clicked()
        {
            let folder = &self.quick_access_folders[self.selected_quick_access_folder];
            self.run_menu(crate::context_menu::show_item(&PathBuf::from(&folder.path)));
        }

        if let Some(error) = &self.error {
            ui.add_space(12.0);
            ui.colored_label(Color32::from_rgb(255, 115, 115), error);
        }
    }

    fn run_menu(&mut self, result: Result<(), String>) {
        self.error = result.err();
    }

    fn refresh_quick_access_folders(&mut self) {
        self.quick_access_loaded = true;
        match crate::context_menu::list_quick_access_folders() {
            Ok(folders) => {
                self.quick_access_folders = folders;
                self.selected_quick_access_folder = 0;
                self.error = None;
            }
            Err(error) => {
                self.quick_access_folders.clear();
                self.selected_quick_access_folder = 0;
                self.error = Some(error);
            }
        }
    }

    #[cfg(target_os = "windows")]
    fn choose_file(&mut self) {
        let mut dialog = rfd::FileDialog::new();
        if let Some(directory) = PathBuf::from(&self.file_path).parent() {
            dialog = dialog.set_directory(directory);
        }
        if let Some(path) = dialog.pick_file() {
            self.file_path = path.display().to_string();
            self.error = None;
        }
    }

    #[cfg(not(target_os = "windows"))]
    fn choose_file(&mut self) {
        self.error = Some(String::from(
            "Выбор пути через диалог доступен только в Windows.",
        ));
    }

    #[cfg(target_os = "windows")]
    fn choose_folder(&mut self) {
        let mut dialog = rfd::FileDialog::new();
        let current_folder = PathBuf::from(&self.folder_path);
        if current_folder.exists() {
            dialog = dialog.set_directory(current_folder);
        } else if let Some(directory) = current_folder.parent() {
            dialog = dialog.set_directory(directory);
        }
        if let Some(path) = dialog.pick_folder() {
            self.folder_path = path.display().to_string();
            self.error = None;
        }
    }

    #[cfg(not(target_os = "windows"))]
    fn choose_folder(&mut self) {
        self.error = Some(String::from(
            "Выбор пути через диалог доступен только в Windows.",
        ));
    }
}
