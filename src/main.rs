#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use std::{
    collections::{HashMap, HashSet},
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use device_query::{DeviceQuery, DeviceState};
use eframe::egui::{self, Color32, Rect, Sense, Vec2};
use fs2::FileExt;
use serde::{Deserialize, Serialize};

mod context_menu;
mod core;
mod gui;
#[cfg(test)]
mod tests;
pub(crate) use core::app_core::*;
pub(crate) use core::page_core::*;
pub(crate) use gui::*;

const TITLE_BAR_HEIGHT: f32 = 32.0;
const WINDOW_BUTTON_WIDTH: f32 = 48.0;
const RESIZE_BORDER_WIDTH: f32 = 1.0;
const RESIZE_CORNER_SIZE: f32 = 2.0;
const FILE_INFO_PANEL_WIDTH: f32 = 280.0;
const TAB_BAR_HEIGHT: f32 = 38.0;
const IPC_STALE_TIMEOUT_MS: u64 = 5_000;

fn dragged_tab_cursor_image(title: &str) -> egui::CustomCursorImage {
    use std::sync::Arc;

    const WIDTH: usize = 220;
    const HEIGHT: usize = 40;
    const RADIUS: usize = 6;

    let mut bgra = vec![0_u8; WIDTH * HEIGHT * 4];
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let dx = if x < RADIUS {
                RADIUS - x
            } else if x >= WIDTH - RADIUS {
                x - (WIDTH - RADIUS - 1)
            } else {
                0
            };
            let dy = if y < RADIUS {
                RADIUS - y
            } else if y >= HEIGHT - RADIUS {
                y - (HEIGHT - RADIUS - 1)
            } else {
                0
            };
            if dx * dx + dy * dy > RADIUS * RADIUS {
                continue;
            }

            let border = x == 0 || x == WIDTH - 1 || y == 0 || y == HEIGHT - 1;
            let (red, green, blue) = if border { (96, 165, 250) } else { (48, 48, 48) };
            let pixel = (y * WIDTH + x) * 4;
            bgra[pixel..pixel + 4].copy_from_slice(&[blue, green, red, 255]);
        }
    }

    #[cfg(windows)]
    draw_drag_cursor_title(&mut bgra, title);

    let mut rgba = bgra;
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        if pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0 {
            pixel[3] = 255;
        }
    }

    egui::CustomCursorImage {
        rgba: Arc::from(rgba),
        size: [WIDTH as u16, HEIGHT as u16],
        hotspot: [10, 10],
    }
}

#[cfg(windows)]
fn draw_drag_cursor_title(bgra: &mut [u8], title: &str) {
    use std::mem::size_of;
    use windows::core::w;
    use windows::Win32::Foundation::{COLORREF, RECT};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
        SelectObject, SetBkMode, SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DEFAULT_QUALITY, DIB_RGB_COLORS,
        DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_NORMAL,
        OUT_DEFAULT_PRECIS, TRANSPARENT,
    };

    const WIDTH: i32 = 220;
    const HEIGHT: i32 = 40;

    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return;
        }

        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: WIDTH,
                biHeight: -HEIGHT,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return;
        };
        if bits.is_null() {
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            return;
        }

        let previous_bitmap = SelectObject(dc, bitmap.into());
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits.cast::<u8>(), bgra.len());

        let font = CreateFontW(
            -15,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            DEFAULT_QUALITY,
            DEFAULT_PITCH.0 as u32 | FF_DONTCARE.0 as u32,
            w!("Segoe UI"),
        );
        if !font.is_invalid() {
            let previous_font = SelectObject(dc, font.into());
            let _ = SetBkMode(dc, TRANSPARENT);
            let _ = SetTextColor(dc, COLORREF(0x00ff_ffff));
            let mut text: Vec<u16> = title.encode_utf16().collect();
            let mut rect = RECT {
                left: 12,
                top: 0,
                right: WIDTH - 10,
                bottom: HEIGHT,
            };
            let _ = DrawTextW(
                dc,
                &mut text,
                &mut rect,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
            let _ = SelectObject(dc, previous_font);
            let _ = DeleteObject(font.into());
        }

        std::ptr::copy_nonoverlapping(bits.cast::<u8>(), bgra.as_mut_ptr(), bgra.len());
        let _ = SelectObject(dc, previous_bitmap);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
    }
}

