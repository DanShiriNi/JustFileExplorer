#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::SystemTime,
};

use eframe::egui::{self, Color32, Rect, Sense, Vec2};

const TITLE_BAR_HEIGHT: f32 = 32.0;
const WINDOW_BUTTON_WIDTH: f32 = 32.0;
const RESIZE_BORDER_WIDTH: f32 = 1.0;
const RESIZE_CORNER_SIZE: f32 = 2.0;

const PREVIEW_SIZE: Vec2 = Vec2::new(340.0, 250.0);
const MAX_TEXT_PREVIEW_BYTES: usize = 64 * 1024;

#[derive(Default)]
struct MyApp {
    item: Option<FileItem>,
    error: Option<String>,
}

struct FileItem {
    path: PathBuf,
    name: String,
    is_dir: bool,
    size: u64,
    created: Option<SystemTime>,
    modified: Option<SystemTime>,
    child_count: Option<usize>,
    image_resolution: Option<(u32, u32)>,
    text_preview: Option<String>,
    thumbnail: Option<egui::TextureHandle>,
    thumbnail_loaded: bool,
    thumbnail_error: Option<String>,
    media_info: Option<MediaInfo>,
}

#[derive(Default)]
struct MediaInfo {
    duration_seconds: Option<u64>,
    video_resolution: Option<(u32, u32)>,
}

impl eframe::App for MyApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ctx.set_visuals(egui::Visuals::dark());
        self.show_title_bar(ui);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(30, 30, 30))
                    .stroke(egui::Stroke::NONE), // .inner_margin(24.0),
            )
            .show(ui, |ui| {
                let available_size = ui.available_size();
                ui.allocate_ui_with_layout(
                    available_size,
                    egui::Layout::left_to_right(egui::Align::Min),
                    |ui| {
                        let sidebar_size = Vec2::new(190.0, ui.available_height());
                        ui.allocate_ui_with_layout(
                            sidebar_size,
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                egui::Frame::new()
                                    .fill(Color32::from_rgb(38, 38, 38))
                                    .inner_margin(12.0)
                                    .show(ui, |ui| {
                                        ui.set_min_size(sidebar_size - Vec2::splat(24.0));
                                        ui.vertical(|ui| {
                                            ui.heading("Выбор");
                                            ui.add_space(12.0);
                                            if ui.button("Выбрать файл…").clicked() {
                                                if let Some(path) =
                                                    rfd::FileDialog::new().pick_file()
                                                {
                                                    self.open_path(path);
                                                }
                                            }
                                            if ui.button("Выбрать папку…").clicked() {
                                                if let Some(path) =
                                                    rfd::FileDialog::new().pick_folder()
                                                {
                                                    self.open_path(path);
                                                }
                                            }
                                        });
                                    });
                            },
                        );
                        ui.separator();
                        let details_size = Vec2::new(ui.available_width(), ui.available_height());
                        ui.allocate_ui_with_layout(
                            details_size,
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                egui::ScrollArea::vertical()
                                    .auto_shrink([false, false])
                                    .scroll_bar_visibility(
                                        egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                                    )
                                    .show(ui, |ui| {
                                        ui.with_layout(
                                            egui::Layout::top_down(egui::Align::Min),
                                            |ui| self.show_details(ui),
                                        );
                                    });
                            },
                        );
                    },
                );
            });

        self.show_resize_handles(ui);
    }
}

impl MyApp {
    fn open_path(&mut self, path: PathBuf) {
        self.error = None;
        match FileItem::new(path) {
            Ok(item) => self.item = Some(item),
            Err(error) => {
                self.item = None;
                self.error = Some(error);
            }
        }
    }

    fn show_details(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            return;
        }
        let Some(item) = &mut self.item else {
            ui.centered_and_justified(|ui| {
                ui.label(
                    egui::RichText::new("Выберите файл или папку")
                        .size(20.0)
                        .color(Color32::from_gray(155)),
                );
            });
            return;
        };

        ui.heading(&item.name);
        ui.label(
            egui::RichText::new(item.path.display().to_string()).color(Color32::from_gray(160)),
        );
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(8.0);
        ui.heading("Превью");

