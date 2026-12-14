// Current-folder page UI.
use crate::*;

impl crate::MyApp {
    pub(crate) fn show_path_bar(&mut self, ui: &mut egui::Ui, rect: Rect) {
        egui::Frame::new()
            .fill(Color32::from_rgb(30, 30, 30))
            .inner_margin(egui::Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.set_clip_rect(rect);
                ui.set_min_size(rect.size() - Vec2::new(20.0, 10.0));
                ui.horizontal_centered(|ui| {
                    let up_width = 36.0;
                    let gap = ui.spacing().item_spacing.x;
                    let path_width = (ui.available_width() - up_width - gap).max(0.0);
                    let can_go_up = self.folder.is_some();
                    if ui
                        .add_enabled(
                            can_go_up,
                            egui::Button::new("↑").min_size(Vec2::new(up_width, 36.0)),
                        )
                        .on_hover_text("На уровень выше")
                        .clicked()
                    {
                        match self.folder.as_ref().and_then(|path| path.parent()) {
                            Some(parent) => self.open_folder(parent.to_path_buf()),
                            None => self.show_this_computer(),
                        }
                    }
                    self.path_breadcrumb(ui, path_width);
                });
            });
    }

    pub(crate) fn path_breadcrumb(&mut self, ui: &mut egui::Ui, width: f32) {
        let Some(path) = self.folder.clone() else {
            let frame = egui::Frame::new()
                .fill(Color32::from_rgb(40, 40, 40))
                .stroke(egui::Stroke::new(1.0, Color32::from_rgb(65, 65, 65)))
                .corner_radius(4.0)
                .inner_margin(egui::Margin::symmetric(6, 4));
            frame.show(ui, |ui| {
                let inner_width = (width - 14.0).max(0.0);
                if self.editing_path {
                    let response = ui.add_sized(
                        Vec2::new(inner_width, 26.0),
                        egui::TextEdit::singleline(&mut self.path_text)
                            .frame(egui::Frame::NONE)
                            .align(egui::Align2::LEFT_CENTER)
                            .text_color(Color32::WHITE),
                    );
                    if self.focus_path_input {
                        response.request_focus();
                        let mut state =
                            egui::TextEdit::load_state(ui.ctx(), response.id).unwrap_or_default();
                        state.cursor.set_char_range(Some(
                            egui::text::CCursorRange::select_all_str(&self.path_text),
                        ));
                        state.store(ui.ctx(), response.id);
                        self.focus_path_input = false;
                    }
                    if response.lost_focus()
                        || ui.input(|input| input.key_pressed(egui::Key::Enter))
                    {
                        self.commit_path_input();
                    }
                } else {
                    let response = ui.add_sized(
                        Vec2::new(inner_width, 26.0),
                        egui::Button::new("Этот компьютер").frame(false),
                    );
                    if response.clicked() {
                        self.editing_path = true;
                        self.focus_path_input = true;
                        self.path_text.clear();
                    }
                }
            });
            return;
        };
        let segments = path_segments(&path);
        let segment_widths: Vec<f32> = segments
            .iter()
            .map(|segment| breadcrumb_button_width(ui, &segment.label))
            .collect();
        let separator_width = 24.0;
        let frame = egui::Frame::new()
            .fill(Color32::from_rgb(40, 40, 40))
            .stroke(egui::Stroke::new(1.0, Color32::from_rgb(65, 65, 65)))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(6, 4));

        frame
            .show(ui, |ui| {
                let inner_width = (width - 14.0).max(0.0);
                ui.set_min_size(Vec2::new(inner_width, 26.0));
                ui.set_max_size(Vec2::new(inner_width, 26.0));
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.spacing_mut().button_padding = Vec2::new(4.0, 2.0);
                ui.spacing_mut().interact_size.x = 24.0;

                if self.editing_path {
                    if let Some(icon) = &self.folder_icon {
                        ui.add_sized(
                            Vec2::splat(26.0),
                            egui::Image::new((icon.id(), Vec2::splat(18.0))),
                        );
                    } else {
                        ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                    }
                    let response = ui.add_sized(
                        Vec2::new(ui.available_width(), 26.0),
                        egui::TextEdit::singleline(&mut self.path_text)
                            .frame(egui::Frame::NONE)
                            .align(egui::Align2::LEFT_CENTER)
                            .text_color(Color32::WHITE),
                    );
                    if self.focus_path_input {
                        response.request_focus();
                        let mut state =
                            egui::TextEdit::load_state(ui.ctx(), response.id).unwrap_or_default();
                        state.cursor.set_char_range(Some(
                            egui::text::CCursorRange::select_all_str(&self.path_text),
                        ));
                        state.store(ui.ctx(), response.id);
                        self.focus_path_input = false;
                    }
                    if response.lost_focus()
                        || ui.input(|input| input.key_pressed(egui::Key::Enter))
                    {
                        self.commit_path_input();
                    }
                    return None;
                }

                let available_width = ui.available_width();
                let folder_icon_width = 26.0;
                let up_button_width = 30.0;
                let full_path_width = segment_widths.iter().sum::<f32>()
                    + separator_width * segments.len().saturating_sub(1) as f32
                    + folder_icon_width;
                let show_up_button = full_path_width > available_width;
                let mut first_visible = 0;
                while show_up_button && first_visible + 1 < segments.len() {
                    let visible_width = segment_widths[first_visible..].iter().sum::<f32>()
                        + separator_width * (segments.len() - first_visible - 1) as f32;
                    if visible_width + folder_icon_width + up_button_width <= available_width {
                        break;
                    }
                    first_visible += 1;
                }

                let mut selected_target = None;
                let folder_response = if let Some(icon) = &self.folder_icon {
                    ui.add_sized(
                        Vec2::splat(folder_icon_width),
                        egui::Image::new((icon.id(), Vec2::splat(18.0))).sense(Sense::click()),
                    )
                } else {
                    ui.allocate_exact_size(Vec2::splat(folder_icon_width), Sense::click())
                        .1
                };
                if folder_response.clicked() {
                    self.editing_path = true;
                    self.focus_path_input = true;
                    self.path_text = path.to_string_lossy().into_owned();
                }

                if show_up_button {
                    let up_button = ui.add_sized(
                        Vec2::new(up_button_width, 26.0),
                        egui::Button::new("<<").frame(false),
                    );
                    up_button.clone().on_hover_text("На уровень выше");
                    egui::Popup::menu(&up_button).show(|menu_ui| {
                        menu_ui.horizontal(|row| {
                            let this_pc =
                                PathBuf::from("shell:::{20D04FE0-3AEA-1069-A2D8-08002B30309D}");
                            if let Some(image) = load_shell_icon(&this_pc) {
                                let texture = row.ctx().load_texture(
                                    "this-pc-menu-icon",
                                    image,
                                    egui::TextureOptions::LINEAR,
                                );
                                row.add_sized(
                                    Vec2::splat(20.0),
                                    egui::Image::new((texture.id(), Vec2::splat(16.0))),
                                );
                            }
                            if row.button("Этот компьютер").clicked() {
                                selected_target = Some(NavigationTarget::ThisComputer);
                            }
                        });
                        for (index, ancestor) in ancestor_paths(&path).into_iter().enumerate() {
                            menu_ui.horizontal(|row| {
                                if let Some(image) = load_shell_icon(&ancestor) {
                                    let texture = row.ctx().load_texture(
                                        format!(
                                            "folder-menu-{index}-{}",
                                            ancestor.to_string_lossy()
                                        ),
                                        image,
                                        egui::TextureOptions::LINEAR,
                                    );
                                    row.add_sized(
                                        Vec2::splat(20.0),
                                        egui::Image::new((texture.id(), Vec2::splat(16.0))),
                                    );
                                }
                                if row.button(folder_segment_label(&ancestor)).clicked() {
                                    selected_target = Some(NavigationTarget::Folder(ancestor));
                                }
                            });
                        }
                    });
                }

                for index in first_visible..segments.len() {
                    let remaining_width = ui.available_width();
                    let segment_width = segment_widths[index].min(remaining_width);
                    let response = ui.add_sized(
                        Vec2::new(segment_width, 26.0),
                        egui::Button::new(&segments[index].label),
                    );
                    if response.clicked() {
                        selected_target = Some(segments[index].target.clone());
                    }
                    if index + 1 < segments.len() {
                        let response = ui.add_sized(
                            Vec2::new(separator_width.min(ui.available_width()), 26.0),
                            egui::Button::new("›"),
                        );
                        egui::Popup::menu(&response).show(|menu_ui| {
                            let children = match &segments[index].target {
                                NavigationTarget::ThisComputer => self
                                    .drive_entries
                                    .clone()
                                    .into_iter()
                                    .map(|entry| entry.path)
                                    .collect(),
                                NavigationTarget::Folder(folder) => breadcrumb_subfolders(&folder),
                            };
                            if children.is_empty() {
                                menu_ui.label("Папок нет");
                                return;
                            }
                            for (child_index, child) in children.into_iter().enumerate() {
                                menu_ui.horizontal(|row| {
                                    if let Some(image) = load_shell_icon(&child) {
                                        let texture = row.ctx().load_texture(
                                            format!(
                                                "breadcrumb-menu-{index}-{child_index}-{}",
                                                child.to_string_lossy()
                                            ),
                                            image,
                                            egui::TextureOptions::LINEAR,
                                        );
                                        row.add_sized(
                                            Vec2::splat(20.0),
                                            egui::Image::new((texture.id(), Vec2::splat(16.0))),
                                        );
                                    }
                                    if row.button(folder_segment_label(&child)).clicked() {
                                        selected_target = Some(NavigationTarget::Folder(child));
                                    }
                                });
                            }
                        });
                    }
                }

                let empty_space =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click());
                if empty_space.1.clicked() {
                    self.editing_path = true;
                    self.focus_path_input = true;
                    self.path_text = path.to_string_lossy().into_owned();
                }

                selected_target
            })
            .inner
            .map(|selected| self.navigate_to(selected));
    }

    pub(crate) fn show_status_bar(&mut self, ui: &mut egui::Ui) {
        let mut requested_mode = None;
        let rect = ui.max_rect();
        ui.painter()
            .rect_filled(rect, 0.0, Color32::from_rgb(30, 30, 30));
        ui.painter().rect_stroke(
            rect,
            0.0,
            egui::Stroke::new(1.0, Color32::from_rgb(55, 55, 55)),
            egui::StrokeKind::Inside,
        );
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(10.0, 3.0))),
            |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(format!("Элементов: {}", self.entries.len()));
                    if !self.selected_items.is_empty() {
                        ui.separator();
                        ui.label(format!("Выбрано {} элем.", self.selected_items.len()));
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        for mode in [
                            DisplayMode::LargeIcons,
                            DisplayMode::List,
                            DisplayMode::Weight,
                        ] {
                            let (rect, response) =
                                ui.allocate_exact_size(Vec2::new(30.0, 26.0), Sense::click());
                            let tooltip = if mode == DisplayMode::List {
                                "Список"
                            } else if mode == DisplayMode::Weight {
                                "Вес элементов"
                            } else {
                                "Большие значки"
                            };
                            let response = response.on_hover_text(tooltip);
                            if response.clicked() {
                                requested_mode = Some(mode);
                            }

                            let color = if self.mode == mode {
                                Color32::from_rgb(160, 195, 230)
                            } else {
                                Color32::from_rgb(205, 205, 205)
                            };
                            let fill = if self.mode == mode {
                                Color32::from_rgb(62, 82, 105)
                            } else if response.hovered() {
                                Color32::from_rgb(52, 52, 52)
                            } else {
                                Color32::TRANSPARENT
                            };
                            ui.painter().rect_filled(rect, 2.0, fill);
                            if mode == DisplayMode::List {
                                for y in [-5.0, 0.0, 5.0] {
                                    let start = rect.center() + Vec2::new(-6.0, y);
                                    let end = rect.center() + Vec2::new(6.0, y);
                                    ui.painter().line_segment([start, end], (1.5, color));
                                }
                            } else if mode == DisplayMode::Weight {
                                let center = rect.center();
                                ui.painter().rect_filled(
                                    Rect::from_min_max(
                                        center + Vec2::new(-7.0, -7.0),
                                        center + Vec2::new(2.0, 7.0),
                                    ),
                                    0.5,
                                    color,
                                );
                                ui.painter().rect_filled(
                                    Rect::from_min_max(
                                        center + Vec2::new(3.0, -7.0),
                                        center + Vec2::new(7.0, -1.0),
                                    ),
                                    0.5,
                                    color,
                                );
                                ui.painter().rect_filled(
                                    Rect::from_min_max(
                                        center + Vec2::new(3.0, 0.0),
                                        center + Vec2::new(7.0, 7.0),
                                    ),
                                    0.5,
                                    color,
                                );
                            } else {
                                for x in [-4.0, 4.0] {
                                    for y in [-4.0, 4.0] {
                                        ui.painter().rect_filled(
                                            Rect::from_center_size(
                                                rect.center() + Vec2::new(x, y),
                                                Vec2::splat(5.0),
                                            ),
                                            0.5,
                                            color,
                                        );
                                    }
                                }
                            }
                        }
                    });
                });
            },
        );
        if let Some(mode) = requested_mode {
            self.set_display_mode(mode);
        }
    }

    pub(crate) fn show_folder_page(&mut self, ui: &mut egui::Ui, pane_id: u64) {
        if let Some(error) = &self.error {
            ui.colored_label(Color32::LIGHT_RED, error);
        }
        if self.folder.is_none() && self.entries.is_empty() && self.drive_scan_pending {
            ui.centered_and_justified(|ui| {
                ui.label("Загрузка дисков...");
            });
            return;
        }
        if !self.scan_warnings.is_empty() {
            ui.colored_label(
                Color32::YELLOW,
                format!(
                    "Не удалось прочитать элементов: {}",
                    self.scan_warnings.len()
                ),
            );
        }

        self.selection_item_rects.clear();
        let background_response = ui.interact(
            ui.available_rect_before_wrap(),
            ui.make_persistent_id("folder_page_background"),
            Sense::click_and_drag(),
        );
        let item_context_menu_opened = if self.folder.is_none() {
            match self.mode {
                DisplayMode::List => self.show_drive_list(ui),
                DisplayMode::Weight => self.show_weight(ui),
                mode => self.show_drive_grid(ui, mode),
            }
        } else {
            match self.mode {
                DisplayMode::List => self.show_list(ui),
                DisplayMode::Weight => self.show_weight(ui),
                mode => self.show_icon_grid(ui, mode),
            }
        };
        if background_response.clicked() {
            self.clear_selection();
        }
        if background_response.drag_started() {
            self.selection_drag_start = ui.input(|input| {
                input
                    .pointer
                    .press_origin()
                    .or_else(|| input.pointer.interact_pos())
            });
            self.selection_drag_pane_id = Some(pane_id);
        }
        if self.selection_drag_pane_id == Some(pane_id) {
            if let Some(start) = self.selection_drag_start {
                let (pointer_pos, primary_down) =
                    ui.input(|input| (input.pointer.interact_pos(), input.pointer.primary_down()));
                if let Some(pointer_pos) = pointer_pos {
                    let selection_rect =
                        Rect::from_two_pos(start, pointer_pos).intersect(ui.clip_rect());
                    self.selected_items = self
                        .selection_item_rects
                        .iter()
                        .filter(|(_, item_rect)| selection_rect.intersects(*item_rect))
                        .map(|(path, _)| path.clone())
                        .collect();
                    self.selected = self.selected_items.last().cloned();
                    self.selection_anchor = self.selected_items.first().cloned();
                    ui.painter().rect_filled(
                        selection_rect,
                        0.0,
                        Color32::from_rgba_unmultiplied(33, 150, 243, 80),
                    );
                    ui.painter().rect_stroke(
                        selection_rect,
                        0.0,
                        egui::Stroke::new(1.0, Color32::from_rgb(0, 153, 255)),
                        egui::StrokeKind::Inside,
                    );
                }
                if !primary_down {
                    self.selection_drag_start = None;
                    self.selection_drag_pane_id = None;
                }
            }
        }
        if !item_context_menu_opened && background_response.secondary_clicked() {
            let background = self
                .folder
                .clone()
                .unwrap_or_else(|| PathBuf::from("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"));
            self.show_folder_background_context_menu(background);
        }
    }

    pub(crate) fn show_drive_list(&mut self, ui: &mut egui::Ui) -> bool {
        let ctx = ui.ctx().clone();
        let mut context_menu_request = None;
        let rename_target = self.rename_target.clone();
        let mut confirm_rename = false;
        let mut cancel_rename = false;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut previous_group = None;
                for entry in self.entries.clone() {
                    let group = group_key(&entry, self.grouping);
                    if self.grouping != GroupingCriterion::None
                        && previous_group.as_ref() != Some(&group)
                    {
                        ui.heading(group_title(&entry, self.grouping));
                        previous_group = Some(group);
                    }
                    let (rect, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 68.0), Sense::hover());
                    self.selection_item_rects.push((entry.path.clone(), rect));
                    let response = ui.interact(
                        rect,
                        ui.make_persistent_id(("drive_row", &entry.path)),
                        Sense::click(),
                    );
                    paint_item_background(ui, rect, &response, self.is_selected(&entry.path));
                    ui.scope_builder(
                        egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(8.0, 4.0))),
                        |ui| {
                            ui.horizontal(|ui| {
                                draw_item_icon(
                                    ui,
                                    &ctx,
                                    &mut self.icon_cache,
                                    &entry.path,
                                    true,
                                    entry.is_hidden,
                                    32.0,
                                    false,
                                );
                                ui.vertical(|ui| {
                                    let (confirm, cancel) = show_entry_name(
                                        ui,
                                        &entry.path,
                                        &entry.name,
                                        rename_target.as_ref(),
                                        &mut self.rename_name,
                                        &mut self.rename_focus_pending,
                                        egui::Align::Min,
                                        [ui.available_width(), 22.0],
                                    );
                                    confirm_rename |= confirm;
                                    cancel_rename |= cancel;
                                    show_drive_usage(ui, &entry, self.convert_size_units);
                                });
                            });
                        },
                    );
                    if response.secondary_clicked() {
                        context_menu_request = Some(entry.path.clone());
                    } else if response.double_clicked() {
                        self.open_entry(entry.path.clone(), entry.is_dir);
                        break;
                    } else if response.clicked() {
                        self.handle_item_click(entry.path.clone(), ui);
                    }
                }
            });
        self.finish_rename_input(confirm_rename, cancel_rename);
        let menu_opened = context_menu_request.is_some();
        if let Some(path) = context_menu_request {
            self.show_item_context_menu(path);
        }
        menu_opened
    }

    pub(crate) fn show_drive_grid(&mut self, ui: &mut egui::Ui, mode: DisplayMode) -> bool {
        let Some((tile_width, tile_height, preferred_icon_size)) = mode.tile_size() else {
            return false;
        };
        let icon_size = preferred_icon_size.min(tile_height - 90.0);
        let ctx = ui.ctx().clone();
        let mut context_menu_request = None;
        let rename_target = self.rename_target.clone();
        let mut confirm_rename = false;
        let mut cancel_rename = false;
        let columns = ((ui.available_width() / tile_width).floor() as usize).max(1);
        let rows = self.entries.len().div_ceil(columns);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, tile_height, rows, |ui, visible_rows| {
                for row in visible_rows {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.horizontal(|ui| {
                        for column in 0..columns {
                            let index = row * columns + column;
                            if index >= self.entries.len() {
                                break;
                            }
                            let entry = self.entries[index].clone();
                            let (rect, _) = ui.allocate_exact_size(
                                Vec2::new(tile_width - 2.0, tile_height - 8.0),
                                Sense::hover(),
                            );
                            let hit_rect = compact_grid_item_rect(rect, icon_size);
                            self.selection_item_rects
                                .push((entry.path.clone(), hit_rect));
                            let response = ui.interact(
                                hit_rect,
                                ui.make_persistent_id(("drive_tile", &entry.path)),
                                Sense::click(),
                            );
                            paint_item_background(
                                ui,
                                hit_rect,
                                &response,
                                self.is_selected(&entry.path),
                            );
                            let grouped_start = is_group_start(&self.entries, index, self.grouping);
                            if grouped_start {
                                paint_group_label(ui, rect, &entry, self.grouping);
                            }
                            let content_rect = if grouped_start {
                                Rect::from_min_max(
                                    rect.min + Vec2::new(8.0, 22.0),
                                    rect.max - Vec2::new(2.0, 8.0),
                                )
                            } else {
                                rect.shrink2(Vec2::new(2.0, 8.0))
                            };
                            ui.scope_builder(egui::UiBuilder::new().max_rect(content_rect), |ui| {
                                ui.vertical_centered(|ui| {
                                    draw_item_icon(
                                        ui,
                                        &ctx,
                                        &mut self.icon_cache,
                                        &entry.path,
                                        true,
                                        entry.is_hidden,
                                        icon_size,
                                        true,
                                    );
                                    let (confirm, cancel) = show_entry_name(
                                        ui,
                                        &entry.path,
                                        &entry.name,
                                        rename_target.as_ref(),
                                        &mut self.rename_name,
                                        &mut self.rename_focus_pending,
                                        egui::Align::Center,
                                        [ui.available_width(), 28.0],
                                    );
                                    confirm_rename |= confirm;
                                    cancel_rename |= cancel;
                                    show_drive_usage(ui, &entry, self.convert_size_units);
                                });
                            });
                            if response.secondary_clicked() {
                                context_menu_request = Some(entry.path.clone());
                            } else if response.double_clicked() {
                                self.open_entry(entry.path.clone(), entry.is_dir);
                                return;
                            } else if response.clicked() {
                                self.handle_item_click(entry.path.clone(), ui);
                            }
                        }
                    });
                }
            });
        self.finish_rename_input(confirm_rename, cancel_rename);
        let menu_opened = context_menu_request.is_some();
        if let Some(path) = context_menu_request {
            self.show_item_context_menu(path);
        }
        menu_opened
    }

    pub(crate) fn show_list(&mut self, ui: &mut egui::Ui) -> bool {
        let ctx = ui.ctx().clone();
        let mut context_menu_request = None;
        let rename_target = self.rename_target.clone();
        let mut confirm_rename = false;
        let mut cancel_rename = false;
        let header_width = ui.available_width();
        let header_rect = ui
            .allocate_exact_size(Vec2::new(header_width, 32.0), Sense::hover())
            .0;
        ui.painter()
            .rect_filled(header_rect, 0.0, Color32::from_rgb(24, 28, 38));
        ui.painter().line_segment(
            [header_rect.left_bottom(), header_rect.right_bottom()],
            (1.0, Color32::from_gray(70)),
        );

        let fractions = [0.46, 0.22, 0.16, 0.16];
        let headers = [
            (SortCriterion::Name, "Имя"),
            (SortCriterion::Modified, "Дата изменения"),
            (SortCriterion::FileType, "Тип"),
            (SortCriterion::Weight, "Размер"),
        ];
        let mut x = header_rect.left();
        for (index, (criterion, title)) in headers.iter().enumerate() {
            let width = header_width * fractions[index];
            let rect = Rect::from_min_size(
                egui::pos2(x, header_rect.top()),
                Vec2::new(width, header_rect.height()),
            );
            let response = ui.interact(
                rect,
                ui.make_persistent_id(("list_header", index)),
                Sense::click(),
            );
            if response.hovered() {
                ui.painter()
                    .rect_filled(rect, 0.0, Color32::from_rgb(34, 40, 54));
            }
            let text = (*title).to_owned();
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(8.0, 4.0))),
                |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(text);
                    });
                },
            );
            if self.sort_criterion == *criterion {
                paint_list_sort_arrow(ui, rect, self.sort_direction);
            }
            if index < headers.len() - 1 {
                ui.painter().line_segment(
                    [
                        egui::pos2(rect.right(), rect.top() + 5.0),
                        egui::pos2(rect.right(), rect.bottom() - 5.0),
                    ],
                    (1.0, Color32::from_gray(75)),
                );
            }
            if response.clicked() {
                if self.sort_criterion == *criterion {
                    let direction = match self.sort_direction {
                        SortDirection::Ascending => SortDirection::Descending,
                        SortDirection::Descending => SortDirection::Ascending,
                    };
                    self.set_sort_direction(direction);
                } else {
                    self.set_sort_criterion(*criterion);
                    self.sort_direction = SortDirection::Ascending;
                    self.sort_entries();
                }
            }
            x += width;
        }

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut previous_group = None;
                for entry in self.entries.clone() {
                    let group = group_key(&entry, self.grouping);
                    if self.grouping != GroupingCriterion::None
                        && previous_group.as_ref() != Some(&group)
                    {
                        ui.heading(group_title(&entry, self.grouping));
                        previous_group = Some(group);
                    }
                    let (rect, response) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
                    self.selection_item_rects.push((entry.path.clone(), rect));
                    paint_item_background(ui, rect, &response, self.is_selected(&entry.path));
                    ui.scope_builder(
                        egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(8.0, 2.0))),
                        |ui| {
                            ui.horizontal(|ui| {
                                draw_item_icon(
                                    ui,
                                    &ctx,
                                    &mut self.icon_cache,
                                    &entry.path,
                                    entry.is_dir,
                                    entry.is_hidden,
                                    20.0,
                                    false,
                                );
                                let row_width = rect.width();
                                let name_width = row_width * 0.46 - 28.0;
                                let (confirm, cancel) = show_entry_name(
                                    ui,
                                    &entry.path,
                                    &entry.name,
                                    rename_target.as_ref(),
                                    &mut self.rename_name,
                                    &mut self.rename_focus_pending,
                                    egui::Align::Min,
                                    [name_width.max(40.0), 24.0],
                                );
                                confirm_rename |= confirm;
                                cancel_rename |= cancel;

                                let base_x = rect.left();
                                ui.painter().text(
                                    egui::pos2(base_x + row_width * 0.46 + 8.0, rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    format_modified_time(entry.modified),
                                    egui::FontId::proportional(13.0),
                                    Color32::GRAY,
                                );
                                ui.painter().text(
                                    egui::pos2(base_x + row_width * 0.68 + 8.0, rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    format_file_type(&entry),
                                    egui::FontId::proportional(13.0),
                                    Color32::GRAY,
                                );
                                ui.painter().text(
                                    egui::pos2(base_x + row_width - 8.0, rect.center().y),
                                    egui::Align2::RIGHT_CENTER,
                                    entry
                                        .size
                                        .map(|size| format_size(size, self.convert_size_units))
                                        .unwrap_or_else(|| String::from("-")),
                                    egui::FontId::proportional(13.0),
                                    Color32::GRAY,
                                );
                            });
                        },
                    );
                    if response.secondary_clicked() {
                        context_menu_request = Some(entry.path.clone());
                    } else if response.double_clicked() {
                        self.open_entry(entry.path.clone(), entry.is_dir);
                        break;
                    } else if response.clicked() {
                        self.handle_item_click(entry.path.clone(), ui);
                    }
                }
            });
        self.finish_rename_input(confirm_rename, cancel_rename);
        let menu_opened = context_menu_request.is_some();
        if let Some(path) = context_menu_request {
            self.show_item_context_menu(path);
        }
        menu_opened
    }

    pub(crate) fn show_icon_grid(&mut self, ui: &mut egui::Ui, mode: DisplayMode) -> bool {
        let Some((tile_width, tile_height, icon_size)) = mode.tile_size() else {
            return false;
        };
        let ctx = ui.ctx().clone();
        let mut context_menu_request = None;
        let rename_target = self.rename_target.clone();
        let mut confirm_rename = false;
        let mut cancel_rename = false;
        let columns = ((ui.available_width() / tile_width).floor() as usize).max(1);
        let rows = self.entries.len().div_ceil(columns);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, tile_height, rows, |ui, visible_rows| {
                for row in visible_rows {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.horizontal(|ui| {
                        for column in 0..columns {
                            let index = row * columns + column;
                            if index >= self.entries.len() {
                                break;
                            }
                            let entry = self.entries[index].clone();
                            let (rect, _) = ui.allocate_exact_size(
                                Vec2::new(tile_width - 2.0, tile_height - 8.0),
                                Sense::hover(),
                            );
                            let hit_rect = compact_grid_item_rect(rect, icon_size);
                            self.selection_item_rects
                                .push((entry.path.clone(), hit_rect));
                            let response = ui.interact(
                                hit_rect,
                                ui.make_persistent_id(("folder_tile", &entry.path)),
                                Sense::click(),
                            );
                            paint_item_background(
                                ui,
                                hit_rect,
                                &response,
                                self.is_selected(&entry.path),
                            );
                            let grouped_start = is_group_start(&self.entries, index, self.grouping);
                            if grouped_start {
                                paint_group_label(ui, rect, &entry, self.grouping);
                            }
                            let content_rect = if grouped_start {
                                Rect::from_min_max(
                                    rect.min + Vec2::new(8.0, 22.0),
                                    rect.max - Vec2::new(2.0, 8.0),
                                )
                            } else {
                                rect.shrink2(Vec2::new(2.0, 8.0))
                            };
                            ui.scope_builder(egui::UiBuilder::new().max_rect(content_rect), |ui| {
                                ui.vertical_centered(|ui| {
                                    draw_item_icon(
                                        ui,
                                        &ctx,
                                        &mut self.icon_cache,
                                        &entry.path,
                                        entry.is_dir,
                                        entry.is_hidden,
                                        icon_size,
                                        true,
                                    );
                                    let (confirm, cancel) = show_entry_name(
                                        ui,
                                        &entry.path,
                                        &entry.name,
                                        rename_target.as_ref(),
                                        &mut self.rename_name,
                                        &mut self.rename_focus_pending,
                                        egui::Align::Center,
                                        [ui.available_width(), 32.0],
                                    );
                                    confirm_rename |= confirm;
                                    cancel_rename |= cancel;
                                });
                            });
                            if response.secondary_clicked() {
                                context_menu_request = Some(entry.path.clone());
                            } else if response.double_clicked() {
                                self.open_entry(entry.path.clone(), entry.is_dir);
                                return;
                            } else if response.clicked() {
                                self.handle_item_click(entry.path.clone(), ui);
                            }
                        }
                    });
                }
            });
        self.finish_rename_input(confirm_rename, cancel_rename);
        let menu_opened = context_menu_request.is_some();
        if let Some(path) = context_menu_request {
            self.show_item_context_menu(path);
        }
        menu_opened
    }

    pub(crate) fn show_weight(&mut self, ui: &mut egui::Ui) -> bool {
        let bounds = ui.available_rect_before_wrap();
        let mut context_menu_request = None;
        let rename_target = self.rename_target.clone();
        let mut confirm_rename = false;
        let mut cancel_rename = false;
        ui.painter()
            .rect_filled(bounds, 0.0, Color32::from_rgb(22, 22, 22));
        let layouts = treemap_layout(&self.entries, bounds.shrink(2.0));
        for (index, rect) in layouts {
            let entry = self.entries[index].clone();
            let rect = rect.shrink(2.0);
            self.selection_item_rects.push((entry.path.clone(), rect));
            let is_renaming = rename_target.as_ref() == Some(&entry.path);
            let response = ui.interact(
                rect,
                ui.make_persistent_id(("weight_item", &entry.path)),
                Sense::click(),
            );
            let selected = self.is_selected(&entry.path);
            let fill = if selected {
                Color32::WHITE
            } else if response.hovered() {
                Color32::from_gray(115)
            } else {
                Color32::from_gray(82)
            };
            ui.painter().rect_filled(rect, 0.0, fill);
            if rect.width() >= 90.0
                && rect.height() >= 32.0
                && is_group_start(&self.entries, index, self.grouping)
            {
                ui.painter().with_clip_rect(rect).text(
                    rect.left_top() + Vec2::new(4.0, 3.0),
                    egui::Align2::LEFT_TOP,
                    group_title(&entry, self.grouping),
                    egui::FontId::proportional(10.0),
                    if selected {
                        Color32::BLACK
                    } else {
                        Color32::LIGHT_BLUE
                    },
                );
            }
            if let (Some(used), Some(total)) = (entry.size, entry.total_size) {
                if total > 0 && rect.height() >= 12.0 {
                    let bar_height = 5.0;
                    let bar_bounds = Rect::from_min_size(
                        rect.left_bottom() - Vec2::new(0.0, bar_height),
                        Vec2::new(rect.width(), bar_height),
                    );
                    ui.painter()
                        .rect_filled(bar_bounds, 0.0, Color32::from_gray(35));
                    ui.painter().rect_filled(
                        Rect::from_min_size(
                            bar_bounds.min,
                            Vec2::new(
                                bar_bounds.width() * (used as f32 / total as f32).clamp(0.0, 1.0),
                                bar_height,
                            ),
                        ),
                        0.0,
                        Color32::from_rgb(86, 170, 110),
                    );
                }
            }
            if !is_renaming && rect.width() >= 48.0 && rect.height() >= 24.0 {
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    match (entry.size, entry.total_size) {
                        (Some(used), Some(total)) => {
                            format!(
                                "{} / {}",
                                format_size(used, self.convert_size_units),
                                format_size(total, self.convert_size_units)
                            )
                        }
                        (size, _) => format_size(size.unwrap_or(0), self.convert_size_units),
                    },
                    egui::FontId::proportional(12.0),
                    if selected {
                        Color32::BLACK
                    } else {
                        Color32::WHITE
                    },
                );
            }
            if is_renaming {
                let (confirm, cancel) = ui
                    .scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                        ui.set_clip_rect(bounds);
                        show_entry_name(
                            ui,
                            &entry.path,
                            &entry.name,
                            rename_target.as_ref(),
                            &mut self.rename_name,
                            &mut self.rename_focus_pending,
                            egui::Align::Center,
                            [rect.width().max(80.0), 26.0],
                        )
                    })
                    .inner;
                confirm_rename |= confirm;
                cancel_rename |= cancel;
            } else if rect.width() >= 70.0 && rect.height() >= 42.0 {
                ui.painter().text(
                    rect.center_top() + Vec2::new(0.0, 12.0),
                    egui::Align2::CENTER_CENTER,
                    &entry.name,
                    egui::FontId::proportional(11.0),
                    if selected {
                        Color32::BLACK
                    } else {
                        Color32::WHITE
                    },
                );
            }
            response.clone().on_hover_text(format!(
                "{} · {} · {}",
                if entry.is_dir {
                    "Папка"
                } else {
                    "Файл"
                },
                entry.path.display(),
                match (entry.size, entry.total_size) {
                    (Some(used), Some(total)) => {
                        format!(
                            "{} занято из {}",
                            format_size(used, self.convert_size_units),
                            format_size(total, self.convert_size_units)
                        )
                    }
                    (size, _) => format_size(size.unwrap_or(0), self.convert_size_units),
                }
            ));
            if response.secondary_clicked() {
                context_menu_request = Some(entry.path.clone());
            } else if response.double_clicked() {
                self.open_entry(entry.path.clone(), entry.is_dir);
                return false;
            } else if response.clicked() {
                self.handle_item_click(entry.path.clone(), ui);
            }
        }
        ui.allocate_rect(bounds, Sense::hover());
        self.finish_rename_input(confirm_rename, cancel_rename);
        let menu_opened = context_menu_request.is_some();
        if let Some(path) = context_menu_request {
            self.show_item_context_menu(path);
        }
        menu_opened
    }
}