fn unique_id() -> u64 {
    static NEXT_ID: AtomicU64 = AtomicU64::new(1);
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    time.rotate_left(19)
        ^ (std::process::id() as u64).rotate_left(7)
        ^ NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

fn contains_px(rect: [i32; 4], point: [i32; 2]) -> bool {
    point[0] >= rect[0] && point[0] <= rect[2] && point[1] >= rect[1] && point[1] <= rect[3]
}

fn spawn_window_with_tab(tab: &TabState) -> std::io::Result<()> {
    let payload = serde_json::to_vec(tab).map_err(std::io::Error::other)?;
    let payload_path =
        std::env::temp_dir().join(format!("eframe_folder_tab_transfer_{}.json", unique_id()));
    let mut payload_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&payload_path)?;
    if let Err(error) = payload_file.write_all(&payload) {
        drop(payload_file);
        let _ = std::fs::remove_file(&payload_path);
        return Err(error);
    }
    drop(payload_file);

    let result = std::env::current_exe().and_then(|executable| {
        Command::new(executable)
            .arg("--tab-transfer")
            .arg(&payload_path)
            .spawn()
            .map(|_| ())
    });
    if result.is_err() {
        let _ = std::fs::remove_file(payload_path);
    }
    result
}

fn transferred_tab_from_args() -> std::io::Result<Option<TabState>> {
    let args: Vec<_> = std::env::args_os().collect();
    let Some(index) = args.iter().position(|arg| arg == "--tab-transfer") else {
        return Ok(None);
    };
    let Some(path) = args.get(index + 1).map(PathBuf::from) else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "не указан файл передаваемой вкладки",
        ));
    };
    let payload = std::fs::read(&path);
    let cleanup = std::fs::remove_file(path);
    let payload = payload?;
    cleanup?;
    serde_json::from_slice(&payload)
        .map(Some)
        .map_err(std::io::Error::other)
}

#[cfg(target_os = "windows")]
unsafe extern "system" {
    fn GetAsyncKeyState(v_key: i32) -> i16;
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(window: isize, process_id: *mut u32) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn IsIconic(window: isize) -> i32;
}

#[cfg(target_os = "windows")]
fn is_windows_key_down(v_key: i32) -> bool {
    unsafe { (GetAsyncKeyState(v_key) as u16 & 0x8000) != 0 }
}

#[cfg(target_os = "windows")]
fn is_app_window_active() -> bool {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground == 0 || IsIconic(foreground) != 0 {
            return false;
        }
        let mut foreground_process = 0;
        GetWindowThreadProcessId(foreground, &mut foreground_process);
        foreground_process == GetCurrentProcessId()
    }
}

#[cfg(not(target_os = "windows"))]
fn is_windows_key_down(v_key: i32) -> bool {
    let _ = v_key;
    false
}

#[cfg(not(target_os = "windows"))]
fn is_app_window_active() -> bool {
    true
}

#[derive(Clone, Serialize, Deserialize)]
struct IpcWindow {
    id: u64,
    rect: [i32; 4],
    updated_at: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct ActiveTabDrag {
    source_window: u64,
    source_pane: u64,
    tab: TabState,
    cursor: [i32; 2],
    updated_at: u64,
}

#[derive(Serialize, Deserialize)]
struct PendingTabTransfer {
    target_window: u64,
    tab: TabState,
    cursor: [i32; 2],
    created_at: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct IpcState {
    windows: Vec<IpcWindow>,
    active_drag: Option<ActiveTabDrag>,
    pending: Vec<PendingTabTransfer>,
}

struct IpcBus {
    file: File,
}

impl IpcBus {
    fn new() -> std::io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(std::env::temp_dir().join("eframe_folder_tabs_ipc.json"))?;
        Ok(Self { file })
    }