        if let Some(text) = &item.text_preview {
            egui::Frame::new()
                .fill(Color32::from_rgb(24, 24, 24))
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .max_height(PREVIEW_SIZE.y)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(text)
                                        .monospace()
                                        .color(Color32::from_gray(220)),
                                )
                                .wrap(),
                            );
                        });
                });
        } else {
            item.load_thumbnail(ui.ctx());
            ui.vertical_centered(|ui| {
                if let Some(thumbnail) = &item.thumbnail {
                    ui.add(
                        egui::Image::new(thumbnail)
                            .fit_to_original_size(1.0)
                            .max_size(PREVIEW_SIZE),
                    );
                } else if let Some(error) = &item.thumbnail_error {
                    ui.allocate_exact_size(PREVIEW_SIZE, egui::Sense::hover());
                    ui.colored_label(ui.visuals().error_fg_color, error);
                } else {
                    ui.allocate_exact_size(PREVIEW_SIZE, egui::Sense::hover());
                }
            });
        }

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);
        ui.heading("Сведения");
        detail_row(
            ui,
            "Тип",
            if item.is_dir {
                "Папка"
            } else {
                "Файл"
            },
        );
        detail_row(ui, "Размер", &format_size(item.size));
        detail_row(ui, "Дата создания", &format_time(item.created));
        detail_row(ui, "Дата изменения", &format_time(item.modified));
        if let Some(count) = item.child_count {
            detail_row(ui, "Элементов в папке", &count.to_string());
        }
        if let Some((width, height)) = item.image_resolution {
            detail_row(ui, "Разрешение изображения", &format!("{width} × {height}"));
        }
        if let Some(media) = &item.media_info {
            if let Some(seconds) = media.duration_seconds {
                detail_row(ui, "Длительность", &format_duration(seconds));
            }
            if let Some((width, height)) = media.video_resolution {
                detail_row(ui, "Разрешение", &format!("{width} × {height}"));
            }
        }
    }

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
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(WINDOW_BUTTON_WIDTH, height), Sense::click());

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

impl FileItem {
    fn new(path: PathBuf) -> Result<Self, String> {
        let metadata = fs::metadata(&path)
            .map_err(|error| format!("Не удалось получить сведения о файле: {error}"))?;
        if !metadata.is_file() && !metadata.is_dir() {
            return Err("Выбранный путь не является файлом или папкой.".into());
        }

        let is_dir = metadata.is_dir();
        let (size, child_count) = if is_dir {
            let (size, count) = folder_stats(&path)?;
            (size, Some(count))
        } else {
            (metadata.len(), None)
        };
        let text_preview = if !is_dir && is_text_file(&path) {
            Some(load_text_preview(&path)?)
        } else {
            None
        };
        let media_info = if !is_dir && is_media_file(&path) {
            Some(platform_media_info(&path))
        } else {
            None
        };
        let image_resolution = if !is_dir {
            image::image_dimensions(&path).ok()
        } else {
            None
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());

        Ok(Self {
            path,
            name,
            is_dir,
            size,
            created: metadata.created().ok(),
            modified: metadata.modified().ok(),
            child_count,
            image_resolution,
            text_preview,
            thumbnail: None,
            thumbnail_loaded: false,
            thumbnail_error: None,
            media_info,
        })
    }

    fn load_thumbnail(&mut self, context: &egui::Context) {
        if self.thumbnail_loaded {
            return;
        }
        self.thumbnail_loaded = true;
        match platform_thumbnail(&self.path) {
            Ok(image) => {
                self.thumbnail = Some(context.load_texture(
                    self.path.display().to_string(),
                    image,
                    egui::TextureOptions::LINEAR,
                ));
            }
            Err(error) => self.thumbnail_error = Some(error),
        }
    }
}

fn detail_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(label).color(Color32::from_gray(160)));
        ui.add(egui::Label::new(value).wrap().selectable(true));
    });
    ui.add_space(6.0);
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["Б", "КБ", "МБ", "ГБ", "ТБ"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn format_time(time: Option<SystemTime>) -> String {
    let Some(time) = time else {
        return "Недоступно".into();
    };
    let Ok(since_epoch) = time.duration_since(SystemTime::UNIX_EPOCH) else {
        return "Недоступно".into();
    };
    let days = (since_epoch.as_secs() / 86_400) as i64;
    let seconds = since_epoch.as_secs() % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{day:02}.{month:02}.{year:04} {:02}:{:02}",
        seconds / 3600,
        (seconds % 3600) / 60
    )
}

fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let z = days_since_epoch + 719_468;
    let era = z / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (year, month, day)
}

fn folder_stats(path: &Path) -> Result<(u64, usize), String> {
    let entries =
        fs::read_dir(path).map_err(|error| format!("Не удалось прочитать папку: {error}"))?;
    let mut total_size = 0u64;
    let mut count = 0usize;
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("Не удалось прочитать элемент папки: {error}"))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("Не удалось определить тип элемента: {error}"))?;
        count += 1;
        if file_type.is_file() {
            total_size = total_size.saturating_add(
                entry
                    .metadata()
                    .map_err(|error| format!("Не удалось получить размер элемента: {error}"))?
                    .len(),
            );
        } else if file_type.is_dir() {
            let (nested_size, _) = folder_stats(&entry.path())?;
            total_size = total_size.saturating_add(nested_size);
        }
    }
    Ok((total_size, count))
}

fn is_text_file(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some(
            "txt"
                | "md"
                | "rs"
                | "toml"
                | "json"
                | "yaml"
                | "yml"
                | "xml"
                | "html"
                | "css"
                | "js"
                | "ts"
                | "py"
                | "c"
                | "h"
                | "cpp"
                | "log"
                | "csv"
                | "ini"
                | "conf"
                | "sh"
                | "bat"
                | "ps1"
        )
    )
}

fn is_media_file(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some(
            "mp3"
                | "wav"
                | "flac"
                | "m4a"
                | "aac"
                | "ogg"
                | "wma"
                | "mp4"
                | "mkv"
                | "mov"
                | "avi"
                | "wmv"
                | "webm"
        )
    )
}

