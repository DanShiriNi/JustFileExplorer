#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use eframe::egui::{self, Color32, Rect, Sense, Vec2};
use std::time::Duration;

const TITLE_BAR_HEIGHT: f32 = 32.0;
const WINDOW_BUTTON_WIDTH: f32 = 32.0;
const RESIZE_BORDER_WIDTH: f32 = 1.0;
const RESIZE_CORNER_SIZE: f32 = 2.0;

struct MyApp;

#[cfg(target_os = "windows")]
unsafe extern "system" {
    fn GetAsyncKeyState(v_key: i32) -> i16;
}

fn is_key_down(v_key: i32) -> bool {
    #[cfg(target_os = "windows")]
    unsafe {
        (GetAsyncKeyState(v_key) as u16 & 0x8000) != 0
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = v_key;
        false
    }
}

fn pressed_key_names() -> Vec<&'static str> {
    #[cfg(target_os = "windows")]
    {
        const KEYS: &[(i32, &str)] = &[
            (0x08, "Backspace"),
            (0x09, "Tab"),
            (0x0D, "Enter"),
            (0x1B, "Esc"),
            (0x20, "Space"),
            (0x21, "Page Up"),
            (0x22, "Page Down"),
            (0x23, "End"),
            (0x24, "Home"),
            (0x25, "Left"),
            (0x26, "Up"),
            (0x27, "Right"),
            (0x28, "Down"),
            (0x2C, "Print Screen"),
            (0x2D, "Insert"),
            (0x2E, "Delete"),
            (0x5B, "Left Win"),
            (0x5C, "Right Win"),
            (0x5D, "Menu"),
            (0x90, "Num Lock"),
            (0x91, "Scroll Lock"),
            (0xA0, "Left Shift"),
            (0xA1, "Right Shift"),
            (0xA2, "Left Ctrl"),
            (0xA3, "Right Ctrl"),
            (0xA4, "Left Alt"),
            (0xA5, "Right Alt"),
            (0x14, "Caps Lock"),
            (0x13, "Pause"),
        ];

        let mut names = Vec::new();
        for &(v_key, name) in KEYS {
            if is_key_down(v_key) {
                names.push(name);
            }
        }

        for v_key in 0x30..=0x39 {
            if is_key_down(v_key) {
                names.push(match v_key {
                    0x30 => "0",
                    0x31 => "1",
                    0x32 => "2",
                    0x33 => "3",
                    0x34 => "4",
                    0x35 => "5",
                    0x36 => "6",
                    0x37 => "7",
                    0x38 => "8",
                    0x39 => "9",
                    _ => unreachable!(),
                });
            }
        }

        for v_key in 0x41..=0x5A {
            if is_key_down(v_key) {
                let name = match v_key {
                    0x41 => "A", 0x42 => "B", 0x43 => "C", 0x44 => "D",
                    0x45 => "E", 0x46 => "F", 0x47 => "G", 0x48 => "H",
                    0x49 => "I", 0x4A => "J", 0x4B => "K", 0x4C => "L",
                    0x4D => "M", 0x4E => "N", 0x4F => "O", 0x50 => "P",
                    0x51 => "Q", 0x52 => "R", 0x53 => "S", 0x54 => "T",
                    0x55 => "U", 0x56 => "V", 0x57 => "W", 0x58 => "X",
                    0x59 => "Y", 0x5A => "Z",
                    _ => unreachable!(),
                };
                names.push(name);
            }
        }

        for v_key in 0x70..=0x87 {
            if is_key_down(v_key) {
                let number = v_key - 0x70 + 1;
                let name: &'static str = match number {
                    1 => "F1", 2 => "F2", 3 => "F3", 4 => "F4",
                    5 => "F5", 6 => "F6", 7 => "F7", 8 => "F8",
                    9 => "F9", 10 => "F10", 11 => "F11", 12 => "F12",
                    13 => "F13", 14 => "F14", 15 => "F15", 16 => "F16",
                    17 => "F17", 18 => "F18", 19 => "F19", 20 => "F20",
                    21 => "F21", 22 => "F22", 23 => "F23", 24 => "F24",
                    _ => unreachable!(),
                };
                names.push(name);
            }
        }

        for &(v_key, name) in &[
            (0x60, "Num 0"), (0x61, "Num 1"), (0x62, "Num 2"),
            (0x63, "Num 3"), (0x64, "Num 4"), (0x65, "Num 5"),
            (0x66, "Num 6"), (0x67, "Num 7"), (0x68, "Num 8"),
            (0x69, "Num 9"), (0x6A, "Num *"), (0x6B, "Num +"),
            (0x6D, "Num -"), (0x6E, "Num ."), (0x6F, "Num /"),
        ] {
            if is_key_down(v_key) {
                names.push(name);
            }
        }

        for &(v_key, name) in &[
            (0xBA, ";"), (0xBB, "="), (0xBC, ","), (0xBD, "-"),
            (0xBE, "."), (0xBF, "/"), (0xC0, "`"), (0xDB, "["),
            (0xDC, "\\"), (0xDD, "]"), (0xDE, "'"),
        ] {
            if is_key_down(v_key) {
                names.push(name);
            }
        }

        names
    }

    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

impl eframe::App for MyApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ctx.set_visuals(egui::Visuals::dark());
        ctx.request_repaint_after(Duration::from_millis(50));
        self.show_title_bar(ui);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(30, 30, 30))
                    .stroke(egui::Stroke::NONE)
            )
            .show(ui, |ui| {
                ui.centered_and_justified(|ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new("Зажатые клавиши")
                                .size(18.0)
                                .strong()
                                .color(Color32::from_rgb(220, 220, 220)),
                        );
                        ui.add_space(16.0);

                        let pressed = pressed_key_names();
                        if pressed.is_empty() {
                            egui::Frame::new()
                                .fill(Color32::from_rgb(45, 45, 45))
                                .inner_margin(egui::Margin::symmetric(18, 12))
                                .corner_radius(8.0)
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new("Клавиши не зажаты")
                                            .size(16.0)
                                            .color(Color32::from_rgb(150, 150, 150)),
                                    );
                                });
                        } else {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                                for name in pressed {
                                    egui::Frame::new()
                                        .fill(Color32::from_rgb(70, 130, 180))
                                        .stroke(egui::Stroke::new(
                                            1.0,
                                            Color32::from_rgb(115, 170, 215),
                                        ))
                                        .inner_margin(egui::Margin::symmetric(14, 10))
                                        .corner_radius(8.0)
                                        .show(ui, |ui| {
                                            ui.label(
                                                egui::RichText::new(name)
                                                    .size(18.0)
                                                    .strong()
                                                    .color(Color32::WHITE),
                                            );
                                        });
                                }
                            });
                        }
                    });
                });
            });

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
            Ok(Box::new(MyApp))
        }),
    )
}
