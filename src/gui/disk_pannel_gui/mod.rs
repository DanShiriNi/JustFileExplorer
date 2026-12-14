// Disk and quick-access panel.
use crate::*;

impl crate::MyApp {
    pub(crate) fn show_sidebar(&mut self, ui: &mut egui::Ui) -> Option<PathBuf> {
        if !self.quick_access_loaded {
            self.quick_access_loaded = true;
            if let Err(error) = self.shell_sender.send(ShellTask::QuickAccess) {
                self.error = Some(format!("Не удалось получить Быстрый доступ: {error}"));
            }
        }

        let mut navigation_target = None;
        egui::Frame::new()
            .fill(Color32::from_rgb(20, 20, 20))
            .inner_margin(egui::Margin::symmetric(6, 4))
            .show(ui, |ui| {
                ui.set_min_width(0.0);
                ui.set_width(ui.available_width());
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if let Some(error) = &self.error {
                            ui.colored_label(Color32::LIGHT_RED, error);
                        }
                        if let Some(error) = &self.ipc_error {
                            ui.colored_label(Color32::LIGHT_RED, error);
                        }

                        let quick_access =
                            PathBuf::from("shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}");
                        let (quick_access_open, quick_access_clicked) = self.sidebar_section(
                            ui,
                            &quick_access,
                            "Быстрый доступ",
                            "quick-access",
                            true,
                        );
                        if quick_access_clicked {
                            navigation_target = Some(quick_access.clone());
                        }
                        if quick_access_open {
                            for folder in self.quick_access_folders.clone() {
                                let path = PathBuf::from(&folder.path);
                                if path.is_dir() {
                                    let hidden =
                                        std::fs::metadata(&path).ok().as_ref().is_some_and(
                                            |metadata| is_hidden_file(&path, Some(metadata)),
                                        );
                                    if let Some(clicked) = self.show_sidebar_tree_item_pinned(
                                        ui,
                                        &path,
                                        &folder.name,
                                        1,
                                        true,
                                        hidden,
                                    ) {
                                        navigation_target = Some(clicked);
                                    }
                                }
                            }
                            let recycle_bin =
                                PathBuf::from("shell:::{645FF040-5081-101B-9F08-00AA002F954E}");
                            if self
                                .show_sidebar_row(
                                    ui,
                                    &recycle_bin,
                                    "Корзина",
                                    false,
                                    false,
                                    false,
                                    0,
                                )
                                .is_some()
                            {
                                navigation_target = Some(recycle_bin);
                            }
                        }

                        let this_pc =
                            PathBuf::from("shell:::{20D04FE0-3AEA-1069-A2D8-08002B30309D}");
                        let (this_pc_open, this_pc_clicked) =
                            self.sidebar_section(ui, &this_pc, "Этот компьютер", "this-pc", true);
                        if this_pc_clicked {
                            self.show_this_computer();
                        }
                        if this_pc_open {
                            for entry in self.drive_entries.clone() {
                                if is_drive_root(&entry.path) {
                                    if let Some(clicked) =
                                        self.show_sidebar_tree_item(ui, &entry.path, &entry.name, 1)
                                    {
                                        navigation_target = Some(clicked);
                                    }
                                }
                            }
                        }

                        let network =
                            PathBuf::from("shell:::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}");
                        let (network_open, network_clicked) =
                            self.sidebar_section(ui, &network, "Сеть", "network", false);
                        if network_clicked {
                            navigation_target = Some(network.clone());
                        }
                        if network_open {
                            if let Some(clicked) = self.show_sidebar_row(
                                ui,
                                &network,
                                "Сетевые папки",
                                false,
                                false,
                                false,
                                0,
                            ) {
                                navigation_target = Some(clicked);
                            }
                            if let Some(clicked) = self.show_sidebar_row(
                                ui,
                                &network,
                                "Подключить сетевой диск...",
                                false,
                                false,
                                false,
                                0,
                            ) {
                                navigation_target = Some(clicked);
                            }
                        }

                        let linux = PathBuf::from(r"\\wsl.localhost");
                        let (linux_open, linux_clicked) =
                            self.sidebar_section(ui, &linux, "Linux", "linux", false);
                        if linux_clicked {
                            navigation_target = Some(linux.clone());
                        }
                        if linux_open {
                            if !self.wsl_distributions_loaded {
                                self.wsl_distributions_loaded = true;
                                match list_wsl_distributions() {
                                    Ok(distributions) => self.wsl_distributions = distributions,
                                    Err(error) => self.error = Some(error),
                                }
                            }
                            for distribution in self.wsl_distributions.clone() {
                                let path = linux.join(&distribution);
                                if let Some(clicked) =
                                    self.show_sidebar_tree_item(ui, &path, &distribution, 1)
                                {
                                    navigation_target = Some(clicked);
                                }
                            }
                        }

                        if let Some(path) = user_folder("OneDrive").filter(|path| path.is_dir()) {
                            if let Some(clicked) =
                                self.show_sidebar_tree_item(ui, &path, "OneDrive", 0)
                            {
                                navigation_target = Some(clicked);
                            }
                        }
                    });
            });
        navigation_target
    }

    pub(crate) fn sidebar_section(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        label: &str,
        key: &str,
        default_open: bool,
    ) -> (bool, bool) {
        let open = *self
            .sidebar_expanded
            .entry(key.to_owned())
            .or_insert(default_open);
        let label_width = ui
            .painter()
            .layout_no_wrap(
                label.to_owned(),
                egui::FontId::proportional(14.0),
                Color32::WHITE,
            )
            .size()
            .x;
        let rect = sidebar_row_rect(ui, 22.0, label_width + 52.0);
        let arrow_rect = Rect::from_min_max(
            rect.min,
            egui::pos2((rect.left() + 22.0).min(rect.right()), rect.bottom()),
        );
        let arrow_response = ui.interact(
            arrow_rect,
            ui.make_persistent_id(("sidebar-section-arrow", key)),
            Sense::click(),
        );
        let title_rect = Rect::from_min_max(
            egui::pos2(arrow_rect.right(), rect.top()),
            rect.right_bottom(),
        );
        let title_response = ui.interact(
            title_rect,
            ui.make_persistent_id(("sidebar-section-title", key)),
            Sense::click(),
        );
        let hovered = arrow_response.hovered() || title_response.hovered();
        ui.painter().rect_filled(
            rect,
            7.0,
            if hovered {
                Color32::from_rgb(0, 115, 151)
            } else {
                Color32::from_rgb(0, 91, 123)
            },
        );
        paint_sidebar_chevron(ui, rect, open, true, 0.0);
        paint_sidebar_icon(
            ui,
            &mut self.sidebar_icon_cache,
            &mut self.sidebar_icon_pending,
            &self.shell_sender,
            path,
            rect,
            false,
        );
        ui.painter().text(
            egui::pos2(rect.left() + 46.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(14.0),
            Color32::WHITE,
        );
        if arrow_response.clicked() {
            self.sidebar_expanded.insert(key.to_owned(), !open);
        }
        if title_response.secondary_clicked() || arrow_response.secondary_clicked() {
            self.show_item_context_menu(path.to_path_buf());
        }
        let expanded = self
            .sidebar_expanded
            .get(key)
            .copied()
            .unwrap_or(default_open);
        (expanded, title_response.clicked())
    }

    pub(crate) fn show_sidebar_row(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        label: &str,
        has_children: bool,
        is_hidden: bool,
        pinned: bool,
        depth: usize,
    ) -> Option<PathBuf> {
        let key = path.to_string_lossy().to_lowercase();
        let expanded = *self.sidebar_expanded.entry(key.clone()).or_insert(false);
        let indent = (depth as f32 * 14.0).min(84.0);
        let text_width = ui
            .painter()
            .layout_no_wrap(
                label.to_owned(),
                egui::FontId::proportional(14.0),
                ui.visuals().widgets.inactive.fg_stroke.color,
            )
            .size()
            .x;
        let icon_label_gap = if pinned { 48.0 } else { 44.0 };
        let rect = sidebar_row_rect(
            ui,
            24.0,
            indent + icon_label_gap + text_width + if pinned { 32.0 } else { 8.0 },
        );
        let arrow_rect = Rect::from_min_max(
            egui::pos2(rect.left() + indent, rect.top()),
            egui::pos2(rect.left() + indent + 22.0, rect.bottom()),
        );
        let arrow_response = ui.interact(
            arrow_rect,
            ui.make_persistent_id(("sidebar-arrow", key.as_str())),
            if has_children {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let item_rect = Rect::from_min_max(
            egui::pos2(arrow_rect.right(), rect.top()),
            rect.right_bottom(),
        );
        let response = ui.interact(
            item_rect,
            ui.make_persistent_id(("sidebar-item", key.as_str(), label)),
            Sense::click(),
        );
        let selected = self.folder.as_deref() == Some(path);
        if response.hovered() || arrow_response.hovered() {
            ui.painter().rect_filled(
                rect,
                3.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, 15),
            );
        }
        if selected {
            let selection_rect = Rect::from_min_max(
                egui::pos2(rect.left() - 6.0, rect.top() + 1.0),
                egui::pos2(rect.right() + 6.0, rect.bottom() - 1.0),
            );
            ui.painter()
                .rect_filled(selection_rect, 6.0, Color32::from_rgb(0, 91, 123));
        }
        if has_children {
            paint_sidebar_chevron(ui, rect, expanded, false, indent);
        }
        paint_sidebar_icon(
            ui,
            &mut self.sidebar_icon_cache,
            &mut self.sidebar_icon_pending,
            &self.shell_sender,
            path,
            rect.translate(Vec2::new(indent, 0.0)),
            is_hidden,
        );
        let label_x = rect.left() + indent + icon_label_gap;
        let label_right = if pinned {
            rect.right() - 24.0
        } else {
            rect.right() - 4.0
        };
        let text_color = if selected {
            Color32::WHITE
        } else {
            ui.visuals().widgets.inactive.fg_stroke.color
        };
        ui.painter().text(
            egui::pos2(label_x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(14.0),
            text_color,
        );
        if pinned {
            paint_sidebar_pin(ui, egui::pos2(label_right + 8.0, rect.center().y));
        }
        if response.secondary_clicked() {
            if pinned {
                let selection = self.context_menu_selection();
                match context_menu::show_quick_access_item(path, selection) {
                    Ok(action) => {
                        self.handle_context_menu_action(action, Some(path.to_path_buf()));
                        match context_menu::list_quick_access_folders() {
                            Ok(mut folders) => {
                                prioritize_quick_access_folders(&mut folders);
                                self.quick_access_folders = folders;
                            }
                            Err(error) => self.error = Some(error),
                        }
                    }
                    Err(error) => self.error = Some(error),
                }
            } else {
                self.show_item_context_menu(path.to_path_buf());
            }
        }
        if response.clicked() {
            return Some(path.to_path_buf());
        }
        if has_children && arrow_response.clicked() {
            self.sidebar_expanded.insert(key, !expanded);
        }
        None
    }

    pub(crate) fn show_sidebar_tree_item(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        label: &str,
        depth: usize,
    ) -> Option<PathBuf> {
        self.show_sidebar_tree_item_pinned(ui, path, label, depth, false, false)
    }

    pub(crate) fn show_sidebar_tree_item_pinned(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        label: &str,
        depth: usize,
        pinned: bool,
        hidden: bool,
    ) -> Option<PathBuf> {
        let children = if depth < 20 {
            self.request_sidebar_children(path)
        } else {
            Vec::new()
        };
        let has_children = !children.is_empty();
        let key = path.to_string_lossy().to_lowercase();
        let expanded = *self.sidebar_expanded.entry(key.clone()).or_insert(false);
        let is_hidden = !is_drive_root(path)
            && (hidden
                || std::fs::metadata(path)
                    .ok()
                    .as_ref()
                    .is_some_and(|metadata| is_hidden_file(path, Some(metadata))));
        if self
            .show_sidebar_row(ui, path, label, has_children, is_hidden, pinned, depth)
            .is_some()
        {
            return Some(path.to_path_buf());
        }
        if has_children && expanded {
            for child in children.into_iter().take(100) {
                let name = child
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                if let Some(clicked) = self.show_sidebar_tree_item(ui, &child, &name, depth + 1) {
                    return Some(clicked);
                }
            }
        }
        None
    }
}
