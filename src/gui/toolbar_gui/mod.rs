// Toolbar UI.
use crate::*;

impl crate::MyApp {
    pub(crate) fn show_title_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("title_bar")
            .exact_size(TITLE_BAR_HEIGHT)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(30, 30, 30))
                    .stroke(egui::Stroke::NONE)
                    .inner_margin(0.0),
            )
            .show(ui, |ui| {
                let ctx = ui.ctx().clone();
                let button_height = ui.available_height();
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    let drag_width = (ui.available_width() - WINDOW_BUTTON_WIDTH * 5.0).max(0.0);
                    let (_drag_rect, drag_response) = ui.allocate_exact_size(
                        Vec2::new(drag_width, button_height),
                        Sense::click_and_drag(),
                    );

                    if drag_response.drag_started() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                    if drag_response.double_clicked() {
                        Self::toggle_maximize(&ctx);
                    }

                    let mut layout_move_mode = self.layout_move_mode;
                    self.window_button(ui, WindowButton::Customize, button_height, || {
                        layout_move_mode = !layout_move_mode;
                    });
                    self.layout_move_mode = layout_move_mode;
                    if !self.layout_move_mode {
                        self.layout_dragging = None;
                    }
                    let settings_open_shared = Arc::clone(&self.settings_open_shared);
                    self.window_button(ui, WindowButton::Settings, button_height, move || {
                        settings_open_shared.store(true, Ordering::Relaxed);
                    });
                    self.window_button(ui, WindowButton::Minimize, button_height, || {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    });
                    self.window_button(ui, WindowButton::Maximize, button_height, || {
                        Self::toggle_maximize(&ctx);
                    });
                    self.window_button(ui, WindowButton::Close, button_height, || {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    });
                });
            });
    }

    pub(crate) fn window_button(
        &self,
        ui: &mut egui::Ui,
        button: WindowButton,
        height: f32,
        on_click: impl FnOnce(),
    ) {
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(WINDOW_BUTTON_WIDTH, height), Sense::click());
        if button == WindowButton::Customize {
            response
                .clone()
                .on_hover_text("Включить/выключить перемещение панелей");
        }

        let background = if response.hovered() {
            if button == WindowButton::Close {
                Color32::from_rgb(255, 0, 0)
            } else {
                Color32::from_white_alpha(64)
            }
        } else if button == WindowButton::Customize && self.layout_move_mode {
            Color32::from_rgb(55, 105, 145)
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, 0.0, background);
        paint_window_icon(ui, rect, button);

        if response.clicked() {
            on_click();
        }
    }

    pub(crate) fn toggle_maximize(ctx: &egui::Context) {
        let is_maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
    }
}