impl eframe::App for crate::MyApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ctx.set_visuals(egui::Visuals::dark());
        ctx.request_repaint_after(Duration::from_millis(500));
        self.settings_open = self.settings_open_shared.load(Ordering::Relaxed);
        self.file_info_visible = self.file_info_visible_shared.load(Ordering::Relaxed);
        self.convert_size_units = self.convert_size_units_shared.load(Ordering::Relaxed);
        let calculate_folder_sizes = self.calculate_folder_sizes_shared.load(Ordering::Relaxed);
        if calculate_folder_sizes != self.calculate_folder_sizes {
            self.calculate_folder_sizes = calculate_folder_sizes;
            if let Some(folder) = self.folder.clone() {
                self.open_folder(folder);
            }
        }
        self.poll_background_results(&ctx);
        self.process_tab_transfers(&ctx);
        self.sync_focused_tab();
        self.show_settings_window(&ctx);
        let (new_tab, close_tab, next_tab, previous_tab, split_pane, refresh) = ui.input(|input| {
            let shortcut = input.modifiers.ctrl || input.modifiers.command;
            (
                shortcut && input.key_pressed(egui::Key::T),
                shortcut && input.key_pressed(egui::Key::W),
                shortcut && input.key_pressed(egui::Key::Tab) && !input.modifiers.shift,
                shortcut && input.key_pressed(egui::Key::Tab) && input.modifiers.shift,
                shortcut && input.modifiers.shift && input.key_pressed(egui::Key::E),
                input.key_pressed(egui::Key::F5),
            )
        });
        if new_tab {
            self.add_tab(self.focused_pane_id);
        } else if close_tab {
            if let Some(tab_id) = self.selected_tab_in_pane(self.focused_pane_id) {
                self.close_tab(tab_id);
            }
        } else if next_tab || previous_tab {
            self.cycle_focused_tab(previous_tab);
        } else if split_pane {
            self.split_focused_pane_right();
        } else if refresh {
            self.refresh_folder();
        }
        self.handle_file_navigation_keys(ui);
        let (egui_copy, egui_cut, egui_paste) = ui.input(|input| {
            let shortcut = input.modifiers.ctrl || input.modifiers.command;
            (
                shortcut && input.key_pressed(egui::Key::C),
                shortcut && input.key_pressed(egui::Key::X),
                shortcut && input.key_pressed(egui::Key::V),
            )
        });
        let ctrl_down =
            is_windows_key_down(0x11) || is_windows_key_down(0xA2) || is_windows_key_down(0xA3);
        let windows_shortcut_down = is_app_window_active()
            && ctrl_down
            && (is_windows_key_down(0x43)
                || is_windows_key_down(0x58)
                || is_windows_key_down(0x56));
        let (raw_copy, raw_cut, raw_paste) =
            if windows_shortcut_down && !self.clipboard_hotkey_armed {
                (
                    is_windows_key_down(0x43),
                    is_windows_key_down(0x58),
                    is_windows_key_down(0x56),
                )
            } else {
                (false, false, false)
            };
        if windows_shortcut_down {
            self.clipboard_hotkey_armed = true;
        } else {
            self.clipboard_hotkey_armed = false;
        }
        let copy_pressed = egui_copy || raw_copy;
        let cut_pressed = egui_cut || raw_cut;
        let paste_pressed = egui_paste || raw_paste;
        if copy_pressed {
            self.copy_selected_items(false);
        } else if cut_pressed {
            self.copy_selected_items(true);
        } else if paste_pressed {
            self.paste_clipboard_items();
        }
        let ctrl_a = ui.input(|input| input.modifiers.command && input.key_pressed(egui::Key::A));
        let select_all = ui.input(|input| input.modifiers.ctrl && input.key_pressed(egui::Key::A));
        if ctrl_a || select_all {
            self.selected_items = self
                .entries
                .iter()
                .map(|entry| entry.path.clone())
                .collect();
            self.selected = self.selected_items.last().cloned();
            self.selection_anchor = self.selected_items.first().cloned();
        }
        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.clear_selection();
        }
        if ui.input(|input| input.key_pressed(egui::Key::F2)) && self.selected_items.len() == 1 {
            if let Some(path) = self.selected_items.first().cloned() {
                if let Some(file_name) = path.file_name() {
                    self.rename_name = file_name.to_string_lossy().into_owned();
                    self.rename_target = Some(path);
                    self.rename_focus_pending = true;
                }
            }
        }
        let delete_down = is_windows_key_down(0x2E);
        let shift_down =
            is_windows_key_down(0x10) || is_windows_key_down(0xA0) || is_windows_key_down(0xA1);
        let active_window = is_app_window_active();
        if !delete_down {
            self.shift_delete_armed = false;
        }
        let delete_pressed = active_window && delete_down && !self.shift_delete_armed;
        let permanent_delete = shift_down;
        if delete_pressed {
            self.shift_delete_armed = true;
        }
        if delete_pressed && !self.selected_items.is_empty() {
            if permanent_delete {
                #[cfg(windows)]
                if let Err(error) = delete_items_permanently_native(&self.selected_items.clone()) {
                    self.error = Some(error);
                }
                #[cfg(not(windows))]
                for path in self.selected_items.clone() {
                    if path.is_dir() {
                        let _ = std::fs::remove_dir_all(&path);
                    } else {
                        let _ = std::fs::remove_file(&path);
                    }
                }
                self.clear_selection();
                if let Some(folder) = self.folder.clone() {
                    self.open_folder(folder);
                } else {
                    self.request_drive_refresh();
                }
            } else {
                let mut failures = Vec::new();
                let paths: Vec<PathBuf> = self
                    .selected_items
                    .iter()
                    .filter(|path| !is_drive_root(path))
                    .cloned()
                    .collect();
                let rejected_drives = self
                    .selected_items
                    .iter()
                    .filter(|path| is_drive_root(path))
                    .map(|path| format!("{}: нельзя удалить диск", path.display()))
                    .collect::<Vec<_>>();
                failures.extend(rejected_drives);

                #[cfg(windows)]
                if let Err(error) = delete_items_to_recycle_bin(&paths) {
                    failures.push(error);
                }
                #[cfg(not(windows))]
                for path in paths {
                    let result = if path.is_dir() {
                        std::fs::remove_dir_all(&path)
                    } else {
                        std::fs::remove_file(&path)
                    };
                    if let Err(error) = result {
                        failures.push(format!("{}: {error}", path.display()));
                    }
                }
                self.clear_selection();
                if let Some(folder) = self.folder.clone() {
                    self.open_folder(folder);
                } else {
                    self.request_drive_refresh();
                }
                if !failures.is_empty() {
                    self.error = Some(format!("Не удалось удалить:\n{}", failures.join("\n")));
                }
            }
        }
        self.check_folder_changes();
        self.refresh_folder_icon(&ctx);
        self.show_title_bar(ui);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(30, 30, 30))
                    .stroke(egui::Stroke::NONE),
            )
            .show(ui, |ui| {
                let mut available_rect = ui.available_rect_before_wrap();
                if self.layout_move_mode {
                    let toolbar_rect = Rect::from_min_size(
                        available_rect.min,
                        Vec2::new(available_rect.width(), 36.0),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(toolbar_rect), |ui| {
                        egui::Frame::new()
                            .fill(Color32::from_rgb(35, 45, 58))
                            .inner_margin(egui::Margin::symmetric(10, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("Перемещение объектов")
                                            .strong()
                                            .color(Color32::from_rgb(170, 205, 235)),
                                    );
                                    ui.separator();
                                    ui.label("Перетащите панель за ⠿");
                                    let mut restore_index = None;
                                    for (index, object) in
                                        self.inactive_layout_objects.iter().copied().enumerate()
                                    {
                                        if ui
                                            .small_button(format!("＋ {}", object.title()))
                                            .clicked()
                                        {
                                            restore_index = Some(index);
                                        }
                                    }
                                    if let Some(index) = restore_index {
                                        self.layout_objects
                                            .push(self.inactive_layout_objects.remove(index));
                                    }
                                });
                            });
                    });
                    available_rect.min.y += 36.0;
                }
                let visible_objects: Vec<_> = self
                    .layout_objects
                    .iter()
                    .copied()
                    .filter(|object| *object != LayoutObject::FileInfo || self.file_info_visible)
                    .collect();
                let gap_width = 1.0;
                let content_width = (available_rect.width()
                    - gap_width * visible_objects.len().saturating_sub(1) as f32)
                    .max(0.0);
                let info_width = if visible_objects.contains(&LayoutObject::FileInfo) {
                    FILE_INFO_PANEL_WIDTH.min(
                        (available_rect.width() * 0.45)
                            .max(220.0)
                            .min(available_rect.width()),
                    )
                } else {
                    0.0
                };
                let has_page = visible_objects.contains(&LayoutObject::FolderPage);
                let max_sidebar_width =
                    (content_width - info_width - if has_page { 120.0 } else { 0.0 }).max(0.0);
                let sidebar_width = if visible_objects.contains(&LayoutObject::QuickAccess) {
                    self.sidebar_width
                        .clamp(180.0, 500.0)
                        .min(max_sidebar_width)
                } else {
                    0.0
                };
                let page_width = if has_page {
                    (content_width - sidebar_width - info_width).max(0.0)
                } else {
                    0.0
                };
                let sidebar_before_page = self
                    .layout_objects
                    .iter()
                    .position(|object| *object == LayoutObject::QuickAccess)
                    .zip(
                        self.layout_objects
                            .iter()
                            .position(|object| *object == LayoutObject::FolderPage),
                    )
                    .is_none_or(|(sidebar_index, page_index)| sidebar_index < page_index);
                let mut layout_rects = Vec::with_capacity(visible_objects.len());
                let mut next_x = available_rect.min.x;
                for (index, object) in visible_objects.iter().copied().enumerate() {
                    let width = if visible_objects.len() == 1 {
                        content_width
                    } else {
                        match object {
                            LayoutObject::QuickAccess => sidebar_width,
                            LayoutObject::FolderPage => page_width,
                            LayoutObject::FileInfo => info_width,
                        }
                    };
                    let rect = Rect::from_min_max(
                        egui::pos2(next_x, available_rect.min.y),
                        egui::pos2(next_x + width, available_rect.max.y),
                    );
                    layout_rects.push((object, rect));
                    next_x += width;
                    if index + 1 < visible_objects.len() {
                        next_x += gap_width;
                        ui.painter().vline(
                            next_x - gap_width * 0.5,
                            available_rect.top()..=available_rect.bottom(),
                            egui::Stroke::new(1.0, Color32::from_rgb(50, 50, 50)),
                        );
                    }
                }

                let mut sidebar_target = None;
                let mut removed_layout_object = None;
                self.pane_rects.clear();
                self.pane_header_rects.clear();
                self.pane_tab_rects.clear();
                for &(object, rect) in &layout_rects {
                    let content_rect = if self.layout_move_mode {
                        let header_rect = Rect::from_min_max(
                            rect.min,
                            egui::pos2(rect.max.x, (rect.min.y + 32.0).min(rect.max.y)),
                        );
                        let mut delete_object = false;
                        ui.scope_builder(egui::UiBuilder::new().max_rect(header_rect), |ui| {
                            egui::Frame::new()
                                .fill(if self.layout_dragging == Some(object) {
                                    Color32::from_rgb(48, 72, 96)
                                } else {
                                    Color32::from_rgb(40, 40, 40)
                                })
                                .stroke(egui::Stroke::new(1.0, Color32::from_rgb(90, 150, 200)))
                                .inner_margin(egui::Margin::symmetric(6, 2))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (handle_rect, handle_response) = ui
                                            .allocate_exact_size(
                                                Vec2::new(26.0, 24.0),
                                                Sense::drag(),
                                            );
                                        ui.painter().text(
                                            handle_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            "⠿",
                                            egui::FontId::proportional(18.0),
                                            Color32::from_rgb(200, 220, 240),
                                        );
                                        let handle_response =
                                            handle_response.on_hover_text("Перетащить панель");
                                        if handle_response.drag_started() {
                                            self.layout_dragging = Some(object);
                                        }
                                        ui.label(object.title());
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui.small_button("×").clicked() {
                                                    delete_object = true;
                                                }
                                            },
                                        );
                                    });
                                });
                        });
                        if delete_object {
                            removed_layout_object = Some(object);
                        }
                        Rect::from_min_max(header_rect.left_bottom(), rect.max)
                    } else {
                        rect
                    };
                    match object {
                        LayoutObject::QuickAccess => {
                            ui.scope_builder(egui::UiBuilder::new().max_rect(content_rect), |ui| {
                                ui.set_clip_rect(content_rect);
                                sidebar_target = self.show_sidebar(ui);
                            });
                            let resize_x = if sidebar_before_page {
                                rect.right()
                            } else {
                                rect.left()
                            };
                            let resize_rect = Rect::from_min_max(
                                egui::pos2(resize_x - 2.5, available_rect.min.y),
                                egui::pos2(resize_x + 2.5, available_rect.max.y),
                            );
                            let resize_response = ui.interact(
                                resize_rect,
                                ui.make_persistent_id("folder_sidebar_resize"),
                                Sense::drag(),
                            );
                            if resize_response.hovered() || resize_response.dragged() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                            }
                            if resize_response.drag_started() {
                                self.sidebar_resize_pointer_offset = resize_response
                                    .interact_pointer_pos()
                                    .map(|pointer| pointer.x - resize_x);
                            }
                            if resize_response.dragged() {
                                if let (Some(offset), Some(pointer)) = (
                                    self.sidebar_resize_pointer_offset,
                                    resize_response.interact_pointer_pos(),
                                ) {
                                    let boundary = pointer.x - offset;
                                    let width = if sidebar_before_page {
                                        boundary - rect.left()
                                    } else {
                                        rect.right() - boundary
                                    };
                                    self.sidebar_width =
                                        width.clamp(180.0, 500.0).min(max_sidebar_width);
                                }
                            }
                            if resize_response.drag_stopped() {
                                self.sidebar_resize_pointer_offset = None;
                            }
                        }
                        LayoutObject::FolderPage => {
                            let mut panes = std::mem::replace(
                                &mut self.pane_root,
                                PaneNode::leaf(unique_id(), self.active_tab_id),
                            );
                            self.render_pane_tree(ui, &mut panes, content_rect);
                            self.pane_root = panes;
                        }
                        LayoutObject::FileInfo => {
                            ui.scope_builder(egui::UiBuilder::new().max_rect(content_rect), |ui| {
                                self.show_file_info_panel(ui);
                            });
                        }
                    }
                }
                if let Some(object) = removed_layout_object {
                    self.layout_objects.retain(|active| *active != object);
                    self.inactive_layout_objects.push(object);
                    self.layout_dragging = None;
                }
                if let Some(dragged) = self.layout_dragging {
                    if let Some(pointer) = ctx.input(|input| input.pointer.interact_pos()) {
                        if let Some((target_object, target_rect)) =
                            layout_rects.iter().find(|(_, rect)| rect.contains(pointer))
                        {
                            ui.painter().rect_stroke(
                                *target_rect,
                                0.0,
                                egui::Stroke::new(2.0, Color32::from_rgb(100, 170, 220)),
                                egui::StrokeKind::Inside,
                            );
                            if ctx.input(|input| input.pointer.any_released()) {
                                if let Some(from_index) = self
                                    .layout_objects
                                    .iter()
                                    .position(|object| *object == dragged)
                                {
                                    let target_index = self
                                        .layout_objects
                                        .iter()
                                        .position(|object| object == target_object)
                                        .unwrap_or(from_index);
                                    if from_index != target_index {
                                        let moved = self.layout_objects.remove(from_index);
                                        self.layout_objects.insert(target_index, moved);
                                    }
                                }
                                self.layout_dragging = None;
                            } else {
                                ctx.request_repaint();
                            }
                        } else if ctx.input(|input| input.pointer.any_released()) {
                            self.layout_dragging = None;
                        } else {
                            ctx.request_repaint();
                        }
                    }
                }
                if let Some(pointer) = ctx.input(|input| input.pointer.latest_pos()) {
                    if let Some((pane_id, _)) = self
                        .pane_rects
                        .iter()
                        .find(|(_, rect)| rect.contains(pointer))
                    {
                        self.focused_pane_id = *pane_id;
                    }
                }
                if let Some(tab_id) = self.selected_tab_in_pane(self.focused_pane_id) {
                    self.activate_tab(tab_id);
                }
                for action in std::mem::take(&mut self.pending_tab_actions) {
                    match action {
                        TabAction::New(pane_id) => self.add_tab(pane_id),
                        TabAction::Close(tab_id) => self.close_tab(tab_id),
                    }
                }
                if self.close_window_requested {
                    self.close_window_requested = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if let Some(path) = sidebar_target {
                    let shell_path = path.to_string_lossy();
                    if shell_path
                        .eq_ignore_ascii_case("shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}")
                        || shell_path
                            .eq_ignore_ascii_case("shell:::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}")
                    {
                        self.error = open_file_with_default_app(&path).err();
                    } else if !shell_path.starts_with("shell:::") {
                        self.open_folder(path);
                    }
                }
            });

        self.show_resize_handles(ui);
        self.update_dragged_tab_cursor(&ctx);
        ctx.request_repaint_after(Duration::from_millis(16));
    }
}