    fn with_state<R>(&mut self, f: impl FnOnce(&mut IpcState) -> R) -> std::io::Result<R> {
        self.file.lock_exclusive()?;
        let result = (|| {
            self.file.seek(SeekFrom::Start(0))?;
            let mut bytes = Vec::new();
            self.file.read_to_end(&mut bytes)?;
            let mut state = if bytes.is_empty() {
                IpcState::default()
            } else {
                serde_json::from_slice(&bytes).map_err(std::io::Error::other)?
            };
            let output = f(&mut state);
            let bytes = serde_json::to_vec(&state).map_err(std::io::Error::other)?;
            self.file.set_len(0)?;
            self.file.seek(SeekFrom::Start(0))?;
            self.file.write_all(&bytes)?;
            self.file.flush()?;
            Ok(output)
        })();
        let unlock_result = FileExt::unlock(&self.file);
        match (result, unlock_result) {
            (Ok(output), Ok(())) => Ok(output),
            (Err(error), _) | (Ok(_), Err(error)) => Err(error),
        }
    }
}

struct MyApp {
    tabs: Vec<TabState>,
    pane_root: PaneNode,
    active_tab_id: u64,
    close_window_requested: bool,
    focused_pane_id: u64,
    pane_rects: Vec<(u64, Rect)>,
    pane_header_rects: Vec<(u64, Rect)>,
    pane_tab_rects: Vec<(u64, u64, Rect)>,
    window_id: u64,
    ipc: Option<IpcBus>,
    ipc_error: Option<String>,
    device_state: DeviceState,
    local_tab_drag: Option<u64>,
    active_tab_drag: bool,
    active_drag_tab_id: Option<u64>,
    active_drag_source_pane: Option<u64>,
    active_drag_title: Option<String>,
    drag_cursor_image: Option<(String, egui::CustomCursorImage)>,
    external_tab_drag_pos: Option<egui::Pos2>,
    pending_tab_actions: Vec<TabAction>,
    calibrated_origin_px: [i32; 2],
    folder: Option<PathBuf>,
    navigation_history: Vec<Option<PathBuf>>,
    entries: Vec<FileEntry>,
    drive_entries: Vec<FileEntry>,
    folder_snapshot: Vec<FolderSnapshotEntry>,
    last_folder_check: Instant,
    mode: DisplayMode,
    sort_criterion: SortCriterion,
    sort_direction: SortDirection,
    grouping: GroupingCriterion,
    selected: Option<PathBuf>,
    selected_items: Vec<PathBuf>,
    selection_anchor: Option<PathBuf>,
    selection_drag_start: Option<egui::Pos2>,
    selection_drag_pane_id: Option<u64>,
    selection_item_rects: Vec<(PathBuf, Rect)>,
    clipboard_paths: Vec<PathBuf>,
    clipboard_cut: bool,
    clipboard_hotkey_armed: bool,
    shift_delete_armed: bool,
    rename_target: Option<PathBuf>,
    rename_name: String,
    rename_focus_pending: bool,
    icon_cache: HashMap<(PathBuf, bool), Option<egui::TextureHandle>>,
    media_info_cache: HashMap<PathBuf, MediaInfo>,
    editing_path: bool,
    focus_path_input: bool,
    path_text: String,
    folder_icon_path: Option<PathBuf>,
    folder_icon: Option<egui::TextureHandle>,
    sidebar_icon_cache: HashMap<PathBuf, Option<egui::TextureHandle>>,
    sidebar_expanded: HashMap<String, bool>,
    sidebar_children_cache: HashMap<PathBuf, (Vec<PathBuf>, Instant)>,
    sidebar_children_pending: HashSet<PathBuf>,
    sidebar_icon_pending: HashSet<PathBuf>,
    sidebar_scan_sender: Sender<PathBuf>,
    drive_scan_sender: Sender<()>,
    background_receiver: Receiver<BackgroundResult>,
    drive_scan_pending: bool,
    shell_sender: Sender<ShellTask>,
    sidebar_width: f32,
    sidebar_resize_pointer_offset: Option<f32>,
    layout_objects: Vec<LayoutObject>,
    inactive_layout_objects: Vec<LayoutObject>,
    layout_dragging: Option<LayoutObject>,
    layout_move_mode: bool,
    file_info_visible: bool,
    file_info_visible_shared: Arc<AtomicBool>,
    convert_size_units: bool,
    calculate_folder_sizes: bool,
    settings_open: bool,
    settings_open_shared: Arc<AtomicBool>,
    convert_size_units_shared: Arc<AtomicBool>,
    calculate_folder_sizes_shared: Arc<AtomicBool>,
    close_window_on_last_tab_shared: Arc<AtomicBool>,
    quick_access_folders: Vec<context_menu::QuickAccessFolder>,
    quick_access_loaded: bool,
    wsl_distributions: Vec<String>,
    wsl_distributions_loaded: bool,
    error: Option<String>,
    scan_warnings: Vec<PathBuf>,
}

fn load_icon() -> egui::IconData {
    let bytes = include_bytes!("../assets/icon.png");
    eframe::icon_data::from_png_bytes(bytes).expect("failed to load application icon")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let transferred_tab = transferred_tab_from_args()?;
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
        Box::new(move |creation_context| {
            egui_extras::install_image_loaders(&creation_context.egui_ctx);
            Ok(Box::new(MyApp::new(
                creation_context.egui_ctx.clone(),
                transferred_tab,
            )))
        }),
    )?;
    Ok(())
}
