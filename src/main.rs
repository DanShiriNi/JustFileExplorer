#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use eframe::egui::{self, Color32, Rect, Sense, Vec2};

const TITLE_BAR_HEIGHT: f32 = 32.0;
const WINDOW_BUTTON_WIDTH: f32 = 32.0;
const RESIZE_BORDER_WIDTH: f32 = 1.0;
const RESIZE_CORNER_SIZE: f32 = 2.0;

struct MyApp;

impl eframe::App for MyApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ctx.set_visuals(egui::Visuals::dark());
        self.show_title_bar(ui);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(30, 30, 30))
                    .stroke(egui::Stroke::NONE)
                    // .inner_margin(24.0),
            )
            .show(ui, |_| {});

        self.show_resize_handles(ui);
    }
}

impl MyApp {
    fn show_resize_handles(&self, ui: &mut egui::Ui) {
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
                Rect::from_min_size(
                    rect.right_top() - Vec2::new(corner_x, 0.0),
                    corner_size,
                ),
                egui::ResizeDirection::NorthEast,
                egui::CursorIcon::ResizeNeSw,
            ),
            (
                "south_west",
                Rect::from_min_size(
                    rect.left_bottom() - Vec2::new(0.0, corner_y),
                    corner_size,
                ),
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
            let response = ui.interact(
                rect,
                egui::Id::unique(("resize_handle", id)),
                Sense::drag(),
            );
            if response.hovered() {
                ui.ctx().set_cursor_icon(cursor);
            }
            if response.drag_started() {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
            }
        }
    }

    fn show_title_bar(&mut self, ui: &mut egui::Ui) {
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
                    let drag_width = (ui.available_width() - WINDOW_BUTTON_WIDTH * 3.0).max(0.0);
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

    fn window_button(
        &self,
        ui: &mut egui::Ui,
        button: WindowButton,
        height: f32,
        on_click: impl FnOnce(),
    ) {
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(WINDOW_BUTTON_WIDTH, height),
            Sense::click(),
        );

        let background = if response.hovered() {
            if button == WindowButton::Close {
                Color32::from_rgb(255, 0, 0)
            } else {
                Color32::from_white_alpha(64)
            }
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, 0.0, background);
        paint_window_icon(ui, rect, button);

        if response.clicked() {
            on_click();
        }
    }

    fn toggle_maximize(ctx: &egui::Context) {
        let is_maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WindowButton {
    Minimize,
    Maximize,
    Close,
}

fn paint_window_icon(ui: &egui::Ui, rect: Rect, button: WindowButton) {
    let (uri, svg) = match button {
        WindowButton::Minimize => (
            "bytes://window-controls/minimize.svg",
            include_bytes!("../assets/window-controls/minimize.svg").as_slice(),
        ),
        WindowButton::Maximize => {
            let maximized = ui.input(|input| input.viewport().maximized.unwrap_or(false));
            if maximized {
                (
                    "bytes://window-controls/maximize-active.svg",
                    include_bytes!("../assets/window-controls/maximize-active.svg").as_slice(),
                )
            } else {
                (
                    "bytes://window-controls/maximize.svg",
                    include_bytes!("../assets/window-controls/maximize.svg").as_slice(),
                )
            }
        }
        WindowButton::Close => (
            "bytes://window-controls/close.svg",
            include_bytes!("../assets/window-controls/close.svg").as_slice(),
        ),
    };

    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(12.0));
    egui::Image::from_bytes(uri, svg)
        .fit_to_exact_size(icon_rect.size())
        .paint_at(ui, icon_rect);
}

fn load_icon() -> egui::IconData {
    let bytes = include_bytes!("../assets/icon.png");
    eframe::icon_data::from_png_bytes(bytes).expect("failed to load application icon")
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([800.0, 600.0])
            .with_decorations(false)
            .with_title("Just File Explorer")
            .with_icon(load_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "Just File Explorer",
        options,
        Box::new(|creation_context| {
            egui_extras::install_image_loaders(&creation_context.egui_ctx);
            Ok(Box::new(MyApp))
        }),
    )
}
