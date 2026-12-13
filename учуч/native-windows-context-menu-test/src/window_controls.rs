use eframe::egui::{self, Color32, Rect, Sense, Vec2};

const TITLE_BAR_HEIGHT: f32 = 36.0;
const WINDOW_BUTTON_WIDTH: f32 = 58.0;

pub(crate) fn show_title_bar(ui: &mut egui::Ui) {
    egui::Panel::top("title_bar")
        .exact_size(TITLE_BAR_HEIGHT)
        .frame(egui::Frame::new().fill(Color32::BLACK).inner_margin(0.0))
        .show(ui, |ui| {
            let ctx = ui.ctx().clone();
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.horizontal(|ui| {
                let drag_width = (ui.available_width() - WINDOW_BUTTON_WIDTH * 3.0).max(0.0);
                let (_drag_rect, drag_response) = ui.allocate_exact_size(
                    Vec2::new(drag_width, TITLE_BAR_HEIGHT),
                    Sense::click_and_drag(),
                );

                if drag_response.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if drag_response.double_clicked() {
                    toggle_maximize(&ctx);
                }

                window_button(ui, WindowButton::Minimize, || {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                });
                window_button(ui, WindowButton::Maximize, || {
                    toggle_maximize(&ctx);
                });
                window_button(ui, WindowButton::Close, || {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                });
            });
        });
}

fn window_button(ui: &mut egui::Ui, button: WindowButton, on_click: impl FnOnce()) {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(WINDOW_BUTTON_WIDTH, TITLE_BAR_HEIGHT),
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