fn load_text_preview(path: &Path) -> Result<String, String> {
    let file =
        fs::File::open(path).map_err(|error| format!("Не удалось прочитать файл: {error}"))?;
    let mut bytes = Vec::with_capacity(MAX_TEXT_PREVIEW_BYTES);
    file.take((MAX_TEXT_PREVIEW_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Не удалось прочитать файл: {error}"))?;
    let truncated = bytes.len() > MAX_TEXT_PREVIEW_BYTES;
    bytes.truncate(MAX_TEXT_PREVIEW_BYTES);
    let text = decode_text_bytes(&bytes)?;
    let mut text = text;
    if truncated {
        text.push_str("\n\n… превью ограничено первыми 64 КБ");
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf8_text_without_replacing_characters() {
        let text = decode_text_bytes("Привет, мир!".as_bytes()).unwrap();
        assert_eq!(text, "Привет, мир!");
        assert!(!text.contains('\u{FFFD}'));
    }

    #[test]
    fn decodes_legacy_russian_text_as_windows_1251() {
        let text = decode_text_bytes(&[0xcf, 0xf0, 0xe8, 0xe2, 0xe5, 0xf2]).unwrap();
        assert_eq!(text, "Привет");
        assert!(!text.contains('\u{FFFD}'));
    }
}

fn decode_text_bytes(bytes: &[u8]) -> Result<String, String> {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let wide_chars = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>();
        return Ok(String::from_utf16_lossy(&wide_chars));
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let wide_chars = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>();
        return Ok(String::from_utf16_lossy(&wide_chars));
    }

    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match String::from_utf8(bytes.to_vec()) {
        Ok(text) => Ok(text),
        Err(_) => {
            let (text, had_errors) = encoding_rs::WINDOWS_1251.decode_without_bom_handling(bytes);
            if had_errors {
                Err("Не удалось определить кодировку текстового файла.".into())
            } else {
                Ok(text.into_owned())
            }
        }
    }
}

fn format_duration(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let seconds = seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(windows)]
fn platform_media_info(path: &Path) -> MediaInfo {
    use std::{os::windows::ffi::OsStrExt, time::Duration};

    use windows::{
        core::PCWSTR,
        Win32::{
            Storage::EnhancedStorage::{
                PKEY_Media_Duration, PKEY_Video_FrameHeight, PKEY_Video_FrameWidth,
            },
            System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
            UI::Shell::{IShellItem2, SHCreateItemFromParsingName},
        },
    };

    struct ComApartment(bool);
    impl Drop for ComApartment {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _apartment = ComApartment(initialized.is_ok());
        if initialized.is_err() {
            return MediaInfo::default();
        }
        let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let Ok(item) =
            SHCreateItemFromParsingName::<_, _, IShellItem2>(PCWSTR(wide_path.as_ptr()), None)
        else {
            return MediaInfo::default();
        };
        let duration = item
            .GetProperty(&PKEY_Media_Duration)
            .ok()
            .and_then(|value| u64::try_from(&value).ok())
            .map(|ticks| Duration::from_nanos(ticks.saturating_mul(100)))
            .map(|duration| duration.as_secs());
        let width = item
            .GetProperty(&PKEY_Video_FrameWidth)
            .ok()
            .and_then(|value| u32::try_from(&value).ok());
        let height = item
            .GetProperty(&PKEY_Video_FrameHeight)
            .ok()
            .and_then(|value| u32::try_from(&value).ok());
        MediaInfo {
            duration_seconds: duration,
            video_resolution: width.zip(height),
        }
    }
}

#[cfg(not(windows))]
fn platform_media_info(_path: &Path) -> MediaInfo {
    MediaInfo::default()
}

#[cfg(windows)]
fn platform_thumbnail(path: &Path) -> Result<egui::ColorImage, String> {
    use std::{mem::size_of, os::windows::ffi::OsStrExt};

    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::SIZE,
            Graphics::Gdi::{
                DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO,
                BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
            },
            System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
            UI::Shell::{
                IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY,
                SIIGBF_RESIZETOFIT,
            },
        },
    };

    struct ComApartment(bool);
    impl Drop for ComApartment {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }
    struct Bitmap(windows::Win32::Graphics::Gdi::HBITMAP);
    impl Drop for Bitmap {
        fn drop(&mut self) {
            unsafe {
                let _ = DeleteObject(self.0.into());
            }
        }
    }

    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _apartment = ComApartment(initialized.is_ok());
        let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let shell_item = SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(
            PCWSTR(wide_path.as_ptr()),
            None,
        )
        .map_err(|error| error.to_string())?;
        let size = SIZE { cx: 512, cy: 384 };
        let flags = SIIGBF_RESIZETOFIT;
        let bitmap = shell_item
            .GetImage(size, flags)
            .or_else(|_| shell_item.GetImage(size, flags | SIIGBF_ICONONLY))
            .map_err(|error| error.to_string())?;
        let bitmap = Bitmap(bitmap);
        let mut bitmap_size = BITMAP::default();
        let bitmap_info_size = size_of::<BITMAP>() as i32;
        if GetObjectW(
            bitmap.0.into(),
            bitmap_info_size,
            Some((&mut bitmap_size as *mut BITMAP).cast()),
        ) != bitmap_info_size
            || bitmap_size.bmWidth <= 0
            || bitmap_size.bmHeight <= 0
        {
            return Err("Не удалось определить размер превью Windows.".into());
        }
        let width = bitmap_size.bmWidth as usize;
        let height = bitmap_size.bmHeight as usize;
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: bitmap_size.bmWidth,
                biHeight: -bitmap_size.bmHeight,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; width * height * 4];
        let dc = GetDC(None);
        if dc.is_invalid() {
            return Err("Не удалось получить контекст Windows GDI.".into());
        }
        let copied = GetDIBits(
            dc,
            bitmap.0,
            0,
            height as u32,
            Some(bgra.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = ReleaseDC(None, dc);
        if copied == 0 {
            return Err("Windows не смогла преобразовать превью.".into());
        }
        let alpha_is_empty = bgra.chunks_exact(4).all(|pixel| pixel[3] == 0);
        let mut rgba = Vec::with_capacity(bgra.len());
        for pixel in bgra.chunks_exact(4) {
            rgba.extend_from_slice(&[
                pixel[2],
                pixel[1],
                pixel[0],
                if alpha_is_empty { 255 } else { pixel[3] },
            ]);
        }
        Ok(egui::ColorImage::from_rgba_unmultiplied(
            [width, height],
            &rgba,
        ))
    }
}

#[cfg(not(windows))]
fn platform_thumbnail(_path: &Path) -> Result<egui::ColorImage, String> {
    Err("Системные превью доступны только в Windows.".into())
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
            .with_title("Просмотр файлов"),
        ..Default::default()
    };

    eframe::run_native(
        "Просмотр файлов",
        options,
        Box::new(|creation_context| {
            egui_extras::install_image_loaders(&creation_context.egui_ctx);
            Ok(Box::new(MyApp::default()))
        }),
    )
}
