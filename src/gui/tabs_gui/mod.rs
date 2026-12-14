// Tab bar UI.
use crate::*;

impl crate::MyApp {
    pub(crate) fn update_dragged_tab_cursor(&mut self, ctx: &egui::Context) {
        let Some(title) = self.active_drag_title.as_deref() else {
            ctx.set_cursor_image(None);
            return;
        };
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        if self
            .drag_cursor_image
            .as_ref()
            .is_none_or(|(cached_title, _)| cached_title != title)
        {
            self.drag_cursor_image = Some((title.to_owned(), dragged_tab_cursor_image(title)));
        }
        ctx.set_cursor_image(
            self.drag_cursor_image
                .as_ref()
                .map(|(_, image)| image.clone()),
        );
    }

    pub(crate) fn tab_title(tab: &TabState) -> String {
        tab.folder
            .as_ref()
            .map(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| path.display().to_string())
            })
            .unwrap_or_else(|| "Этот компьютер".to_owned())
    }

    pub(crate) fn render_pane_tree(&mut self, ui: &mut egui::Ui, node: &mut PaneNode, rect: Rect) {
        match node {
            PaneNode::Split {
                id: split_id,
                orientation,
                ratio,
                first,
                second,
            } => match orientation {
                SplitOrientation::Vertical => {
                    let divider_x = rect.min.x + rect.width() * *ratio;
                    let divider = Rect::from_min_max(
                        egui::pos2(divider_x - 3.0, rect.min.y),
                        egui::pos2(divider_x + 3.0, rect.max.y),
                    );
                    let response = ui.interact(
                        divider,
                        ui.make_persistent_id(("pane_divider", *split_id)),
                        Sense::drag(),
                    );
                    if response.hovered() || response.dragged() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    }
                    if let Some(pointer) = response
                        .interact_pointer_pos()
                        .filter(|_| response.dragged())
                    {
                        *ratio =
                            ((pointer.x - rect.min.x) / rect.width().max(1.0)).clamp(0.15, 0.85);
                    }
                    ui.painter().vline(
                        divider_x,
                        rect.top()..=rect.bottom(),
                        egui::Stroke::new(1.0, Color32::from_rgb(55, 55, 55)),
                    );
                    self.render_pane_tree(
                        ui,
                        first,
                        Rect::from_min_max(rect.min, egui::pos2(divider_x - 3.0, rect.max.y)),
                    );
                    self.render_pane_tree(
                        ui,
                        second,
                        Rect::from_min_max(egui::pos2(divider_x + 3.0, rect.min.y), rect.max),
                    );
                }
                SplitOrientation::Horizontal => {
                    let divider_y = rect.min.y + rect.height() * *ratio;
                    let divider = Rect::from_min_max(
                        egui::pos2(rect.min.x, divider_y - 3.0),
                        egui::pos2(rect.max.x, divider_y + 3.0),
                    );
                    let response = ui.interact(
                        divider,
                        ui.make_persistent_id(("pane_divider", *split_id)),
                        Sense::drag(),
                    );
                    if response.hovered() || response.dragged() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                    }
                    if let Some(pointer) = response
                        .interact_pointer_pos()
                        .filter(|_| response.dragged())
                    {
                        *ratio =
                            ((pointer.y - rect.min.y) / rect.height().max(1.0)).clamp(0.15, 0.85);
                    }
                    ui.painter().hline(
                        rect.left()..=rect.right(),
                        divider_y,
                        egui::Stroke::new(1.0, Color32::from_rgb(55, 55, 55)),
                    );
                    self.render_pane_tree(
                        ui,
                        first,
                        Rect::from_min_max(rect.min, egui::pos2(rect.max.x, divider_y - 3.0)),
                    );
                    self.render_pane_tree(
                        ui,
                        second,
                        Rect::from_min_max(egui::pos2(rect.min.x, divider_y + 3.0), rect.max),
                    );
                }
            },
            PaneNode::Leaf {
                id,
                tabs,
                selected_tab,
                display_mode,
            } => {
                self.pane_rects.push((*id, rect));
                let selected = selected_tab
                    .filter(|tab_id| tabs.contains(tab_id))
                    .or_else(|| tabs.first().copied());
                if let Some(tab_id) = selected {
                    *selected_tab = Some(tab_id);
                    self.activate_tab(tab_id);
                }
                self.mode = *display_mode;
                self.refresh_folder_icon(ui.ctx());
                let header_height = TAB_BAR_HEIGHT.min(rect.height());
                let header_rect = Rect::from_min_max(
                    rect.min,
                    egui::pos2(rect.max.x, rect.min.y + header_height),
                );
                self.pane_header_rects.push((*id, header_rect));
                ui.painter()
                    .rect_filled(header_rect, 0.0, Color32::from_rgb(25, 25, 25));
                let tab_ids = tabs.clone();
                let tab_area_rect = Rect::from_min_max(
                    header_rect.min,
                    egui::pos2(header_rect.max.x - 42.0, header_rect.max.y),
                );
                let tab_width = if tab_ids.is_empty() { 0.0 } else { 190.0 };
                ui.push_id(("folder_tab_bar", *id), |ui| {
                    ui.scope_builder(egui::UiBuilder::new().max_rect(tab_area_rect), |ui| {
                        egui::ScrollArea::horizontal()
                            .id_salt(("folder_tabs", *id))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_height(header_height - 6.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                    ui.add_space(2.0);
                                    for tab_id in tab_ids {
                                        let Some(tab) =
                                            self.tabs.iter().find(|tab| tab.id == tab_id)
                                        else {
                                            continue;
                                        };
                                        let width = tab_width;
                                        if width < 24.0 {
                                            break;
                                        }
                                        let tab_height = (header_height - 6.0).max(24.0);
                                        let (tab_rect, tab_response) = ui.allocate_exact_size(
                                            Vec2::new(width, tab_height),
                                            Sense::click_and_drag(),
                                        );
                                        self.pane_tab_rects.push((*id, tab_id, tab_rect));
                                        let is_selected = Some(tab_id) == *selected_tab;
                                        ui.painter().rect_filled(
                                            tab_rect,
                                            egui::CornerRadius::same(5),
                                            if is_selected {
                                                Color32::from_rgb(48, 48, 48)
                                            } else {
                                                Color32::from_rgb(32, 32, 32)
                                            },
                                        );
                                        let show_close = width >= 58.0;
                                        let close_rect = if show_close {
                                            Rect::from_min_max(
                                                egui::pos2(
                                                    tab_rect.max.x - 25.0,
                                                    tab_rect.min.y + 1.0,
                                                ),
                                                egui::pos2(
                                                    tab_rect.max.x - 3.0,
                                                    tab_rect.max.y - 1.0,
                                                ),
                                            )
                                        } else {
                                            Rect::from_min_size(tab_rect.min, Vec2::ZERO)
                                        };
                                        let title_rect = Rect::from_min_max(
                                            tab_rect.min,
                                            egui::pos2(
                                                if show_close {
                                                    close_rect.min.x
                                                } else {
                                                    tab_rect.max.x
                                                },
                                                tab_rect.max.y,
                                            ),
                                        );
                                        ui.painter().text(
                                            title_rect.shrink2(Vec2::new(5.0, 0.0)).left_center(),
                                            egui::Align2::LEFT_CENTER,
                                            Self::tab_title(tab),
                                            egui::FontId::proportional(13.0),
                                            Color32::from_rgb(225, 225, 225),
                                        );
                                        tab_response.clone().on_hover_text(
                                            tab.folder.as_ref().map_or_else(
                                                || "Этот компьютер".to_owned(),
                                                |path| path.display().to_string(),
                                            ),
                                        );
                                        if tab_response.clicked() {
                                            *selected_tab = Some(tab_id);
                                            self.focused_pane_id = *id;
                                            self.activate_tab(tab_id);
                                        }
                                        if tab_response.drag_started() {
                                            self.local_tab_drag = Some(tab_id);
                                        }
                                        if show_close {
                                            let close_response = ui.interact(
                                                close_rect,
                                                ui.make_persistent_id(("close_folder_tab", tab_id)),
                                                Sense::click(),
                                            );
                                            ui.painter().text(
                                                close_rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                "×",
                                                egui::FontId::proportional(16.0),
                                                if close_response.hovered() {
                                                    Color32::WHITE
                                                } else {
                                                    Color32::GRAY
                                                },
                                            );
                                            if close_response.clicked() {
                                                self.pending_tab_actions
                                                    .push(TabAction::Close(tab_id));
                                            }
                                        }
                                    }
                                });
                            });
                    });
                });
                let add_rect = Rect::from_min_max(
                    egui::pos2(
                        (header_rect.max.x - 34.0).max(header_rect.min.x),
                        header_rect.min.y + 3.0,
                    ),
                    egui::pos2(header_rect.max.x - 4.0, header_rect.max.y - 3.0),
                );
                let add_response = ui.interact(
                    add_rect,
                    ui.make_persistent_id(("new_folder_tab", *id)),
                    Sense::click(),
                );
                ui.painter().rect_filled(
                    add_rect,
                    4.0,
                    if add_response.hovered() {
                        Color32::from_rgb(52, 52, 52)
                    } else {
                        Color32::TRANSPARENT
                    },
                );
                ui.painter().text(
                    add_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "+",
                    egui::FontId::proportional(18.0),
                    if add_response.hovered() {
                        Color32::WHITE
                    } else {
                        Color32::LIGHT_GRAY
                    },
                );
                if add_response.clicked() {
                    self.focused_pane_id = *id;
                    self.pending_tab_actions.push(TabAction::New(*id));
                }

                let path_bar_height = 42.0_f32.min((rect.height() - header_height).max(0.0));
                let path_bar_rect = Rect::from_min_max(
                    egui::pos2(rect.min.x, header_rect.max.y),
                    egui::pos2(rect.max.x, header_rect.max.y + path_bar_height),
                );
                ui.push_id(("folder_pane", *id), |ui| {
                    ui.scope_builder(egui::UiBuilder::new().max_rect(path_bar_rect), |ui| {
                        self.show_path_bar(ui, path_bar_rect);
                    });
                    let folder_rect =
                        Rect::from_min_max(egui::pos2(rect.min.x, path_bar_rect.max.y), rect.max);
                    let status_bar_height = 32.0_f32.min(folder_rect.height());
                    let status_bar_rect = Rect::from_min_max(
                        egui::pos2(folder_rect.min.x, folder_rect.max.y - status_bar_height),
                        folder_rect.max,
                    );
                    let folder_content_rect = Rect::from_min_max(
                        folder_rect.min,
                        egui::pos2(folder_rect.max.x, status_bar_rect.min.y),
                    );
                    let left_margin = if self.folder.is_some() { 16.0 } else { 0.0 };
                    let margin_response = (left_margin > 0.0).then(|| {
                        ui.interact(
                            Rect::from_min_max(
                                folder_content_rect.min,
                                folder_content_rect.min
                                    + Vec2::new(left_margin, folder_content_rect.height()),
                            ),
                            ui.make_persistent_id("folder_page_left_margin"),
                            Sense::click(),
                        )
                    });
                    let folder_content_rect = Rect::from_min_max(
                        folder_content_rect.min + Vec2::new(left_margin, 0.0),
                        folder_content_rect.max,
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(folder_content_rect), |ui| {
                        egui::ScrollArea::horizontal()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width().max(640.0));
                                self.show_folder_page(ui, *id);
                            });
                    });
                    ui.scope_builder(egui::UiBuilder::new().max_rect(status_bar_rect), |ui| {
                        self.show_status_bar(ui)
                    });
                    *display_mode = self.mode;
                    if margin_response.is_some_and(|response| response.secondary_clicked()) {
                        let background = self.folder.clone().unwrap_or_else(|| {
                            PathBuf::from("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}")
                        });
                        self.show_folder_background_context_menu(background);
                    }
                });
                self.sync_active_tab();
                if self.active_tab_drag {
                    let pointer = self
                        .external_tab_drag_pos
                        .or_else(|| ui.ctx().input(|input| input.pointer.latest_pos()));
                    if let Some(pointer) = pointer.filter(|pointer| rect.contains(*pointer)) {
                        if header_rect.contains(pointer) && tab_area_rect.contains(pointer) {
                            if let Some(dragged_tab_id) = self.active_drag_tab_id {
                                let target_tabs: Vec<_> = self
                                    .pane_tab_rects
                                    .iter()
                                    .filter(|(pane_id, tab_id, _)| {
                                        *pane_id == *id && *tab_id != dragged_tab_id
                                    })
                                    .collect();
                                let insertion_index = if self.active_drag_source_pane == Some(*id) {
                                    Self::tab_insertion_index(
                                        &self.pane_tab_rects,
                                        *id,
                                        dragged_tab_id,
                                        pointer.x,
                                    )
                                } else {
                                    target_tabs.len()
                                };
                                let placeholder_x = target_tabs.get(insertion_index).map_or_else(
                                    || {
                                        target_tabs
                                            .last()
                                            .map_or(tab_area_rect.left() + 2.0, |(_, _, rect)| {
                                                rect.right()
                                            })
                                    },
                                    |(_, _, rect)| rect.left(),
                                );
                                let placeholder_rect = Rect::from_min_size(
                                    egui::pos2(placeholder_x, header_rect.top() + 3.0),
                                    Vec2::new(190.0, (header_rect.height() - 6.0).max(24.0)),
                                );
                                let painter = ui.painter().with_clip_rect(tab_area_rect);
                                painter.rect_filled(
                                    placeholder_rect,
                                    egui::CornerRadius::same(5),
                                    Color32::from_rgba_unmultiplied(59, 130, 246, 80),
                                );
                                painter.rect_stroke(
                                    placeholder_rect,
                                    egui::CornerRadius::same(5),
                                    egui::Stroke::new(2.0, Color32::from_rgb(96, 165, 250)),
                                    egui::StrokeKind::Inside,
                                );
                                let title = self
                                    .tabs
                                    .iter()
                                    .find(|tab| tab.id == dragged_tab_id)
                                    .map_or_else(|| "Переместить сюда".to_owned(), Self::tab_title);
                                painter.text(
                                    placeholder_rect.shrink2(Vec2::new(8.0, 0.0)).left_center(),
                                    egui::Align2::LEFT_CENTER,
                                    title,
                                    egui::FontId::proportional(13.0),
                                    Color32::WHITE,
                                );
                            }
                        } else if !header_rect.contains(pointer) {
                            ui.painter().rect(
                                rect,
                                egui::CornerRadius::same(3),
                                Color32::from_rgba_unmultiplied(59, 130, 246, 30),
                                egui::Stroke::new(2.0, Color32::from_rgb(96, 165, 250)),
                                egui::StrokeKind::Inside,
                            );
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "Разделить экран",
                                egui::FontId::proportional(15.0),
                                Color32::WHITE,
                            );
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn process_tab_transfers(&mut self, ctx: &egui::Context) {
        let local_drag = self.local_tab_drag;
        if local_drag.is_some() {
            self.sync_active_tab();
        }
        let Some(ipc) = &mut self.ipc else {
            return;
        };
        let mouse = self.device_state.get_mouse();
        let cursor = [mouse.coords.0, mouse.coords.1];
        let mouse_down = mouse.button_pressed.iter().any(|pressed| *pressed);
        let ppp = ctx.pixels_per_point();
        let inner = ctx.input(|input| input.viewport().inner_rect);
        let size = inner.map_or(Vec2::ZERO, |rect| rect.size());
        if let Some(local_pos) = ctx
            .input(|input| input.pointer.latest_pos())
            .filter(|pos| ctx.viewport_rect().contains(*pos))
        {
            self.calibrated_origin_px = [
                cursor[0] - (local_pos.x * ppp).round() as i32,
                cursor[1] - (local_pos.y * ppp).round() as i32,
            ];
        }
        let window_rect = [
            self.calibrated_origin_px[0],
            self.calibrated_origin_px[1],
            self.calibrated_origin_px[0] + (size.x * ppp).round() as i32,
            self.calibrated_origin_px[1] + (size.y * ppp).round() as i32,
        ];
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let my_id = self.window_id;
        let local_tab =
            local_drag.and_then(|id| self.tabs.iter().find(|tab| tab.id == id).cloned());
        let source_pane = local_drag.and_then(|id| self.pane_root.pane_for_tab(id));
        let mut delivered = Vec::new();
        let mut remove_local = None;
        let mut local_drop = None;
        let mut detached_tab = None;
        let mut external_drag_pos = None;
        let mut drag_is_active = false;
        let mut active_drag_info = None;
        let state_result =
            ipc.with_state(|state| {
                state
                    .windows
                    .retain(|window| now.saturating_sub(window.updated_at) < IPC_STALE_TIMEOUT_MS);
                if let Some(window) = state.windows.iter_mut().find(|window| window.id == my_id) {
                    window.rect = window_rect;
                    window.updated_at = now;
                } else {
                    state.windows.push(IpcWindow {
                        id: my_id,
                        rect: window_rect,
                        updated_at: now,
                    });
                }
                state
                    .pending
                    .retain(|transfer| now.saturating_sub(transfer.created_at) < 30_000);
                let mut index = 0;
                while index < state.pending.len() {
                    if state.pending[index].target_window == my_id {
                        delivered.push(state.pending.remove(index));
                    } else {
                        index += 1;
                    }
                }

                if let (Some(tab), Some(pane_id)) = (local_tab.clone(), source_pane) {
                    if state
                        .active_drag
                        .as_ref()
                        .is_none_or(|drag| drag.source_window == my_id)
                    {
                        if mouse_down {
                            state.active_drag = Some(ActiveTabDrag {
                                source_window: my_id,
                                source_pane: pane_id,
                                tab,
                                cursor,
                                updated_at: now,
                            });
                        }
                    }
                }
                if let Some(drag) = state.active_drag.clone() {
                    if drag.source_window == my_id {
                        if mouse_down {
                            if let Some(active) = &mut state.active_drag {
                                active.cursor = cursor;
                                active.updated_at = now;
                            }
                            external_drag_pos = Some(egui::pos2(
                                (cursor[0] - window_rect[0]) as f32 / ppp,
                                (cursor[1] - window_rect[1]) as f32 / ppp,
                            ));
                        } else {
                            state.active_drag = None;
                            if let Some(target) = state.windows.iter().find(|window| {
                                window.id != my_id && contains_px(window.rect, cursor)
                            }) {
                                state.pending.push(PendingTabTransfer {
                                    target_window: target.id,
                                    tab: drag.tab.clone(),
                                    cursor,
                                    created_at: now,
                                });
                                remove_local = Some(drag.tab.id);
                            } else if contains_px(window_rect, cursor) {
                                let local = egui::pos2(
                                    (cursor[0] - window_rect[0]) as f32 / ppp,
                                    (cursor[1] - window_rect[1]) as f32 / ppp,
                                );
                                local_drop = Some((drag.tab.id, drag.source_pane, local));
                            } else {
                                detached_tab = Some(drag.tab);
                            }
                        }
                    } else if now.saturating_sub(drag.updated_at) > IPC_STALE_TIMEOUT_MS {
                        state.active_drag = None;
                    } else {
                        external_drag_pos = Some(egui::pos2(
                            (drag.cursor[0] - window_rect[0]) as f32 / ppp,
                            (drag.cursor[1] - window_rect[1]) as f32 / ppp,
                        ));
                    }
                }
                drag_is_active = state.active_drag.is_some();
                active_drag_info = state
                    .active_drag
                    .as_ref()
                    .map(|drag| (drag.tab.id, drag.source_pane, Self::tab_title(&drag.tab)));
            });
        if let Err(error) = state_result {
            self.ipc_error = Some(format!("Ошибка IPC вкладок: {error}"));
            return;
        }
        self.ipc_error = None;
        if !mouse_down {
            self.local_tab_drag = None;
        }
        self.active_tab_drag = drag_is_active;
        self.active_drag_tab_id = active_drag_info.as_ref().map(|(tab_id, _, _)| *tab_id);
        self.active_drag_source_pane = active_drag_info.as_ref().map(|(_, pane_id, _)| *pane_id);
        self.active_drag_title = active_drag_info.map(|(_, _, title)| title);
        self.external_tab_drag_pos = external_drag_pos;

        if let Some(tab_id) = remove_local {
            self.remove_transferred_tab(tab_id);
        }
        if let Some(tab) = detached_tab {
            match spawn_window_with_tab(&tab) {
                Ok(()) => self.remove_transferred_tab(tab.id),
                Err(error) => {
                    self.ipc_error =
                        Some(format!("Не удалось открыть вкладку в новом окне: {error}"));
                }
            }
        }
        if let Some((tab_id, source_pane, local_pos)) = local_drop {
            if let Some(pane_id) = self
                .pane_header_rects
                .iter()
                .find(|(_, rect)| rect.contains(local_pos))
                .map(|(pane_id, _)| *pane_id)
            {
                if pane_id == source_pane {
                    let insertion_index = Self::tab_insertion_index(
                        &self.pane_tab_rects,
                        pane_id,
                        tab_id,
                        local_pos.x,
                    );
                    self.reorder_tab_in_pane(pane_id, tab_id, insertion_index);
                } else {
                    self.move_tab_to_pane(tab_id, pane_id);
                }
            } else if let Some((pane_id, rect)) = self
                .pane_rects
                .iter()
                .find(|(_, rect)| rect.contains(local_pos))
                .copied()
            {
                self.split_tab_into_pane(tab_id, pane_id, rect, local_pos);
            }
        }
        for transfer in delivered {
            if self.tabs.iter().any(|tab| tab.id == transfer.tab.id) {
                continue;
            }
            let local = egui::pos2(
                (transfer.cursor[0] - window_rect[0]) as f32 / ppp,
                (transfer.cursor[1] - window_rect[1]) as f32 / ppp,
            );
            let target = self
                .pane_header_rects
                .iter()
                .find(|(_, rect)| rect.contains(local))
                .map(|(pane_id, _)| (*pane_id, true))
                .or_else(|| {
                    self.pane_rects
                        .iter()
                        .find(|(_, rect)| rect.contains(local))
                        .map(|(pane_id, _)| (*pane_id, false))
                })
                .or_else(|| {
                    self.pane_root
                        .first_leaf_id()
                        .map(|pane_id| (pane_id, true))
                });
            if let Some((pane_id, on_header)) = target {
                let tab_id = transfer.tab.id;
                self.tabs.push(transfer.tab);
                if on_header {
                    self.pane_root.add_tab(pane_id, tab_id);
                    self.focused_pane_id = pane_id;
                    self.activate_tab(tab_id);
                } else if let Some(rect) = self
                    .pane_rects
                    .iter()
                    .find(|(id, _)| *id == pane_id)
                    .map(|(_, rect)| *rect)
                {
                    self.split_tab_into_pane(tab_id, pane_id, rect, local);
                }
            }
        }
    }

    pub(crate) fn remove_transferred_tab(&mut self, tab_id: u64) {
        self.sync_active_tab();
        let was_active = self.active_tab_id == tab_id;
        let was_focused = self.pane_root.pane_for_tab(tab_id) == Some(self.focused_pane_id);
        self.pane_root.remove_tab(tab_id);
        self.tabs.retain(|tab| tab.id != tab_id);
        if self.tabs.is_empty() {
            let replacement = TabState::this_computer();
            self.active_tab_id = replacement.id;
            self.tabs.push(replacement);
            self.pane_root = PaneNode::leaf(unique_id(), self.active_tab_id);
            self.show_this_computer_without_history();
        } else if was_active || was_focused {
            let next = self
                .selected_tab_in_pane(self.focused_pane_id)
                .or_else(|| {
                    self.pane_root
                        .first_leaf_id()
                        .and_then(|pane| self.selected_tab_in_pane(pane))
                })
                .unwrap_or(self.tabs[0].id);
            self.focused_pane_id = self
                .pane_root
                .pane_for_tab(next)
                .unwrap_or(self.focused_pane_id);
            self.activate_tab(next);
        }
    }

    pub(crate) fn show_resize_handles(&self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        let border_x = RESIZE_BORDER_WIDTH.min(rect.width());
        let border_y = RESIZE_BORDER_WIDTH.min(rect.height());
        let corner_x = RESIZE_CORNER_SIZE.min(rect.width() * 0.5);
        let corner_y = RESIZE_CORNER_SIZE.min(rect.height() * 0.5);
        let corner_size = Vec2::new(corner_x, corner_y);

        let handles = [
            (
                "north",
                Rect::from_min_max(
                    rect.min + Vec2::new(corner_x, 0.0),
                    rect.right_top() + Vec2::new(-corner_x, border_y),
                ),
                egui::ResizeDirection::North,
                egui::CursorIcon::ResizeVertical,
            ),
            (
                "south",
                Rect::from_min_max(
                    rect.left_bottom() + Vec2::new(corner_x, -border_y),
                    rect.max - Vec2::new(corner_x, 0.0),
                ),
                egui::ResizeDirection::South,
                egui::CursorIcon::ResizeVertical,
            ),
            (
                "west",
                Rect::from_min_max(
                    rect.min + Vec2::new(0.0, corner_y),
                    rect.left_bottom() + Vec2::new(border_x, -corner_y),
                ),
                egui::ResizeDirection::West,
                egui::CursorIcon::ResizeHorizontal,
            ),
            (
                "east",
                Rect::from_min_max(
                    rect.right_top() + Vec2::new(-border_x, corner_y),
                    rect.max - Vec2::new(0.0, corner_y),
                ),
                egui::ResizeDirection::East,
                egui::CursorIcon::ResizeHorizontal,
            ),
            (
                "north_west",
                Rect::from_min_size(rect.min, corner_size),
                egui::ResizeDirection::NorthWest,
                egui::CursorIcon::ResizeNwSe,
            ),
            (
                "north_east",
                Rect::from_min_size(rect.right_top() - Vec2::new(corner_x, 0.0), corner_size),
                egui::ResizeDirection::NorthEast,
                egui::CursorIcon::ResizeNeSw,
            ),
            (
                "south_west",
                Rect::from_min_size(rect.left_bottom() - Vec2::new(0.0, corner_y), corner_size),
                egui::ResizeDirection::SouthWest,
                egui::CursorIcon::ResizeNeSw,
            ),
            (
                "south_east",
                Rect::from_min_size(rect.max - corner_size, corner_size),
                egui::ResizeDirection::SouthEast,
                egui::CursorIcon::ResizeNwSe,
            ),
        ];

        for (id, rect, direction, cursor) in handles {
            let response =
                ui.interact(rect, egui::Id::unique(("resize_handle", id)), Sense::drag());
            if response.hovered() {
                ui.ctx().set_cursor_icon(cursor);
            }
            if response.drag_started() {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
            }
        }
    }
}
