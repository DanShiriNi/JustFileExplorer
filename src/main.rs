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

#[derive(Clone)]
struct FileEntry {
    path: PathBuf,
    name: String,
    size: Option<u64>,
    total_size: Option<u64>,
    created: Option<SystemTime>,
    modified: Option<SystemTime>,
    is_dir: bool,
    is_hidden: bool,
}

#[derive(Clone, Default)]
struct MediaInfo {
    duration_seconds: Option<u64>,
    video_resolution: Option<(u32, u32)>,
    video_frame_rate: Option<f64>,
    audio_bitrate_kbps: Option<u64>,
    video_bitrate_kbps: Option<u64>,
}

enum BackgroundResult {
    Drives(Vec<FileEntry>),
    SidebarChildren(PathBuf, Vec<PathBuf>),
    SidebarIcon(PathBuf, Option<egui::ColorImage>),
    QuickAccess(Result<Vec<context_menu::QuickAccessFolder>, String>),
}

enum ShellTask {
    SidebarIcon(PathBuf),
    QuickAccess,
}

#[derive(PartialEq, Eq)]
struct FolderSnapshotEntry {
    path: PathBuf,
    is_dir: bool,
    modified: Option<SystemTime>,
    len: u64,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SortCriterion {
    #[default]
    Name,
    Created,
    Modified,
    FileType,
    Weight,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum GroupingCriterion {
    #[default]
    None,
    Name,
    FileType,
    Weight,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SortDirection {
    #[default]
    Ascending,
    Descending,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum DisplayMode {
    #[default]
    List,
    SmallIcons,
    MediumIcons,
    LargeIcons,
    HugeIcons,
    Weight,
}

impl DisplayMode {
    fn tile_size(self) -> Option<(f32, f32, f32)> {
        match self {
            Self::List | Self::Weight => None,
            Self::SmallIcons => Some((132.0, 124.0, 48.0)),
            Self::MediumIcons => Some((180.0, 160.0, 80.0)),
            Self::LargeIcons => Some((230.0, 200.0, 128.0)),
            Self::HugeIcons => Some((280.0, 260.0, 240.0)),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct TabState {
    id: u64,
    folder: Option<PathBuf>,
    navigation_history: Vec<Option<PathBuf>>,
    #[serde(default)]
    selected_items: Vec<PathBuf>,
    #[serde(default)]
    selected_path: Option<PathBuf>,
    #[serde(default)]
    selection_anchor: Option<PathBuf>,
    #[serde(default)]
    path_text: String,
    #[serde(default)]
    editing_path: bool,
    #[serde(default)]
    focus_path_input: bool,
}

impl TabState {
    fn this_computer() -> Self {
        Self {
            id: unique_id(),
            folder: None,
            navigation_history: Vec::new(),
            selected_items: Vec::new(),
            selected_path: None,
            selection_anchor: None,
            path_text: String::new(),
            editing_path: false,
            focus_path_input: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SplitOrientation {
    Vertical,
    Horizontal,
}

enum TabAction {
    New(u64),
    Close(u64),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LayoutObject {
    QuickAccess,
    FolderPage,
    FileInfo,
}

impl LayoutObject {
    fn title(self) -> &'static str {
        match self {
            Self::QuickAccess => "Быстрый доступ",
            Self::FolderPage => "Страница текущего пути",
            Self::FileInfo => "Информация о файле/папке",
        }
    }
}

enum PaneNode {
    Leaf {
        id: u64,
        tabs: Vec<u64>,
        selected_tab: Option<u64>,
        display_mode: DisplayMode,
    },
    Split {
        id: u64,
        orientation: SplitOrientation,
        ratio: f32,
        first: Box<PaneNode>,
        second: Box<PaneNode>,
    },
}

impl PaneNode {
    fn leaf(id: u64, tab_id: u64) -> Self {
        Self::Leaf {
            id,
            tabs: vec![tab_id],
            selected_tab: Some(tab_id),
            display_mode: DisplayMode::default(),
        }
    }

    fn first_leaf_id(&self) -> Option<u64> {
        match self {
            Self::Leaf { id, .. } => Some(*id),
            Self::Split { first, second, .. } => {
                first.first_leaf_id().or_else(|| second.first_leaf_id())
            }
        }
    }

    fn tab_count_in_pane(&self, pane_id: u64) -> Option<usize> {
        match self {
            Self::Leaf { id, tabs, .. } if *id == pane_id => Some(tabs.len()),
            Self::Leaf { .. } => None,
            Self::Split { first, second, .. } => first
                .tab_count_in_pane(pane_id)
                .or_else(|| second.tab_count_in_pane(pane_id)),
        }
    }

    fn pane_for_tab(&self, tab_id: u64) -> Option<u64> {
        match self {
            Self::Leaf { id, tabs, .. } if tabs.contains(&tab_id) => Some(*id),
            Self::Leaf { .. } => None,
            Self::Split { first, second, .. } => first
                .pane_for_tab(tab_id)
                .or_else(|| second.pane_for_tab(tab_id)),
        }
    }

    fn remove_tab(&mut self, tab_id: u64) {
        match self {
            Self::Leaf {
                tabs, selected_tab, ..
            } => {
                tabs.retain(|id| *id != tab_id);
                if *selected_tab == Some(tab_id) {
                    *selected_tab = tabs.first().copied();
                }
            }
            Self::Split { first, second, .. } => {
                first.remove_tab(tab_id);
                second.remove_tab(tab_id);
                match (first.is_empty(), second.is_empty()) {
                    (true, true) => {}
                    (true, false) => *self = (**second).take(),
                    (false, true) => *self = (**first).take(),
                    (false, false) => {}
                }
            }
        }
    }

    fn is_empty(&self) -> bool {
        match self {
            Self::Leaf { tabs, .. } => tabs.is_empty(),
            Self::Split { first, second, .. } => first.is_empty() && second.is_empty(),
        }
    }

    fn take(&mut self) -> Self {
        std::mem::replace(
            self,
            Self::Leaf {
                id: 0,
                tabs: Vec::new(),
                selected_tab: None,
                display_mode: DisplayMode::default(),
            },
        )
    }

    fn add_tab(&mut self, pane_id: u64, tab_id: u64) -> bool {
        match self {
            Self::Leaf {
                id,
                tabs,
                selected_tab,
                ..
            } if *id == pane_id => {
                if !tabs.contains(&tab_id) {
                    tabs.push(tab_id);
                }
                *selected_tab = Some(tab_id);
                true
            }
            Self::Leaf { .. } => false,
            Self::Split { first, second, .. } => {
                first.add_tab(pane_id, tab_id) || second.add_tab(pane_id, tab_id)
            }
        }
    }

    fn reorder_tab(&mut self, pane_id: u64, tab_id: u64, index: usize) -> bool {
        match self {
            Self::Leaf { id, tabs, .. } if *id == pane_id => {
                let Some(current_index) = tabs.iter().position(|id| *id == tab_id) else {
                    return false;
                };
                let tab = tabs.remove(current_index);
                tabs.insert(index.min(tabs.len()), tab);
                true
            }
            Self::Leaf { .. } => false,
            Self::Split { first, second, .. } => {
                first.reorder_tab(pane_id, tab_id, index)
                    || second.reorder_tab(pane_id, tab_id, index)
            }
        }
    }

    fn select_tab(&mut self, pane_id: u64, tab_id: u64) {
        match self {
            Self::Leaf {
                id,
                tabs,
                selected_tab,
                ..
            } => {
                if *id == pane_id && tabs.contains(&tab_id) {
                    *selected_tab = Some(tab_id);
                }
            }
            Self::Split { first, second, .. } => {
                first.select_tab(pane_id, tab_id);
                second.select_tab(pane_id, tab_id);
            }
        }
    }

    fn split_with_tab(
        &mut self,
        target_pane: u64,
        new_pane: u64,
        tab_id: u64,
        orientation: SplitOrientation,
        before: bool,
    ) -> bool {
        match self {
            Self::Leaf { id, .. } if *id == target_pane => {
                let old = self.take();
                let new_leaf = Self::leaf(new_pane, tab_id);
                *self = if before {
                    Self::Split {
                        id: unique_id(),
                        orientation,
                        ratio: 0.5,
                        first: Box::new(new_leaf),
                        second: Box::new(old),
                    }
                } else {
                    Self::Split {
                        id: unique_id(),
                        orientation,
                        ratio: 0.5,
                        first: Box::new(old),
                        second: Box::new(new_leaf),
                    }
                };
                true
            }
            Self::Leaf { .. } => false,
            Self::Split { first, second, .. } => {
                first.split_with_tab(target_pane, new_pane, tab_id, orientation, before)
                    || second.split_with_tab(target_pane, new_pane, tab_id, orientation, before)
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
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

impl MyApp {
    fn new(ctx: egui::Context, transferred_tab: Option<TabState>) -> Self {
        let (background_sender, background_receiver) = mpsc::channel::<BackgroundResult>();
        let (drive_scan_sender, drive_scan_receiver) = mpsc::channel::<()>();
        let (sidebar_scan_sender, sidebar_scan_receiver) = mpsc::channel::<PathBuf>();
        let (shell_sender, shell_receiver) = mpsc::channel::<ShellTask>();

        let drive_results = background_sender.clone();
        let drive_ctx = ctx.clone();
        thread::spawn(move || {
            while drive_scan_receiver.recv().is_ok() {
                if drive_results
                    .send(BackgroundResult::Drives(start_page_entries()))
                    .is_err()
                {
                    break;
                }
                drive_ctx.request_repaint();
            }
        });

        let sidebar_results = background_sender.clone();
        let sidebar_ctx = ctx.clone();
        thread::spawn(move || {
            while let Ok(path) = sidebar_scan_receiver.recv() {
                if sidebar_results
                    .send(BackgroundResult::SidebarChildren(
                        path.clone(),
                        sidebar_child_directories(&path),
                    ))
                    .is_err()
                {
                    break;
                }
                sidebar_ctx.request_repaint();
            }
        });

        let shell_ctx = ctx;
        thread::spawn(move || {
            while let Ok(task) = shell_receiver.recv() {
                let result = match task {
                    ShellTask::SidebarIcon(path) => BackgroundResult::SidebarIcon(
                        path.clone(),
                        load_sidebar_shell_icon(&path)
                            .or_else(|| load_custom_folder_icon(&path))
                            .or_else(|| load_shell_icon(&path)),
                    ),
                    ShellTask::QuickAccess => {
                        BackgroundResult::QuickAccess(context_menu::list_quick_access_folders())
                    }
                };
                if background_sender.send(result).is_err() {
                    break;
                }
                shell_ctx.request_repaint();
            }
        });

        let is_transferred_tab = transferred_tab.is_some();
        let initial_tab = transferred_tab.unwrap_or_else(TabState::this_computer);
        let initial_tab_id = initial_tab.id;
        let initial_pane_id = unique_id();
        let (ipc, ipc_error) = match IpcBus::new() {
            Ok(ipc) => (Some(ipc), None),
            Err(error) => (
                None,
                Some(format!("Перенос вкладок между окнами недоступен: {error}")),
            ),
        };
        let mut app = Self {
            tabs: vec![initial_tab.clone()],
            pane_root: PaneNode::leaf(initial_pane_id, initial_tab_id),
            active_tab_id: initial_tab_id,
            close_window_requested: false,
            focused_pane_id: initial_pane_id,
            pane_rects: Vec::new(),
            pane_header_rects: Vec::new(),
            pane_tab_rects: Vec::new(),
            window_id: unique_id(),
            ipc,
            ipc_error,
            device_state: DeviceState::new(),
            local_tab_drag: None,
            active_tab_drag: false,
            active_drag_tab_id: None,
            active_drag_source_pane: None,
            active_drag_title: None,
            drag_cursor_image: None,
            external_tab_drag_pos: None,
            pending_tab_actions: Vec::new(),
            calibrated_origin_px: [0, 0],
            folder: None,
            navigation_history: Vec::new(),
            entries: Vec::new(),
            drive_entries: Vec::new(),
            folder_snapshot: Vec::new(),
            last_folder_check: Instant::now(),
            mode: DisplayMode::default(),
            sort_criterion: SortCriterion::default(),
            sort_direction: SortDirection::default(),
            grouping: GroupingCriterion::default(),
            selected: None,
            selected_items: Vec::new(),
            selection_anchor: None,
            selection_drag_start: None,
            selection_drag_pane_id: None,
            selection_item_rects: Vec::new(),
            clipboard_paths: Vec::new(),
            clipboard_cut: false,
            clipboard_hotkey_armed: false,
            shift_delete_armed: false,
            rename_target: None,
            rename_name: String::new(),
            rename_focus_pending: false,
            icon_cache: HashMap::new(),
            media_info_cache: HashMap::new(),
            editing_path: false,
            focus_path_input: false,
            path_text: String::new(),
            folder_icon_path: None,
            folder_icon: None,
            sidebar_icon_cache: HashMap::new(),
            sidebar_expanded: HashMap::new(),
            sidebar_children_cache: HashMap::new(),
            sidebar_children_pending: HashSet::new(),
            sidebar_icon_pending: HashSet::new(),
            sidebar_scan_sender,
            drive_scan_sender,
            background_receiver,
            drive_scan_pending: false,
            shell_sender,
            sidebar_width: 250.0,
            sidebar_resize_pointer_offset: None,
            layout_objects: vec![
                LayoutObject::QuickAccess,
                LayoutObject::FolderPage,
                LayoutObject::FileInfo,
            ],
            inactive_layout_objects: Vec::new(),
            layout_dragging: None,
            layout_move_mode: false,
            file_info_visible: false,
            file_info_visible_shared: Arc::new(AtomicBool::new(false)),
            convert_size_units: true,
            calculate_folder_sizes: false,
            settings_open: false,
            settings_open_shared: Arc::new(AtomicBool::new(false)),
            convert_size_units_shared: Arc::new(AtomicBool::new(true)),
            calculate_folder_sizes_shared: Arc::new(AtomicBool::new(false)),
            close_window_on_last_tab_shared: Arc::new(AtomicBool::new(false)),
            quick_access_folders: Vec::new(),
            quick_access_loaded: false,
            wsl_distributions: Vec::new(),
            wsl_distributions_loaded: false,
            error: None,
            scan_warnings: Vec::new(),
        };
        app.request_drive_refresh();
        if is_transferred_tab {
            app.navigation_history = initial_tab.navigation_history.clone();
            if let Some(folder) = initial_tab.folder.clone() {
                app.open_folder_without_history(folder);
            } else {
                app.show_this_computer_without_history();
            }
            app.navigation_history = initial_tab.navigation_history;
            app.path_text = initial_tab.path_text;
            app.editing_path = initial_tab.editing_path;
            app.focus_path_input = initial_tab.focus_path_input;
            app.selected_items = initial_tab.selected_items;
            app.selected = initial_tab.selected_path;
            app.selection_anchor = initial_tab.selection_anchor;
            app.sync_active_tab();
        }
        app
    }

    fn sync_active_tab(&mut self) {
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|tab| tab.id == self.active_tab_id)
        {
            tab.folder = self.folder.clone();
            tab.navigation_history = self.navigation_history.clone();
            tab.selected_items = self.selected_items.clone();
            tab.selected_path = self.selected.clone();
            tab.selection_anchor = self.selection_anchor.clone();
            tab.path_text = self.path_text.clone();
            tab.editing_path = self.editing_path;
            tab.focus_path_input = self.focus_path_input;
        }
    }

    fn activate_tab(&mut self, tab_id: u64) {
        if self.active_tab_id == tab_id {
            return;
        }
        self.sync_active_tab();
        let Some(tab) = self.tabs.iter().find(|tab| tab.id == tab_id).cloned() else {
            return;
        };
        self.active_tab_id = tab_id;
        self.navigation_history = tab.navigation_history.clone();
        if let Some(folder) = tab.folder.clone() {
            self.open_folder_without_history(folder);
        } else {
            self.show_this_computer_without_history();
        }
        self.selected_items = tab.selected_items;
        self.selected = tab
            .selected_path
            .or_else(|| self.selected_items.last().cloned());
        self.selection_anchor = tab
            .selection_anchor
            .or_else(|| self.selected_items.first().cloned());
        self.navigation_history = tab.navigation_history;
        self.path_text = tab.path_text;
        self.editing_path = tab.editing_path;
        self.focus_path_input = tab.focus_path_input;
        self.sync_active_tab();
    }

    fn sync_focused_tab(&mut self) {
        if let Some(tab_id) = self.selected_tab_in_pane(self.focused_pane_id) {
            self.activate_tab(tab_id);
        }
    }

    fn add_tab(&mut self, pane_id: u64) {
        self.sync_active_tab();
        let tab = TabState::this_computer();
        let tab_id = tab.id;
        self.tabs.push(tab);
        self.pane_root.add_tab(pane_id, tab_id);
        self.focused_pane_id = pane_id;
        self.activate_tab(tab_id);
    }

    fn close_tab(&mut self, tab_id: u64) {
        if self.tabs.len() <= 1 {
            if self.close_window_on_last_tab_shared.load(Ordering::Relaxed) {
                self.close_window_requested = true;
            } else if self.tabs.iter().any(|tab| tab.id == tab_id) {
                let replacement = TabState::this_computer();
                let replacement_id = replacement.id;
                self.sync_active_tab();
                self.pane_root.remove_tab(tab_id);
                self.tabs.retain(|tab| tab.id != tab_id);
                self.tabs.push(replacement);
                self.pane_root = PaneNode::leaf(unique_id(), replacement_id);
                self.focused_pane_id = self.pane_root.first_leaf_id().unwrap_or(self.focused_pane_id);
                self.active_tab_id = replacement_id;
                self.navigation_history.clear();
                self.show_this_computer_without_history();
            }
            return;
        }
        self.sync_active_tab();
        let was_active = self.active_tab_id == tab_id;
        let was_focused = self.pane_root.pane_for_tab(tab_id) == Some(self.focused_pane_id);
        self.pane_root.remove_tab(tab_id);
        self.tabs.retain(|tab| tab.id != tab_id);
        if was_active || was_focused {
            let next = self
                .selected_tab_in_pane(self.focused_pane_id)
                .or_else(|| {
                    self.pane_root
                        .first_leaf_id()
                        .and_then(|pane| self.selected_tab_in_pane(pane))
                })
                .or_else(|| self.tabs.first().map(|tab| tab.id));
            if let Some(next) = next {
                self.focused_pane_id = self
                    .pane_root
                    .pane_for_tab(next)
                    .unwrap_or(self.focused_pane_id);
                self.activate_tab(next);
            }
        }
    }

    fn selected_tab_in_pane(&self, pane_id: u64) -> Option<u64> {
        fn find(node: &PaneNode, pane_id: u64) -> Option<u64> {
            match node {
                PaneNode::Leaf {
                    id, selected_tab, ..
                } if *id == pane_id => *selected_tab,
                PaneNode::Leaf { .. } => None,
                PaneNode::Split { first, second, .. } => {
                    find(first, pane_id).or_else(|| find(second, pane_id))
                }
            }
        }
        find(&self.pane_root, pane_id)
    }

    fn move_tab_to_pane(&mut self, tab_id: u64, target_pane: u64) {
        if self.pane_root.pane_for_tab(tab_id) == Some(target_pane) {
            self.pane_root.select_tab(target_pane, tab_id);
            self.focused_pane_id = target_pane;
            self.activate_tab(tab_id);
            return;
        }
        self.sync_active_tab();
        self.pane_root.remove_tab(tab_id);
        self.pane_root.add_tab(target_pane, tab_id);
        self.focused_pane_id = target_pane;
        self.activate_tab(tab_id);
    }

    fn reorder_tab_in_pane(&mut self, pane_id: u64, tab_id: u64, index: usize) {
        if self.pane_root.reorder_tab(pane_id, tab_id, index) {
            self.pane_root.select_tab(pane_id, tab_id);
            self.focused_pane_id = pane_id;
            self.activate_tab(tab_id);
        }
    }

    fn tab_insertion_index(
        tab_rects: &[(u64, u64, Rect)],
        pane_id: u64,
        dragged_tab_id: u64,
        pointer_x: f32,
    ) -> usize {
        tab_rects
            .iter()
            .filter(|(rect_pane_id, tab_id, rect)| {
                *rect_pane_id == pane_id
                    && *tab_id != dragged_tab_id
                    && pointer_x >= rect.center().x
            })
            .count()
    }

    fn split_tab_into_pane(
        &mut self,
        tab_id: u64,
        target_pane: u64,
        target_rect: Rect,
        drop_pos: egui::Pos2,
    ) {
        if self.pane_root.pane_for_tab(tab_id) == Some(target_pane)
            && self.pane_root.tab_count_in_pane(target_pane) == Some(1)
        {
            return;
        }
        let vertical_distance =
            (drop_pos.x - target_rect.center().x).abs() / target_rect.width().max(1.0);
        let horizontal_distance =
            (drop_pos.y - target_rect.center().y).abs() / target_rect.height().max(1.0);
        let orientation = if vertical_distance >= horizontal_distance {
            SplitOrientation::Vertical
        } else {
            SplitOrientation::Horizontal
        };
        let before = match orientation {
            SplitOrientation::Vertical => drop_pos.x < target_rect.center().x,
            SplitOrientation::Horizontal => drop_pos.y < target_rect.center().y,
        };
        self.sync_active_tab();
        self.pane_root.remove_tab(tab_id);
        let new_pane_id = unique_id();
        if self
            .pane_root
            .split_with_tab(target_pane, new_pane_id, tab_id, orientation, before)
        {
            self.focused_pane_id = new_pane_id;
            self.activate_tab(tab_id);
        } else if let Some(pane_id) = self.pane_root.first_leaf_id() {
            self.pane_root.add_tab(pane_id, tab_id);
        }
    }

    fn request_drive_refresh(&mut self) {
        if self.drive_scan_pending {
            return;
        }
        match self.drive_scan_sender.send(()) {
            Ok(()) => self.drive_scan_pending = true,
            Err(error) => {
                self.error = Some(format!("Не удалось обновить список дисков: {error}"));
            }
        }
    }

    fn request_sidebar_children(&mut self, path: &Path) -> Vec<PathBuf> {
        let stale = self
            .sidebar_children_cache
            .get(path)
            .is_none_or(|(_, loaded_at)| loaded_at.elapsed() >= Duration::from_secs(30));
        if stale && self.sidebar_children_pending.insert(path.to_path_buf()) {
            if let Err(error) = self.sidebar_scan_sender.send(path.to_path_buf()) {
                self.sidebar_children_pending.remove(path);
                self.error = Some(format!(
                    "Не удалось обновить дерево папок {}: {error}",
                    path.display()
                ));
            }
        }
        self.sidebar_children_cache
            .get(path)
            .map(|(children, _)| children.clone())
            .unwrap_or_default()
    }

    fn poll_background_results(&mut self, ctx: &egui::Context) {
        while let Ok(result) = self.background_receiver.try_recv() {
            match result {
                BackgroundResult::Drives(drives) => {
                    self.drive_scan_pending = false;
                    if start_page_entries_changed(&self.drive_entries, &drives) {
                        self.drive_entries = drives;
                        if self.folder.is_none() {
                            self.entries = self.drive_entries.clone();
                            self.sort_entries();
                            let selected = self.selected.take();
                            self.selected = selected.filter(|selected| {
                                self.entries.iter().any(|entry| &entry.path == selected)
                            });
                            self.selected_items.retain(|selected| {
                                self.entries.iter().any(|entry| &entry.path == selected)
                            });
                            if self.selected_items.is_empty() {
                                self.selection_anchor = None;
                            } else if self
                                .selection_anchor
                                .as_ref()
                                .map(|anchor| {
                                    !self.selected_items.iter().any(|item| item == anchor)
                                })
                                .unwrap_or(true)
                            {
                                self.selection_anchor = self.selected_items.first().cloned();
                            }
                        }
                    }
                }
                BackgroundResult::SidebarChildren(path, children) => {
                    self.sidebar_children_pending.remove(&path);
                    self.sidebar_children_cache
                        .insert(path, (children, Instant::now()));
                }
                BackgroundResult::SidebarIcon(path, image) => {
                    self.sidebar_icon_pending.remove(&path);
                    let texture = image.map(|image| {
                        ctx.load_texture(
                            format!("sidebar-icon-{}", path.display()),
                            image,
                            egui::TextureOptions::LINEAR,
                        )
                    });
                    self.sidebar_icon_cache.insert(path, texture);
                }
                BackgroundResult::QuickAccess(Ok(mut folders)) => {
                    prioritize_quick_access_folders(&mut folders);
                    self.quick_access_folders = folders;
                }
                BackgroundResult::QuickAccess(Err(error)) => self.error = Some(error),
            }
        }
    }

    fn open_folder(&mut self, folder: PathBuf) {
        match read_folder(&folder, self.calculate_folder_sizes) {
            Ok((entries, warnings)) => {
                if self.folder.as_ref() != Some(&folder) {
                    self.navigation_history.push(self.folder.clone());
                }
                self.apply_opened_folder(folder, entries, warnings);
            }
            Err(error) => {
                self.error = Some(error);
                self.scan_warnings.clear();
            }
        }
    }

    fn open_folder_without_history(&mut self, folder: PathBuf) {
        match read_folder(&folder, self.calculate_folder_sizes) {
            Ok((entries, warnings)) => {
                self.apply_opened_folder(folder, entries, warnings);
            }
            Err(error) => {
                self.error = Some(error);
                self.scan_warnings.clear();
            }
        }
    }

    fn apply_opened_folder(
        &mut self,
        folder: PathBuf,
        entries: Vec<FileEntry>,
        warnings: Vec<PathBuf>,
    ) {
        self.folder = Some(folder);
        self.path_text = self
            .folder
            .as_ref()
            .map_or_else(String::new, |path| path.to_string_lossy().into_owned());
        self.editing_path = false;
        self.folder_icon_path = None;
        self.entries = entries;
        self.folder_snapshot = self
            .folder
            .as_deref()
            .and_then(|path| read_folder_snapshot(path).ok())
            .unwrap_or_default();
        self.last_folder_check = Instant::now();
        self.sort_entries();
        self.selected = None;
        self.selected_items.clear();
        self.selection_anchor = None;
        self.rename_target = None;
        self.rename_focus_pending = false;
        self.error = None;
        self.scan_warnings = warnings;
        self.sync_active_tab();
    }

    fn show_sidebar(&mut self, ui: &mut egui::Ui) -> Option<PathBuf> {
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

    fn sidebar_section(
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

    fn show_sidebar_row(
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

    fn show_sidebar_tree_item(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        label: &str,
        depth: usize,
    ) -> Option<PathBuf> {
        self.show_sidebar_tree_item_pinned(ui, path, label, depth, false, false)
    }

    fn show_sidebar_tree_item_pinned(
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

    fn show_this_computer(&mut self) {
        if self.folder.is_some() {
            self.navigation_history.push(self.folder.clone());
        }
        self.show_this_computer_without_history();
    }

    fn show_this_computer_without_history(&mut self) {
        self.folder = None;
        self.entries = self.drive_entries.clone();
        self.request_drive_refresh();
        self.folder_snapshot.clear();
        self.last_folder_check = Instant::now();
        self.sort_entries();
        self.path_text.clear();
        self.editing_path = false;
        self.focus_path_input = false;
        self.folder_icon_path = None;
        self.folder_icon = None;
        self.selected = None;
        self.selected_items.clear();
        self.selection_anchor = None;
        self.rename_target = None;
        self.rename_focus_pending = false;
        self.icon_cache.clear();
        self.error = None;
        self.scan_warnings.clear();
        self.sync_active_tab();
    }

    fn navigate_to(&mut self, target: NavigationTarget) {
        match target {
            NavigationTarget::ThisComputer => self.show_this_computer(),
            NavigationTarget::Folder(path) => self.open_folder(path),
        }
    }

    fn navigate_back(&mut self) {
        match self.navigation_history.pop() {
            Some(Some(folder)) => self.open_folder_without_history(folder),
            Some(None) => self.show_this_computer_without_history(),
            None => {}
        }
    }

    fn refresh_folder(&mut self) {
        if let Some(folder) = self.folder.clone() {
            self.open_folder(folder);
        }
    }

    fn check_folder_changes(&mut self) {
        let check_interval = if self.folder.is_some() {
            Duration::from_millis(500)
        } else {
            Duration::from_secs(2)
        };
        if self.last_folder_check.elapsed() < check_interval {
            return;
        }
        self.last_folder_check = Instant::now();

        let Some(folder) = self.folder.clone() else {
            self.request_drive_refresh();
            return;
        };
        match read_folder_snapshot(&folder) {
            Ok(snapshot) if snapshot != self.folder_snapshot => {
                self.open_folder(folder);
            }
            Ok(_) => {}
            Err(_) => {
                self.open_folder(folder);
            }
        }
    }

    fn set_display_mode(&mut self, mode: DisplayMode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.icon_cache.clear();
        self.refresh_folder();
    }

    fn set_sort_criterion(&mut self, criterion: SortCriterion) {
        if self.sort_criterion == criterion {
            return;
        }
        self.sort_criterion = criterion;
        if criterion == SortCriterion::Weight {
            self.refresh_folder();
        } else {
            self.sort_entries();
        }
    }

    fn set_sort_direction(&mut self, direction: SortDirection) {
        if self.sort_direction == direction {
            return;
        }
        self.sort_direction = direction;
        self.sort_entries();
    }

    fn set_grouping(&mut self, grouping: GroupingCriterion) {
        if self.grouping == grouping {
            return;
        }
        self.grouping = grouping;
        if grouping == GroupingCriterion::Weight {
            self.refresh_folder();
        } else {
            self.sort_entries();
        }
    }

    fn context_menu_selection(&self) -> context_menu::MenuSelection {
        let view = match self.mode {
            DisplayMode::List => context_menu::ViewMode::List,
            DisplayMode::SmallIcons => context_menu::ViewMode::SmallIcons,
            DisplayMode::MediumIcons => context_menu::ViewMode::MediumIcons,
            DisplayMode::LargeIcons => context_menu::ViewMode::LargeIcons,
            DisplayMode::HugeIcons => context_menu::ViewMode::HugeIcons,
            DisplayMode::Weight => context_menu::ViewMode::Weight,
        };
        let sort_criterion = match self.sort_criterion {
            SortCriterion::Name => context_menu::SortCriterion::Name,
            SortCriterion::Created => context_menu::SortCriterion::Created,
            SortCriterion::Modified => context_menu::SortCriterion::Modified,
            SortCriterion::FileType => context_menu::SortCriterion::FileType,
            SortCriterion::Weight => context_menu::SortCriterion::Weight,
        };
        let sort_direction = match self.sort_direction {
            SortDirection::Ascending => context_menu::SortDirection::Ascending,
            SortDirection::Descending => context_menu::SortDirection::Descending,
        };
        let grouping = match self.grouping {
            GroupingCriterion::None => context_menu::GroupingCriterion::None,
            GroupingCriterion::Name => context_menu::GroupingCriterion::Name,
            GroupingCriterion::FileType => context_menu::GroupingCriterion::FileType,
            GroupingCriterion::Weight => context_menu::GroupingCriterion::Weight,
        };
        context_menu::MenuSelection {
            view,
            sort_criterion,
            sort_direction,
            grouping,
        }
    }

    fn is_selected(&self, path: &Path) -> bool {
        self.selected_items.iter().any(|selected| selected == path)
    }

    fn select_single(&mut self, path: PathBuf) {
        self.selected = Some(path.clone());
        self.selected_items = vec![path.clone()];
        self.selection_anchor = Some(path);
    }

    fn toggle_selection(&mut self, path: PathBuf) {
        if let Some(index) = self
            .selected_items
            .iter()
            .position(|selected| selected == &path)
        {
            self.selected_items.remove(index);
            self.selected = self.selected_items.last().cloned();
        } else {
            self.selected_items.push(path.clone());
            self.selected = Some(path.clone());
        }
        self.selection_anchor = self.selected.clone();
    }

    fn select_range(&mut self, path: PathBuf) {
        let anchor = self
            .selection_anchor
            .clone()
            .or_else(|| self.selected.clone())
            .unwrap_or_else(|| path.clone());
        let Some(anchor_index) = self.entries.iter().position(|entry| entry.path == anchor) else {
            self.select_single(path);
            return;
        };
        let Some(path_index) = self.entries.iter().position(|entry| entry.path == path) else {
            return;
        };
        let (start, end) = if anchor_index <= path_index {
            (anchor_index, path_index)
        } else {
            (path_index, anchor_index)
        };
        self.selected_items = self.entries[start..=end]
            .iter()
            .map(|entry| entry.path.clone())
            .collect();
        self.selected = Some(path);
        self.selection_anchor = Some(anchor);
    }

    fn clear_selection(&mut self) {
        self.selected = None;
        self.selected_items.clear();
        self.selection_anchor = None;
        self.shift_delete_armed = false;
    }

    fn show_file_info_panel(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new()
            .fill(Color32::from_rgb(38, 38, 38))
            .inner_margin(egui::Margin::symmetric(12, 10))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.heading("Сведения");
                        ui.add_space(8.0);

                        let selected = self.selected_items.last().cloned();
                        let Some(path) = selected else {
                            ui.label(
                                egui::RichText::new("Выберите элемент")
                                    .color(Color32::from_gray(155)),
                            );
                            return;
                        };
                        let entry = self
                            .entries
                            .iter()
                            .find(|entry| entry.path == path)
                            .cloned();
                        let Some(entry) = entry else {
                            ui.label(
                                egui::RichText::new("Сведения недоступны")
                                    .color(Color32::from_gray(155)),
                            );
                            return;
                        };

                        ui.vertical_centered(|ui| {
                            draw_item_icon(
                                ui,
                                &ui.ctx().clone(),
                                &mut self.icon_cache,
                                &entry.path,
                                entry.is_dir,
                                entry.is_hidden,
                                96.0,
                                true,
                            );
                        });
                        ui.add_space(8.0);
                        ui.heading(&entry.name);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(entry.path.display().to_string())
                                    .color(Color32::from_gray(160)),
                            )
                            .wrap()
                            .selectable(true),
                        );
                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(8.0);

                        file_info_detail_row(ui, "Тип", &format_file_type(&entry));
                        if entry.is_dir {
                            let child_count = std::fs::read_dir(&entry.path)
                                .map(|items| items.count())
                                .unwrap_or(0);
                            file_info_detail_row(ui, "Элементов в папке", &child_count.to_string());
                            if let Some(size) = entry.size {
                                file_info_detail_row(
                                    ui,
                                    "Размер",
                                    &format_size(size, self.convert_size_units),
                                );
                            }
                        } else if let Some(size) = entry.size {
                            file_info_detail_row(
                                ui,
                                "Размер",
                                &format_size(size, self.convert_size_units),
                            );
                        }
                        if !entry.is_dir && is_media_file(&entry.path) {
                            let media_info =
                                if let Some(info) = self.media_info_cache.get(&entry.path) {
                                    info.clone()
                                } else {
                                    let info = platform_media_info(&entry.path);
                                    self.media_info_cache
                                        .insert(entry.path.clone(), info.clone());
                                    info
                                };
                            if let Some(seconds) = media_info.duration_seconds {
                                file_info_detail_row(
                                    ui,
                                    "Длительность",
                                    &format_media_duration(seconds),
                                );
                            }
                            if let Some((width, height)) = media_info.video_resolution {
                                file_info_detail_row(
                                    ui,
                                    "Разрешение",
                                    &format!("{width} × {height}"),
                                );
                            }
                            if let Some(frame_rate) = media_info.video_frame_rate {
                                file_info_detail_row(
                                    ui,
                                    "Частота кадров",
                                    &format!("{frame_rate:.2} кадр/с"),
                                );
                            }
                            if let Some(kbps) = media_info.audio_bitrate_kbps {
                                file_info_detail_row(
                                    ui,
                                    "Битрейт аудио",
                                    &format!("{kbps} кбит/с"),
                                );
                            }
                            if let Some(kbps) = media_info.video_bitrate_kbps {
                                file_info_detail_row(
                                    ui,
                                    "Битрейт видео",
                                    &format!("{kbps} кбит/с"),
                                );
                            }
                        }
                        file_info_detail_row(
                            ui,
                            "Дата создания",
                            &format_modified_time(entry.created),
                        );
                        file_info_detail_row(
                            ui,
                            "Дата изменения",
                            &format_modified_time(entry.modified),
                        );

                        if entry.is_dir {
                            ui.add_space(8.0);
                            ui.separator();
                            ui.add_space(8.0);
                        }
                    });
            });
    }

    fn copy_selected_items(&mut self, cut: bool) {
        if self.editing_path || self.rename_target.is_some() {
            return;
        }
        self.clipboard_paths = self
            .selected_items
            .iter()
            .filter(|path| !is_drive_root(path))
            .cloned()
            .collect();
        self.clipboard_cut = cut && !self.clipboard_paths.is_empty();
    }

    fn paste_clipboard_items(&mut self) {
        if self.editing_path || self.rename_target.is_some() {
            return;
        }
        let Some(destination_folder) = self.folder.clone() else {
            self.error = Some(String::from("Выберите папку для вставки элементов."));
            return;
        };
        if self.clipboard_paths.is_empty() {
            return;
        }

        let mut failures = Vec::new();
        let mut pasted = Vec::new();
        let sources = self.clipboard_paths.clone();
        let cut = self.clipboard_cut;

        for source in sources {
            if !source.exists() {
                failures.push(format!("Источник не найден: {}", source.display()));
                continue;
            }
            if cut
                && source.parent().is_some_and(|parent| {
                    normalized_path_for_compare(parent)
                        == normalized_path_for_compare(&destination_folder)
                })
            {
                pasted.push(source);
                continue;
            }
            let Some(destination) = available_paste_destination(&source, &destination_folder)
            else {
                failures.push(format!("Не удалось определить имя: {}", source.display()));
                continue;
            };
            if paths_are_same_or_child(&source, &destination) {
                failures.push(format!(
                    "Нельзя поместить «{}» внутрь самого себя.",
                    source.display()
                ));
                continue;
            }

            let result = if cut {
                move_path_for_paste(&source, &destination)
            } else {
                copy_path_for_paste(&source, &destination)
            };
            match result {
                Ok(()) => pasted.push(destination),
                Err(error) => failures.push(error),
            }
        }

        if cut {
            self.clipboard_paths.clear();
            self.clipboard_cut = false;
        }
        self.open_folder(destination_folder);
        if !pasted.is_empty() {
            self.selected_items = pasted;
            self.selected = self.selected_items.last().cloned();
            self.selection_anchor = self.selected_items.first().cloned();
        }
        if !failures.is_empty() {
            self.error = Some(format!("Не удалось вставить:\n{}", failures.join("\n")));
        } else {
            self.error = None;
        }
    }

    fn handle_item_click(&mut self, path: PathBuf, ui: &egui::Ui) {
        let modifiers = ui.input(|input| input.modifiers);
        if modifiers.shift {
            self.select_range(path);
        } else if modifiers.ctrl || modifiers.command {
            self.toggle_selection(path);
        } else {
            self.select_single(path);
        }
    }

    fn show_item_context_menu(&mut self, path: PathBuf) {
        if !self.is_selected(&path) {
            self.select_single(path.clone());
        }
        let selection = self.context_menu_selection();
        match context_menu::show_items(&self.selected_items, selection) {
            Ok(action) => self.handle_context_menu_action(action, Some(path)),
            Err(error) => self.error = Some(error),
        }
    }

    fn show_folder_background_context_menu(&mut self, path: PathBuf) {
        let selection = self.context_menu_selection();
        match context_menu::show_folder_background(&path, selection) {
            Ok(action) => self.handle_context_menu_action(action, None),
            Err(error) => self.error = Some(error),
        }
    }

    fn handle_context_menu_action(
        &mut self,
        action: Option<context_menu::Action>,
        path: Option<PathBuf>,
    ) {
        self.error = None;
        match action {
            Some(context_menu::Action::Rename) => {
                if self.selected_items.len() != 1 {
                    return;
                }
                if let Some(path) = path {
                    if is_drive_root(&path) {
                        self.rename_name = drive_volume_name(&path).unwrap_or_default();
                        self.rename_target = Some(path);
                        self.rename_focus_pending = true;
                        return;
                    }
                    let Some(file_name) = path.file_name() else {
                        return;
                    };
                    if path.parent().is_none() {
                        return;
                    }
                    self.rename_name = file_name.to_string_lossy().into_owned();
                    self.rename_target = Some(path);
                    self.rename_focus_pending = true;
                }
            }
            Some(context_menu::Action::RenameCreated(path)) => {
                if let Some(folder) = self.folder.clone() {
                    if path.parent() == Some(folder.as_path()) {
                        self.open_folder(folder);
                        if self.entries.iter().any(|entry| entry.path == path) {
                            if let Some(file_name) = path.file_name() {
                                self.select_single(path.clone());
                                self.rename_name = file_name.to_string_lossy().into_owned();
                                self.rename_target = Some(path);
                                self.rename_focus_pending = true;
                            }
                        }
                    }
                }
            }
            Some(context_menu::Action::SetView(mode)) => {
                let mode = match mode {
                    context_menu::ViewMode::List => DisplayMode::List,
                    context_menu::ViewMode::SmallIcons => DisplayMode::SmallIcons,
                    context_menu::ViewMode::MediumIcons => DisplayMode::MediumIcons,
                    context_menu::ViewMode::LargeIcons => DisplayMode::LargeIcons,
                    context_menu::ViewMode::HugeIcons => DisplayMode::HugeIcons,
                    context_menu::ViewMode::Weight => DisplayMode::Weight,
                };
                self.set_display_mode(mode);
            }
            Some(context_menu::Action::SetSortCriterion(criterion)) => {
                let criterion = match criterion {
                    context_menu::SortCriterion::Name => SortCriterion::Name,
                    context_menu::SortCriterion::Created => SortCriterion::Created,
                    context_menu::SortCriterion::Modified => SortCriterion::Modified,
                    context_menu::SortCriterion::FileType => SortCriterion::FileType,
                    context_menu::SortCriterion::Weight => SortCriterion::Weight,
                };
                self.set_sort_criterion(criterion);
            }
            Some(context_menu::Action::SetSortDirection(direction)) => {
                let direction = match direction {
                    context_menu::SortDirection::Ascending => SortDirection::Ascending,
                    context_menu::SortDirection::Descending => SortDirection::Descending,
                };
                self.set_sort_direction(direction);
            }
            Some(context_menu::Action::SetGrouping(grouping)) => {
                let grouping = match grouping {
                    context_menu::GroupingCriterion::None => GroupingCriterion::None,
                    context_menu::GroupingCriterion::Name => GroupingCriterion::Name,
                    context_menu::GroupingCriterion::FileType => GroupingCriterion::FileType,
                    context_menu::GroupingCriterion::Weight => GroupingCriterion::Weight,
                };
                self.set_grouping(grouping);
            }
            Some(context_menu::Action::Refresh) => {
                if self.folder.is_some() {
                    self.refresh_folder();
                } else {
                    self.show_this_computer();
                }
            }
            None => {}
        }
    }

    fn rename_selected_item(&mut self) {
        let Some(source) = self.rename_target.clone() else {
            return;
        };
        if is_drive_root(&source) {
            match set_drive_volume_name(&source, &self.rename_name) {
                Ok(()) => {
                    self.rename_target = None;
                    self.rename_focus_pending = false;
                    self.error = None;
                    #[cfg(windows)]
                    {
                        self.request_drive_refresh();
                    }
                    self.select_single(source);
                }
                Err(error) => {
                    self.error = Some(format!("Не удалось переименовать диск: {error}"));
                }
            }
            return;
        }
        let name = self.rename_name.as_str();
        let mut components = Path::new(name).components();
        if name.trim().is_empty()
            || !matches!(components.next(), Some(Component::Normal(_)))
            || components.next().is_some()
        {
            self.error = Some(String::from("Введите корректное имя без пути."));
            return;
        }
        let Some(parent) = source.parent() else {
            self.error = Some(String::from("Не удалось определить папку элемента."));
            return;
        };
        let destination = parent.join(name);
        if source == destination {
            self.rename_target = None;
            self.rename_focus_pending = false;
            self.error = None;
            return;
        }
        match std::fs::symlink_metadata(&destination) {
            Ok(_) => {
                self.error = Some(String::from(
                    "Файл или папка с таким именем уже существует.",
                ));
                return;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                self.error = Some(format!("Не удалось проверить новое имя: {error}"));
                return;
            }
        }
        if let Err(error) = std::fs::rename(&source, &destination) {
            self.error = Some(format!("Не удалось переименовать элемент: {error}"));
            return;
        }

        self.rename_target = None;
        self.rename_focus_pending = false;
        self.error = None;
        if let Some(folder) = self.folder.clone() {
            self.open_folder(folder);
            if self.entries.iter().any(|entry| entry.path == destination) {
                self.select_single(destination);
            }
        }
    }

    fn finish_rename_input(&mut self, confirm: bool, cancel: bool) {
        if cancel {
            self.rename_target = None;
            self.rename_focus_pending = false;
            self.error = None;
        } else if confirm {
            self.rename_selected_item();
        }
    }

    fn sort_entries(&mut self) {
        let criterion = self.sort_criterion;
        let direction = self.sort_direction;
        let grouping = self.grouping;
        let this_computer = self.folder.is_none()
            && !self.entries.is_empty()
            && self
                .entries
                .iter()
                .all(|entry| drive_sort_key(entry).is_some());
        self.entries.sort_by(|left, right| {
            if this_computer {
                let left_drive = drive_sort_key(left);
                let right_drive = drive_sort_key(right);
                let drive_order = match (left_drive, right_drive) {
                    (Some(left_drive), Some(right_drive)) => left_drive.cmp(&right_drive),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => left.name.to_lowercase().cmp(&right.name.to_lowercase()),
                };
                if drive_order != std::cmp::Ordering::Equal {
                    return match direction {
                        SortDirection::Ascending => drive_order,
                        SortDirection::Descending => drive_order.reverse(),
                    };
                }
                return left.name.to_lowercase().cmp(&right.name.to_lowercase());
            }
            let group_order = group_key(left, grouping).cmp(&group_key(right, grouping));
            if group_order != std::cmp::Ordering::Equal {
                return group_order;
            }
            if criterion != SortCriterion::Weight {
                let directory_order = right.is_dir.cmp(&left.is_dir);
                if directory_order != std::cmp::Ordering::Equal {
                    return directory_order;
                }
            }
            let result = match criterion {
                SortCriterion::Name => left.name.to_lowercase().cmp(&right.name.to_lowercase()),
                SortCriterion::Created => compare_optional_time(left.created, right.created),
                SortCriterion::Modified => compare_optional_time(left.modified, right.modified),
                SortCriterion::FileType => file_type_key(left)
                    .cmp(&file_type_key(right))
                    .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase())),
                SortCriterion::Weight => left.size.unwrap_or(0).cmp(&right.size.unwrap_or(0)),
            };
            match direction {
                SortDirection::Ascending => result,
                SortDirection::Descending => result.reverse(),
            }
        });
    }

    fn open_entry(&mut self, path: PathBuf, is_dir: bool) {
        if is_windows_shortcut(&path) {
            if let Some(target) = resolve_windows_shortcut(&path) {
                if target.is_dir() {
                    self.open_folder(target);
                } else {
                    self.error = open_file_with_default_app(&target).err();
                }
            } else {
                self.error = open_file_with_default_app(&path).err();
            }
        } else if is_dir {
            self.open_folder(path);
        } else {
            self.error = open_file_with_default_app(&path).err();
        }
    }

    fn handle_file_navigation_keys(&mut self, ui: &egui::Ui) {
        if self.editing_path || self.rename_target.is_some() {
            return;
        }

        let (up, down, left, right, enter, backspace, shift) = ui.input(|input| {
            (
                input.key_pressed(egui::Key::ArrowUp),
                input.key_pressed(egui::Key::ArrowDown),
                input.key_pressed(egui::Key::ArrowLeft),
                input.key_pressed(egui::Key::ArrowRight),
                input.key_pressed(egui::Key::Enter),
                input.key_pressed(egui::Key::Backspace),
                input.modifiers.shift,
            )
        });

        if backspace {
            self.navigate_back();
            return;
        }

        if enter {
            if let Some(entry) = self
                .selected
                .as_ref()
                .and_then(|selected| self.entries.iter().find(|entry| &entry.path == selected))
            {
                self.open_entry(entry.path.clone(), entry.is_dir);
            }
            return;
        }

        let tile_size = self.mode.tile_size();
        let columns = tile_size
            .map(|(tile_width, _, _)| ((ui.available_width() / tile_width).floor() as usize).max(1))
            .unwrap_or(1);
        let Some(selected_index) = self.selected.as_ref().and_then(|selected| {
            self.entries
                .iter()
                .position(|entry| &entry.path == selected)
        }) else {
            let first_selection = if up || (tile_size.is_some() && left) {
                self.entries.len().checked_sub(1)
            } else if down || (tile_size.is_some() && right) {
                Some(0)
            } else {
                None
            };
            if let Some(index) = first_selection {
                if let Some(entry) = self.entries.get(index) {
                    self.select_single(entry.path.clone());
                }
            }
            return;
        };

        let next_index = if tile_size.is_some() {
            if up {
                selected_index.checked_sub(columns)
            } else if down {
                selected_index
                    .checked_add(columns)
                    .filter(|index| *index < self.entries.len())
            } else if left {
                selected_index
                    .checked_sub(1)
                    .filter(|_| selected_index % columns != 0)
            } else if right {
                let next_index = selected_index + 1;
                (next_index < self.entries.len()
                    && next_index / columns == selected_index / columns)
                    .then_some(next_index)
            } else {
                None
            }
        } else if up {
            selected_index.checked_sub(1)
        } else if down {
            (selected_index + 1 < self.entries.len()).then_some(selected_index + 1)
        } else {
            None
        };

        if let Some(entry) = next_index.and_then(|index| self.entries.get(index)) {
            let path = entry.path.clone();
            if shift {
                self.select_range(path);
            } else {
                self.select_single(path);
            }
        }
    }

    fn show_path_bar(&mut self, ui: &mut egui::Ui, rect: Rect) {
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

    fn refresh_folder_icon(&mut self, ctx: &egui::Context) {
        let Some(path) = self.folder.clone() else {
            return;
        };
        if self.folder_icon_path.as_ref() == Some(&path) {
            return;
        }
        self.folder_icon_path = Some(path.clone());
        self.folder_icon = load_shell_icon(&path).map(|image| {
            ctx.load_texture("current-folder-icon", image, egui::TextureOptions::LINEAR)
        });
    }

    fn commit_path_input(&mut self) {
        let input = self.path_text.trim();
        let entered_path = PathBuf::from(input);
        if !entered_path.as_os_str().is_empty() {
            let file_path = if entered_path.is_absolute() {
                entered_path.clone()
            } else if let Some(current) = &self.folder {
                current.join(&entered_path)
            } else {
                entered_path.clone()
            };
            if file_path.is_dir() {
                self.open_folder(file_path);
            } else if file_path.is_file() {
                self.error = open_file_with_default_app(&file_path).err();
            } else {
                let working_dir = self
                    .folder
                    .clone()
                    .or_else(|| default_command_working_dir(input));
                self.error = match working_dir {
                    Some(working_dir) => open_command_with_working_dir(input, &working_dir).err(),
                    None => Some("Не удалось определить текущую папку".to_owned()),
                };
            }
        }
        self.editing_path = false;
    }

    fn path_breadcrumb(&mut self, ui: &mut egui::Ui, width: f32) {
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
                                NavigationTarget::Folder(folder) => breadcrumb_subfolders(folder),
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

    fn show_status_bar(&mut self, ui: &mut egui::Ui) {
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
                                    egui::Rect::from_min_max(
                                        center + Vec2::new(-7.0, -7.0),
                                        center + Vec2::new(2.0, 7.0),
                                    ),
                                    0.5,
                                    color,
                                );
                                ui.painter().rect_filled(
                                    egui::Rect::from_min_max(
                                        center + Vec2::new(3.0, -7.0),
                                        center + Vec2::new(7.0, -1.0),
                                    ),
                                    0.5,
                                    color,
                                );
                                ui.painter().rect_filled(
                                    egui::Rect::from_min_max(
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
                                            egui::Rect::from_center_size(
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

    fn show_folder_page(&mut self, ui: &mut egui::Ui, pane_id: u64) {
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

    fn show_drive_list(&mut self, ui: &mut egui::Ui) -> bool {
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

    fn show_drive_grid(&mut self, ui: &mut egui::Ui, mode: DisplayMode) -> bool {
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

    fn show_list(&mut self, ui: &mut egui::Ui) -> bool {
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
                                    egui::Color32::GRAY,
                                );
                                ui.painter().text(
                                    egui::pos2(base_x + row_width * 0.68 + 8.0, rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    format_file_type(&entry),
                                    egui::FontId::proportional(13.0),
                                    egui::Color32::GRAY,
                                );
                                ui.painter().text(
                                    egui::pos2(base_x + row_width - 8.0, rect.center().y),
                                    egui::Align2::RIGHT_CENTER,
                                    entry
                                        .size
                                        .map(|size| format_size(size, self.convert_size_units))
                                        .unwrap_or_else(|| String::from("-")),
                                    egui::FontId::proportional(13.0),
                                    egui::Color32::GRAY,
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

    fn show_icon_grid(&mut self, ui: &mut egui::Ui, mode: DisplayMode) -> bool {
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

    fn show_weight(&mut self, ui: &mut egui::Ui) -> bool {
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
                    Color32::WHITE,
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

fn show_entry_name(
    ui: &mut egui::Ui,
    path: &Path,
    name: &str,
    rename_target: Option<&PathBuf>,
    rename_name: &mut String,
    rename_focus_pending: &mut bool,
    text_align: egui::Align,
    size: [f32; 2],
) -> (bool, bool) {
    if rename_target.map(PathBuf::as_path) != Some(path) {
        let label = egui::Label::new(shortcut_display_name(name))
            .truncate()
            .selectable(false)
            .halign(text_align);
        if text_align == egui::Align::Min {
            ui.allocate_ui_with_layout(
                Vec2::new(size[0], size[1]),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.add(label);
                },
            );
        } else {
            ui.add_sized(size, label);
        }
        return (false, false);
    }

    let response = if text_align == egui::Align::Min {
        ui.allocate_ui_with_layout(
            Vec2::new(size[0], size[1]),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.add(
                    egui::TextEdit::singleline(rename_name)
                        .id_salt(("rename_entry", path))
                        .desired_width(size[0])
                        .align(egui::Align2::LEFT_CENTER),
                )
            },
        )
        .inner
    } else {
        ui.add_sized(
            size,
            egui::TextEdit::singleline(rename_name)
                .id_salt(("rename_entry", path))
                .align(egui::Align2::CENTER_CENTER),
        )
    };
    if *rename_focus_pending {
        response.request_focus();
        let mut state = egui::TextEdit::load_state(ui.ctx(), response.id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::select_all_str(rename_name)));
        state.store(ui.ctx(), response.id);
        *rename_focus_pending = false;
    }
    if response.has_focus() {
        let confirm = ui.input(|input| input.key_pressed(egui::Key::Enter));
        let cancel = ui.input(|input| input.key_pressed(egui::Key::Escape));
        return (confirm || response.lost_focus(), cancel);
    }

    (response.lost_focus(), false)
}

#[cfg(windows)]
fn delete_items_to_recycle_bin(paths: &[PathBuf]) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FO_DELETE, SHFILEOPSTRUCTW},
    };

    if paths.is_empty() {
        return Ok(());
    }
    let mut from = Vec::new();
    for path in paths {
        from.extend(path.as_os_str().encode_wide());
        from.push(0);
    }
    from.push(0);

    let mut operation = SHFILEOPSTRUCTW {
        pFrom: PCWSTR(from.as_ptr()),
        pTo: PCWSTR::null(),
        wFunc: FO_DELETE,
        fFlags: FOF_ALLOWUNDO.0 as u16,
        ..Default::default()
    };
    let result = unsafe { SHFileOperationW(&mut operation) };
    if operation.fAnyOperationsAborted.as_bool() {
        return Ok(());
    }
    if result != 0 {
        return Err(String::from(
            "Не удалось переместить все выбранные элементы в корзину.",
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn delete_items_permanently_native(paths: &[PathBuf]) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::HWND,
            UI::Shell::{SHFileOperationW, FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW},
        },
    };

    if paths.is_empty() {
        return Ok(());
    }
    let mut from = Vec::new();
    for path in paths {
        if is_drive_root(path) {
            return Err(format!("Нельзя удалить диск: {}", path.display()));
        }
        from.extend(path.as_os_str().encode_wide());
        from.push(0);
    }
    from.push(0);

    let foreground = unsafe { GetForegroundWindow() };
    let mut operation = SHFILEOPSTRUCTW {
        hwnd: HWND(foreground as *mut core::ffi::c_void),
        pFrom: PCWSTR(from.as_ptr()),
        pTo: PCWSTR::null(),
        wFunc: FO_DELETE,
        fFlags: FOF_WANTNUKEWARNING.0 as u16,
        ..Default::default()
    };
    let result = unsafe { SHFileOperationW(&mut operation) };
    if result != 0 {
        return Err(String::from(
            "Не удалось навсегда удалить выбранные элементы.",
        ));
    }
    if operation.fAnyOperationsAborted.as_bool() {
        return Ok(());
    }
    Ok(())
}

#[cfg(windows)]
fn open_file_with_default_app(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    };

    let path_wide = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let operation = "open"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let result = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(operation.as_ptr()),
            PCWSTR(path_wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        Err(format!(
            "Не удалось открыть файл {} (код {})",
            path.display(),
            result.0 as isize
        ))
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn default_command_working_dir(command: &str) -> Option<PathBuf> {
    let executable = command_executable(command);
    let executable_name = executable
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(executable)
        .to_ascii_lowercase();

    let system_root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(PathBuf::from);
    let system32 = system_root.as_deref().map(|root| root.join("System32"));

    if executable_name == "cmd" || executable_name == "cmd.exe" {
        return system32.filter(|path| path.is_dir());
    }
    if executable_name == "powershell" || executable_name == "powershell.exe" {
        if let Some(powershell) = system32
            .as_deref()
            .map(|dir| dir.join(r"WindowsPowerShell\v1.0"))
        {
            if powershell.is_dir() {
                return Some(powershell);
            }
        }
    }

    let executable_path = PathBuf::from(executable);
    if executable_path.is_absolute() {
        if let Ok(canonical) = executable_path.canonicalize() {
            if let Some(parent) = canonical.parent() {
                return Some(parent.to_path_buf());
            }
        }
    }

    if let Some(path_value) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path_value) {
            for candidate_name in command_candidate_names(executable) {
                let candidate = directory.join(candidate_name);
                if candidate.is_file() {
                    return candidate.parent().map(Path::to_path_buf);
                }
            }
        }
    }

    system32.filter(|path| path.is_dir())
}

#[cfg(not(windows))]
fn default_command_working_dir(command: &str) -> Option<PathBuf> {
    let _ = command;
    std::env::current_dir().ok()
}

fn command_executable(command: &str) -> &str {
    command_parts(command).0
}

fn command_parts(command: &str) -> (&str, &str) {
    let command = command.trim();
    if let Some(quoted) = command.strip_prefix('"') {
        if let Some((name, rest)) = quoted.split_once('"') {
            return (name, rest.trim());
        }
        return (command, "");
    }
    if let Some(index) = command.find(char::is_whitespace) {
        return (&command[..index], command[index..].trim());
    }
    (command, "")
}

fn command_candidate_names(executable: &str) -> Vec<String> {
    let executable_name = executable.rsplit(['\\', '/']).next().unwrap_or(executable);
    let lower = executable_name.to_ascii_lowercase();
    if lower.ends_with(".exe") || lower.ends_with(".com") || lower.ends_with(".bat") {
        vec![executable_name.to_owned()]
    } else {
        vec![
            format!("{executable_name}.exe"),
            format!("{executable_name}.com"),
            format!("{executable_name}.bat"),
            executable_name.to_owned(),
        ]
    }
}

#[cfg(windows)]
fn open_command_with_working_dir(command: &str, working_dir: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    };

    let command = command.trim();
    let (executable, parameters) = command_parts(command);

    let executable = executable
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let parameters = parameters
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let working_dir = working_dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let operation = "open"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let result = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(operation.as_ptr()),
            PCWSTR(executable.as_ptr()),
            PCWSTR(parameters.as_ptr()),
            PCWSTR(working_dir.as_ptr()),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        Err(format!(
            "Не удалось запустить команду {} (код {})",
            command, result.0 as isize
        ))
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn open_command_with_working_dir(command: &str, working_dir: &Path) -> Result<(), String> {
    std::process::Command::new(command)
        .current_dir(working_dir)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Не удалось запустить команду {command}: {error}"))
}

#[cfg(target_os = "macos")]
fn open_file_with_default_app(path: &Path) -> Result<(), String> {
    std::process::Command::new("open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Не удалось открыть файл {}: {error}", path.display()))
}

#[cfg(all(not(windows), not(target_os = "macos")))]
fn open_file_with_default_app(path: &Path) -> Result<(), String> {
    std::process::Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Не удалось открыть файл {}: {error}", path.display()))
}

fn normalized_path_for_compare(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn paths_are_same_or_child(source: &Path, destination: &Path) -> bool {
    let source = normalized_path_for_compare(source);
    let destination = normalized_path_for_compare(destination);
    destination == source || destination.starts_with(&source)
}

fn available_paste_destination(source: &Path, destination_folder: &Path) -> Option<PathBuf> {
    let file_name = source.file_name()?;
    let mut candidate = destination_folder.join(file_name);
    if !candidate.exists() {
        return Some(candidate);
    }

    let stem = source
        .file_stem()
        .unwrap_or(file_name)
        .to_string_lossy()
        .into_owned();
    let extension = source
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy()));
    let mut index = 2usize;
    loop {
        let suffix = extension.as_deref().unwrap_or("");
        let name = format!("{stem} ({index}){suffix}");
        candidate = destination_folder.join(name);
        if !candidate.exists() {
            return Some(candidate);
        }
        index = index.checked_add(1)?;
    }
}

fn copy_path_for_paste(source: &Path, destination: &Path) -> Result<(), String> {
    let metadata = std::fs::symlink_metadata(source)
        .map_err(|error| format!("Не удалось прочитать «{}»: {error}", source.display()))?;
    if metadata.file_type().is_symlink() {
        return Err(format!(
            "Символические ссылки не поддерживаются: {}",
            source.display()
        ));
    }
    if !metadata.is_dir() {
        return std::fs::copy(source, destination)
            .map(|_| ())
            .map_err(|error| format!("Не удалось скопировать «{}»: {error}", source.display()));
    }

    fn copy_directory(source: &Path, destination: &Path) -> std::io::Result<()> {
        std::fs::create_dir(destination)?;
        let result = (|| {
            for entry in std::fs::read_dir(source)? {
                let entry = entry?;
                let file_type = std::fs::symlink_metadata(entry.path())?.file_type();
                if file_type.is_symlink() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "символические ссылки не поддерживаются",
                    ));
                }
                let child_destination = destination.join(entry.file_name());
                if file_type.is_dir() {
                    copy_directory(&entry.path(), &child_destination)?;
                } else {
                    std::fs::copy(entry.path(), child_destination)?;
                }
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_dir_all(destination);
        }
        result
    }

    copy_directory(source, destination)
        .map_err(|error| format!("Не удалось скопировать «{}»: {error}", source.display()))
}

fn move_path_for_paste(source: &Path, destination: &Path) -> Result<(), String> {
    if let Err(rename_error) = std::fs::rename(source, destination) {
        copy_path_for_paste(source, destination).map_err(|copy_error| {
            format!(
                "Не удалось переместить «{}»: {rename_error}; {copy_error}",
                source.display()
            )
        })?;
        if source.is_dir() {
            std::fs::remove_dir_all(source)
        } else {
            std::fs::remove_file(source)
        }
        .map_err(|error| {
            format!(
                "Элемент скопирован, но исходник «{}» не удалось удалить: {error}",
                source.display()
            )
        })?;
    }
    Ok(())
}

impl eframe::App for MyApp {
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

impl MyApp {
    fn update_dragged_tab_cursor(&mut self, ctx: &egui::Context) {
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

    fn tab_title(tab: &TabState) -> String {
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

    fn render_pane_tree(&mut self, ui: &mut egui::Ui, node: &mut PaneNode, rect: Rect) {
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

    fn process_tab_transfers(&mut self, ctx: &egui::Context) {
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

    fn remove_transferred_tab(&mut self, tab_id: u64) {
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

    fn window_button(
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

    fn toggle_maximize(ctx: &egui::Context) {
        let is_maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
    }

    fn show_settings_window(&self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }

        let settings_open = Arc::clone(&self.settings_open_shared);
        let file_info_visible = Arc::clone(&self.file_info_visible_shared);
        let convert_size_units = Arc::clone(&self.convert_size_units_shared);
        let calculate_folder_sizes = Arc::clone(&self.calculate_folder_sizes_shared);
        let close_window_on_last_tab =
            Arc::clone(&self.close_window_on_last_tab_shared);
        let viewport = egui::ViewportBuilder::default()
            .with_title("Настройки")
            .with_inner_size([360.0, 310.0])
            .with_min_inner_size([360.0, 310.0])
            .with_resizable(false);

        ctx.show_viewport_deferred(
            egui::ViewportId::from_hash_of("folder-page-settings"),
            viewport,
            move |ui, _| {
                if ui.input(|input| input.viewport().close_requested()) {
                    settings_open.store(false, Ordering::Relaxed);
                }

                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::new()
                            .fill(Color32::from_rgb(30, 30, 30))
                            .inner_margin(20.0),
                    )
                    .show(ui, |ui| {
                        ui.heading("Настройки");
                        ui.add_space(12.0);
                        let mut enabled = convert_size_units.load(Ordering::Relaxed);
                        if ui
                            .checkbox(&mut enabled, "Преобразовывать Б в КБ/МБ/ГБ")
                            .changed()
                        {
                            convert_size_units.store(enabled, Ordering::Relaxed);
                        }
                        let mut show_file_info = file_info_visible.load(Ordering::Relaxed);
                        if ui
                            .checkbox(&mut show_file_info, "Показывать сведения о файле")
                            .changed()
                        {
                            file_info_visible.store(show_file_info, Ordering::Relaxed);
                        }
                        let mut calculate_folders = calculate_folder_sizes.load(Ordering::Relaxed);
                        if ui
                            .checkbox(&mut calculate_folders, "Просчитывать вес папок")
                            .changed()
                        {
                            calculate_folder_sizes.store(calculate_folders, Ordering::Relaxed);
                        }
                        ui.add_space(12.0);
                        ui.label("При закрытии всех вкладок:");
                        let mut close_window = close_window_on_last_tab.load(Ordering::Relaxed);
                        let keep_this_pc = ui.radio_value(
                            &mut close_window,
                            false,
                            "оставить 1 открытую вкладку «Этот компьютер»",
                        );
                        let close_app = ui.radio_value(
                            &mut close_window,
                            true,
                            "закрыть окно",
                        );
                        if keep_this_pc.changed() || close_app.changed() {
                            close_window_on_last_tab.store(close_window, Ordering::Relaxed);
                        }
                    });
            },
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WindowButton {
    Customize,
    Settings,
    Minimize,
    Maximize,
    Close,
}

fn paint_item_background(ui: &egui::Ui, rect: Rect, response: &egui::Response, selected: bool) {
    let fill = if selected {
        Color32::from_rgb(70, 96, 130)
    } else if response.hovered() {
        Color32::from_white_alpha(18)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 4.0, fill);
}

fn compact_grid_item_rect(rect: Rect, _icon_size: f32) -> Rect {
    rect.shrink(1.0)
}

fn draw_item_icon(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    cache: &mut HashMap<(PathBuf, bool), Option<egui::TextureHandle>>,
    path: &Path,
    is_dir: bool,
    is_hidden: bool,
    size: f32,
    preview: bool,
) {
    let texture = cache
        .entry((path.to_path_buf(), preview))
        .or_insert_with(|| {
            let image = if is_windows_shortcut(path) {
                load_windows_shortcut_icon(path).or_else(|| load_shell_icon(path))
            } else if is_dir {
                load_custom_folder_icon(path).or_else(|| load_shell_icon(path))
            } else if preview {
                load_shell_thumbnail(path).or_else(|| load_shell_icon(path))
            } else {
                load_shell_icon(path)
            };
            image.map(|image| {
                ctx.load_texture(
                    path.display().to_string(),
                    image,
                    egui::TextureOptions::LINEAR,
                )
            })
        });
    if let Some(texture) = texture {
        let icon_size = fit_icon_size(texture.resolution_vec2(), size);
        let tint = if is_hidden {
            Color32::from_white_alpha(128)
        } else {
            Color32::WHITE
        };
        ui.add(egui::Image::new((texture.id(), icon_size)).tint(tint));
    } else {
        paint_fallback_icon(ui, is_dir, is_hidden, size);
    }
}

fn fit_icon_size(source_size: Vec2, max_size: f32) -> Vec2 {
    let longest_side = source_size.x.max(source_size.y);
    if longest_side <= 0.0 {
        return Vec2::splat(max_size);
    }
    source_size * (max_size / longest_side)
}

fn paint_fallback_icon(ui: &mut egui::Ui, is_dir: bool, is_hidden: bool, size: f32) {
    let scale = size / 24.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    if is_dir {
        let color = icon_opacity(Color32::from_rgb(235, 184, 70), is_hidden);
        ui.painter().rect_filled(
            Rect::from_min_size(
                rect.min + Vec2::new(2.0, 7.0) * scale,
                Vec2::new(20.0, 14.0) * scale,
            ),
            2.0 * scale,
            color,
        );
        ui.painter().rect_filled(
            Rect::from_min_size(
                rect.min + Vec2::new(3.0, 4.0) * scale,
                Vec2::new(9.0, 5.0) * scale,
            ),
            scale,
            color,
        );
    } else {
        let file_rect = Rect::from_min_size(
            rect.min + Vec2::new(5.0, 2.0) * scale,
            Vec2::new(14.0, 20.0) * scale,
        );
        ui.painter().rect_filled(
            file_rect,
            scale,
            icon_opacity(Color32::from_rgb(190, 207, 228), is_hidden),
        );
        for y in [12.0, 16.0, 20.0] {
            ui.painter().line_segment(
                [
                    rect.min + Vec2::new(8.0, y) * scale,
                    rect.min + Vec2::new(16.0, y) * scale,
                ],
                (
                    scale,
                    icon_opacity(Color32::from_rgb(105, 127, 154), is_hidden),
                ),
            );
        }
    }
}

fn icon_opacity(color: Color32, is_hidden: bool) -> Color32 {
    if is_hidden {
        Color32::from_rgba_premultiplied(color.r() / 2, color.g() / 2, color.b() / 2, color.a() / 2)
    } else {
        color
    }
}

#[cfg(windows)]
fn start_page_entries() -> Vec<FileEntry> {
    ('A'..='Z')
        .filter_map(|drive| {
            let path = PathBuf::from(format!(r"{drive}:\"));
            if !path.exists() {
                return None;
            }
            let space = disk_space(&path);
            let name = drive_volume_name(&path)
                .filter(|name| !name.is_empty())
                .map(|name| format!("{name} ({drive}:)"))
                .unwrap_or_else(|| format!("Диск ({drive}:)"));
            Some(FileEntry {
                path,
                name,
                size: space.map(|(used, _)| used),
                total_size: space.map(|(_, total)| total),
                created: None,
                modified: None,
                is_dir: true,
                is_hidden: false,
            })
        })
        .collect()
}

fn start_page_entries_changed(current: &[FileEntry], refreshed: &[FileEntry]) -> bool {
    current.len() != refreshed.len()
        || refreshed.iter().any(|fresh| {
            current
                .iter()
                .find(|entry| entry.path == fresh.path)
                .map_or(true, |entry| {
                    entry.name != fresh.name
                        || entry.size != fresh.size
                        || entry.total_size != fresh.total_size
                        || entry.is_dir != fresh.is_dir
                })
        })
}

#[cfg(windows)]
fn drive_volume_name(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{core::PCWSTR, Win32::Storage::FileSystem::GetVolumeInformationW};

    let path = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let mut name = vec![0_u16; 256];
    unsafe {
        GetVolumeInformationW(
            PCWSTR(path.as_ptr()),
            Some(name.as_mut_slice()),
            None,
            None,
            None,
            None,
        )
        .ok()?;
    }
    let len = name
        .iter()
        .position(|character| *character == 0)
        .unwrap_or(name.len());
    let name = String::from_utf16_lossy(&name[..len]);
    (!name.is_empty()).then_some(name)
}

#[cfg(not(windows))]
fn drive_volume_name(_path: &Path) -> Option<String> {
    None
}

fn is_drive_root(path: &Path) -> bool {
    let components: Vec<_> = path.components().collect();
    matches!(
        components.as_slice(),
        [Component::Prefix(_), Component::RootDir] | [Component::RootDir]
    )
}

#[cfg(windows)]
fn set_drive_volume_name(path: &Path, name: &str) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{core::PCWSTR, Win32::Storage::FileSystem::SetVolumeLabelW};

    if name.contains('\0') {
        return Err(String::from("Название не может содержать нулевой символ."));
    }

    let path = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let name = name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    unsafe {
        SetVolumeLabelW(PCWSTR(path.as_ptr()), PCWSTR(name.as_ptr()))
            .map_err(|error| error.to_string())
    }
}

#[cfg(not(windows))]
fn set_drive_volume_name(_path: &Path, _name: &str) -> Result<(), String> {
    Err(String::from(
        "Переименование дисков доступно только в Windows.",
    ))
}

#[cfg(windows)]
fn disk_space(path: &Path) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{core::PCWSTR, Win32::Storage::FileSystem::GetDiskFreeSpaceExW};

    let path = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let mut total = 0_u64;
    let mut free = 0_u64;
    unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(path.as_ptr()),
            None,
            Some(&mut total),
            Some(&mut free),
        )
        .ok()?;
    }
    Some((total.saturating_sub(free), total))
}

#[cfg(not(windows))]
fn start_page_entries() -> Vec<FileEntry> {
    vec![FileEntry {
        path: PathBuf::from("/"),
        name: "Корневая папка".to_owned(),
        size: None,
        total_size: None,
        created: None,
        modified: None,
        is_dir: true,
        is_hidden: false,
    }]
}

fn read_folder_snapshot(folder: &Path) -> Result<Vec<FolderSnapshotEntry>, String> {
    let directory = std::fs::read_dir(folder)
        .map_err(|error| format!("Не удалось прочитать папку {}: {error}", folder.display()))?;
    let mut entries = Vec::new();

    for item in directory {
        let item = match item {
            Ok(item) => item,
            Err(_) => continue,
        };
        let is_dir = item
            .file_type()
            .map(|file_type| file_type.is_dir())
            .unwrap_or(false);
        let metadata = item.metadata().ok();
        entries.push(FolderSnapshotEntry {
            path: item.path(),
            is_dir,
            modified: metadata
                .as_ref()
                .and_then(|metadata| metadata.modified().ok()),
            len: metadata.map(|metadata| metadata.len()).unwrap_or(0),
        });
    }

    entries.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(entries)
}

fn read_folder(
    folder: &Path,
    calculate_folder_sizes: bool,
) -> Result<(Vec<FileEntry>, Vec<PathBuf>), String> {
    let directory = std::fs::read_dir(folder)
        .map_err(|error| format!("Не удалось прочитать папку {}: {error}", folder.display()))?;
    let mut entries = Vec::new();
    let mut warnings = Vec::new();
    for item in directory {
        let item = match item {
            Ok(item) => item,
            Err(_) => {
                warnings.push(folder.to_path_buf());
                continue;
            }
        };
        let path = item.path();
        let file_type = match item.file_type() {
            Ok(file_type) => file_type,
            Err(_) => {
                warnings.push(path);
                continue;
            }
        };
        let is_dir = if is_windows_shortcut(&path) {
            resolve_windows_shortcut(&path)
                .map(|target| target.is_dir())
                .unwrap_or(false)
        } else {
            file_type.is_dir()
        };
        let metadata = item.metadata().ok();
        let is_hidden = is_hidden_file(&path, metadata.as_ref());
        let created = metadata
            .as_ref()
            .and_then(|metadata| metadata.created().ok());
        let modified = metadata
            .as_ref()
            .and_then(|metadata| metadata.modified().ok());
        let size = if !is_dir {
            metadata
                .as_ref()
                .map(|metadata| metadata.len())
                .or_else(|| {
                    warnings.push(path.clone());
                    None
                })
        } else {
            None
        };
        entries.push(FileEntry {
            name: item.file_name().to_string_lossy().into_owned(),
            path,
            size,
            total_size: None,
            created,
            modified,
            is_dir,
            is_hidden,
        });
    }
    if calculate_folder_sizes {
        let directories = entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.is_dir)
            .map(|(index, entry)| (index, entry.path.clone()))
            .collect::<Vec<_>>();
        let worker_count = std::thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(1)
            .min(directories.len());
        if worker_count > 0 {
            let next_directory = AtomicUsize::new(0);
            let results = std::thread::scope(|scope| {
                let workers = (0..worker_count)
                    .map(|_| {
                        scope.spawn(|| {
                            let mut results = Vec::new();
                            loop {
                                let index = next_directory.fetch_add(1, Ordering::Relaxed);
                                let Some((entry_index, path)) = directories.get(index) else {
                                    break;
                                };
                                let mut directory_warnings = Vec::new();
                                let size = directory_size(path, &mut directory_warnings);
                                results.push((*entry_index, size, directory_warnings));
                            }
                            results
                        })
                    })
                    .collect::<Vec<_>>();
                workers
                    .into_iter()
                    .flat_map(|worker| worker.join().expect("folder-size worker panicked"))
                    .collect::<Vec<_>>()
            });
            for (entry_index, size, directory_warnings) in results {
                entries[entry_index].size = Some(size);
                warnings.extend(directory_warnings);
            }
        }
    }
    entries.sort_by(|left, right| {
        right
            .is_dir
            .cmp(&left.is_dir)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    Ok((entries, warnings))
}

fn sidebar_row_rect(ui: &mut egui::Ui, height: f32, content_width: f32) -> Rect {
    let width = ui.available_width().max(content_width);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    rect
}

fn paint_sidebar_icon(
    ui: &egui::Ui,
    cache: &mut HashMap<PathBuf, Option<egui::TextureHandle>>,
    pending: &mut HashSet<PathBuf>,
    sender: &Sender<ShellTask>,
    path: &Path,
    row_rect: Rect,
    is_hidden: bool,
) {
    let cache_path = path.to_path_buf();
    if !cache.contains_key(&cache_path) && pending.insert(cache_path.clone()) {
        if sender
            .send(ShellTask::SidebarIcon(cache_path.clone()))
            .is_err()
        {
            pending.remove(&cache_path);
        }
    }
    let icon_rect = Rect::from_center_size(
        egui::pos2(row_rect.left() + 34.0, row_rect.center().y),
        Vec2::splat(16.0),
    );
    if let Some(Some(texture)) = cache.get(&cache_path) {
        ui.painter().image(
            texture.id(),
            icon_rect,
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            if is_hidden {
                Color32::from_white_alpha(128)
            } else {
                Color32::WHITE
            },
        );
    } else {
        let path_text = path.to_string_lossy().to_lowercase();
        let center = icon_rect.center();
        if path_text.contains("679f85cb") {
            ui.painter().text(
                center,
                egui::Align2::CENTER_CENTER,
                "★",
                egui::FontId::proportional(17.0),
                Color32::from_rgb(0, 174, 239),
            );
            return;
        }
        if path_text.contains("20d04fe0") {
            let screen = Rect::from_center_size(center, Vec2::new(14.0, 10.0));
            ui.painter()
                .rect_filled(screen, 1.0, Color32::from_rgb(49, 174, 229));
            ui.painter().line_segment(
                [
                    egui::pos2(center.x, center.y + 5.0),
                    egui::pos2(center.x, center.y + 7.0),
                ],
                egui::Stroke::new(1.5, Color32::from_rgb(190, 210, 220)),
            );
            ui.painter().line_segment(
                [
                    egui::pos2(center.x - 4.0, center.y + 7.0),
                    egui::pos2(center.x + 4.0, center.y + 7.0),
                ],
                egui::Stroke::new(1.5, Color32::from_rgb(190, 210, 220)),
            );
            return;
        }
        if path_text.contains("f02c1a0d") {
            let color = Color32::from_rgb(67, 174, 220);
            for point in [
                center + Vec2::new(-4.0, -2.0),
                center + Vec2::new(4.0, -2.0),
                center + Vec2::new(0.0, 4.0),
            ] {
                ui.painter()
                    .circle_filled(point, 2.2, Color32::from_rgb(20, 20, 20));
                ui.painter()
                    .circle_stroke(point, 2.2, egui::Stroke::new(1.5, color));
            }
            ui.painter().line_segment(
                [
                    center + Vec2::new(-2.2, -2.0),
                    center + Vec2::new(2.2, -2.0),
                ],
                egui::Stroke::new(1.2, color),
            );
            ui.painter().line_segment(
                [center + Vec2::new(-3.0, 0.0), center + Vec2::new(-1.0, 2.0)],
                egui::Stroke::new(1.2, color),
            );
            ui.painter().line_segment(
                [center + Vec2::new(3.0, 0.0), center + Vec2::new(1.0, 2.0)],
                egui::Stroke::new(1.2, color),
            );
            return;
        }
        if path_text.starts_with(r"\\wsl.localhost") {
            ui.painter().circle_filled(
                center + Vec2::new(0.0, 1.0),
                6.5,
                Color32::from_rgb(25, 25, 25),
            );
            ui.painter()
                .circle_filled(center + Vec2::new(0.0, -4.0), 4.0, Color32::WHITE);
            ui.painter().circle_filled(
                center + Vec2::new(0.0, 1.0),
                2.0,
                Color32::from_rgb(25, 25, 25),
            );
            ui.painter().circle_filled(
                center + Vec2::new(-3.5, 6.0),
                1.5,
                Color32::from_rgb(240, 180, 40),
            );
            ui.painter().circle_filled(
                center + Vec2::new(3.5, 6.0),
                1.5,
                Color32::from_rgb(240, 180, 40),
            );
            return;
        }
        let alpha = if is_hidden { 128 } else { 255 };
        let folder = Rect::from_min_size(
            egui::pos2(icon_rect.left() + 1.0, icon_rect.top() + 4.0),
            Vec2::new(14.0, 10.0),
        );
        ui.painter().rect_filled(
            folder,
            2.0,
            Color32::from_rgba_unmultiplied(235, 184, 70, alpha),
        );
    }
}

fn paint_sidebar_chevron(ui: &egui::Ui, rect: Rect, expanded: bool, section: bool, indent: f32) {
    let center = egui::pos2(rect.left() + indent + 10.0, rect.center().y);
    let color = if section {
        Color32::WHITE
    } else {
        Color32::from_rgb(190, 190, 190)
    };
    let (first, second, third) = if expanded {
        (
            egui::pos2(center.x - 3.0, center.y - 1.5),
            egui::pos2(center.x, center.y + 1.5),
            egui::pos2(center.x + 3.0, center.y - 1.5),
        )
    } else {
        (
            egui::pos2(center.x - 1.5, center.y - 3.0),
            egui::pos2(center.x + 1.5, center.y),
            egui::pos2(center.x - 1.5, center.y + 3.0),
        )
    };
    let stroke = egui::Stroke::new(1.5, color);
    ui.painter().line_segment([first, second], stroke);
    ui.painter().line_segment([second, third], stroke);
}

fn paint_sidebar_pin(ui: &egui::Ui, center: egui::Pos2) {
    ui.painter().text(
        center,
        egui::Align2::CENTER_CENTER,
        "📌",
        egui::FontId::proportional(14.0),
        Color32::WHITE,
    );
}

fn user_folder(name: &str) -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|profile| PathBuf::from(profile).join(name))
}

fn prioritize_quick_access_folders(folders: &mut [context_menu::QuickAccessFolder]) {
    let preferred = ["Desktop", "Downloads", "Documents"]
        .into_iter()
        .filter_map(user_folder)
        .map(|path| path.to_string_lossy().to_lowercase())
        .collect::<Vec<_>>();
    folders.sort_by_key(|folder| {
        let path = PathBuf::from(&folder.path).to_string_lossy().to_lowercase();
        preferred
            .iter()
            .position(|preferred| preferred == &path)
            .unwrap_or(preferred.len())
    });
}

#[cfg(windows)]
fn list_wsl_distributions() -> Result<Vec<String>, String> {
    let output = std::process::Command::new("wsl.exe")
        .args(["--list", "--quiet"])
        .output()
        .map_err(|error| format!("Не удалось получить список дистрибутивов WSL: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Команда wsl.exe --list --quiet завершилась с ошибкой (код {:?}).",
            output.status.code()
        ));
    }
    let utf16 = output
        .stdout
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect::<Vec<_>>();
    let distributions = String::from_utf16_lossy(&utf16)
        .trim_start_matches('\u{feff}')
        .lines()
        .map(|line| line.trim().trim_matches('\0').to_owned())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();
    if distributions.is_empty() {
        return Err(String::from("WSL не сообщил установленные дистрибутивы."));
    }
    Ok(distributions)
}

#[cfg(not(windows))]
fn list_wsl_distributions() -> Result<Vec<String>, String> {
    Ok(Vec::new())
}

fn sidebar_child_directories(path: &Path) -> Vec<PathBuf> {
    let mut directories = std::fs::read_dir(path)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|entry| entry.is_dir())
        .collect::<Vec<_>>();
    directories.sort_by_key(|entry| {
        entry
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
    });
    directories
}

#[cfg(windows)]
fn is_hidden_file(_path: &Path, metadata: Option<&std::fs::Metadata>) -> bool {
    use std::os::windows::fs::MetadataExt;

    metadata.is_some_and(|metadata| metadata.file_attributes() & 0x2 != 0)
}

#[cfg(not(windows))]
fn is_hidden_file(path: &Path, _metadata: Option<&std::fs::Metadata>) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'))
}

fn directory_size(folder: &Path, warnings: &mut Vec<PathBuf>) -> u64 {
    let directory = match std::fs::read_dir(folder) {
        Ok(directory) => directory,
        Err(_) => {
            warnings.push(folder.to_path_buf());
            return 0;
        }
    };
    let mut total_size = 0_u64;
    for item in directory {
        let item = match item {
            Ok(item) => item,
            Err(_) => {
                warnings.push(folder.to_path_buf());
                continue;
            }
        };
        let path = item.path();
        let file_type = match item.file_type() {
            Ok(file_type) => file_type,
            Err(_) => {
                warnings.push(path);
                continue;
            }
        };
        let size = if file_type.is_dir() {
            directory_size(&path, warnings)
        } else {
            match item.metadata() {
                Ok(metadata) => metadata.len(),
                Err(_) => {
                    warnings.push(path);
                    continue;
                }
            }
        };
        total_size = total_size.saturating_add(size);
    }
    total_size
}

fn compare_optional_time(
    left: Option<SystemTime>,
    right: Option<SystemTime>,
) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (left, right) {
        (Some(left), Some(right)) => left.cmp(&right),
        (Some(_), None) => Ordering::Greater,
        (None, Some(_)) => Ordering::Less,
        (None, None) => Ordering::Equal,
    }
}

fn file_type_key(entry: &FileEntry) -> String {
    if entry.is_dir {
        return String::from("папка");
    }
    entry
        .path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .filter(|extension| !extension.is_empty())
        .unwrap_or_else(|| String::from("без расширения"))
}

fn drive_sort_key(entry: &FileEntry) -> Option<char> {
    let path = entry.path.as_os_str().to_string_lossy();
    let mut chars = path.chars();
    let drive = chars.next()?.to_ascii_uppercase();
    if !drive.is_ascii_alphabetic() || chars.next() != Some(':') {
        return None;
    }
    Some(drive)
}

fn group_key(entry: &FileEntry, grouping: GroupingCriterion) -> String {
    match grouping {
        GroupingCriterion::None => String::new(),
        GroupingCriterion::Name => entry
            .name
            .chars()
            .next()
            .map(|character| character.to_uppercase().collect())
            .unwrap_or_else(|| String::from("#")),
        GroupingCriterion::FileType => file_type_key(entry),
        GroupingCriterion::Weight if entry.is_dir => String::from("Папки"),
        GroupingCriterion::Weight => match entry.size {
            Some(size) if size < 1024 => String::from("До 1 КБ"),
            Some(size) if size < 1024 * 1024 => String::from("1 КБ – 1 МБ"),
            Some(size) if size < 1024 * 1024 * 1024 => String::from("1 МБ – 1 ГБ"),
            Some(_) => String::from("Более 1 ГБ"),
            None => String::from("Размер неизвестен"),
        },
    }
}

fn group_title(entry: &FileEntry, grouping: GroupingCriterion) -> String {
    let value = group_key(entry, grouping);
    match grouping {
        GroupingCriterion::None => String::new(),
        GroupingCriterion::Name => format!("Имя: {value}"),
        GroupingCriterion::FileType => format!("Тип файла: {value}"),
        GroupingCriterion::Weight => format!("Размер: {value}"),
    }
}

fn is_group_start(entries: &[FileEntry], index: usize, grouping: GroupingCriterion) -> bool {
    grouping != GroupingCriterion::None
        && (index == 0
            || group_key(&entries[index - 1], grouping) != group_key(&entries[index], grouping))
}

fn paint_group_label(ui: &egui::Ui, rect: Rect, entry: &FileEntry, grouping: GroupingCriterion) {
    ui.painter().with_clip_rect(rect).text(
        rect.left_top() + Vec2::new(6.0, 4.0),
        egui::Align2::LEFT_TOP,
        group_title(entry, grouping),
        egui::FontId::proportional(10.0),
        Color32::LIGHT_BLUE,
    );
}

fn paint_list_sort_arrow(ui: &egui::Ui, rect: Rect, direction: SortDirection) {
    let center = egui::pos2(rect.right() - 12.0, rect.center().y);
    let points = match direction {
        SortDirection::Ascending => vec![
            egui::pos2(center.x - 4.0, center.y + 3.0),
            egui::pos2(center.x, center.y - 4.0),
            egui::pos2(center.x + 4.0, center.y + 3.0),
        ],
        SortDirection::Descending => vec![
            egui::pos2(center.x - 4.0, center.y - 3.0),
            egui::pos2(center.x, center.y + 4.0),
            egui::pos2(center.x + 4.0, center.y - 3.0),
        ],
    };
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        Color32::LIGHT_GRAY,
        egui::Stroke::NONE,
    ));
}

fn format_file_type(entry: &FileEntry) -> String {
    if entry.is_dir {
        return String::from("Папка");
    }
    entry
        .path
        .extension()
        .and_then(|extension| extension.to_str())
        .filter(|extension| !extension.is_empty())
        .map(|extension| extension.to_uppercase())
        .unwrap_or_else(|| String::from("Файл"))
}

fn format_media_duration(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let seconds = seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

fn is_media_file(path: &Path) -> bool {
    const MEDIA_EXTENSIONS: &[&str] = &[
        "mp4", "m4v", "mov", "avi", "mkv", "webm", "wmv", "flv", "mpeg", "mpg", "ts", "m2ts",
        "vob", "3gp", "mp3", "wav", "m4a", "aac", "flac", "ogg", "opus", "wma",
    ];
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            let extension = extension.to_ascii_lowercase();
            MEDIA_EXTENSIONS.contains(&extension.as_str())
        })
        .unwrap_or(false)
}

fn platform_media_info(path: &Path) -> MediaInfo {
    platform_media_info_shell(path)
}

fn video_frame_rate_from_property(value: u32) -> Option<f64> {
    (value > 0).then(|| f64::from(value) / 1000.0)
}

#[cfg(windows)]
fn platform_media_info_shell(path: &Path) -> MediaInfo {
    use std::os::windows::ffi::OsStrExt;
    use std::time::Duration;

    use windows::{
        core::PCWSTR,
        Win32::{
            Storage::EnhancedStorage::{
                PKEY_Audio_EncodingBitrate, PKEY_Media_Duration, PKEY_Video_EncodingBitrate,
                PKEY_Video_FrameHeight, PKEY_Video_FrameRate, PKEY_Video_FrameWidth,
            },
            System::Com::{CoInitializeEx, CoUninitialize, IBindCtx, COINIT_APARTMENTTHREADED},
            UI::Shell::PropertiesSystem::{
                IPropertyStore, SHGetPropertyStoreFromParsingName, GPS_DEFAULT,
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

    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _apartment = ComApartment(initialized.is_ok());
        if initialized.is_err() {
            return MediaInfo::default();
        }

        let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let Ok(store) = SHGetPropertyStoreFromParsingName::<_, Option<&IBindCtx>, IPropertyStore>(
            PCWSTR(wide_path.as_ptr()),
            None,
            GPS_DEFAULT,
        ) else {
            return MediaInfo::default();
        };

        let duration = store
            .GetValue(&PKEY_Media_Duration)
            .ok()
            .and_then(|value| u64::try_from(&value).ok())
            .map(|ticks| Duration::from_nanos(ticks.saturating_mul(100)))
            .map(|duration| duration.as_secs());
        let width = store
            .GetValue(&PKEY_Video_FrameWidth)
            .ok()
            .and_then(|value| u32::try_from(&value).ok());
        let height = store
            .GetValue(&PKEY_Video_FrameHeight)
            .ok()
            .and_then(|value| u32::try_from(&value).ok());
        let frame_rate = store
            .GetValue(&PKEY_Video_FrameRate)
            .ok()
            .and_then(|value| u32::try_from(&value).ok())
            .and_then(video_frame_rate_from_property);
        let video_bitrate = store
            .GetValue(&PKEY_Video_EncodingBitrate)
            .ok()
            .and_then(|value| u32::try_from(&value).ok());
        let audio_bitrate = store
            .GetValue(&PKEY_Audio_EncodingBitrate)
            .ok()
            .and_then(|value| u32::try_from(&value).ok())
            .filter(|bps| *bps > 0);
        let video_bitrate = video_bitrate.filter(|bps| *bps > 0);

        MediaInfo {
            duration_seconds: duration,
            video_resolution: width.zip(height).filter(|(w, h)| *w > 0 && *h > 0),
            video_frame_rate: frame_rate,
            audio_bitrate_kbps: audio_bitrate.map(|bps| (u64::from(bps) + 500) / 1000),
            video_bitrate_kbps: video_bitrate.map(|bps| (u64::from(bps) + 500) / 1000),
        }
    }
}

#[cfg(not(windows))]
fn platform_media_info_shell(_path: &Path) -> MediaInfo {
    MediaInfo::default()
}

fn format_modified_time(time: Option<SystemTime>) -> String {
    let Some(time) = time else {
        return String::from("-");
    };
    let Ok(duration) = time.duration_since(SystemTime::UNIX_EPOCH) else {
        return String::from("-");
    };
    let seconds = duration.as_secs() as i64;
    let days = seconds.div_euclid(86400);
    let seconds_of_day = seconds.rem_euclid(86400);

    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    let hour = seconds_of_day / 3600;
    let minute = (seconds_of_day % 3600) / 60;
    format!("{day:02}.{month:02}.{year:04} {hour:02}:{minute:02}")
}

fn format_size(size: u64, convert_units: bool) -> String {
    if !convert_units {
        return format!("{size} Б");
    }
    const UNITS: [&str; 6] = ["Б", "КБ", "МБ", "ГБ", "ТБ", "ПБ"];
    let mut value = size as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

fn file_info_detail_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(label).color(Color32::from_gray(160)));
        ui.add(egui::Label::new(value).wrap().selectable(true));
    });
    ui.add_space(6.0);
}

fn format_disk_size(size: u64, convert_units: bool) -> String {
    if !convert_units {
        return format!("{size} Б");
    }
    const UNITS: [&str; 5] = ["Б", "КБ", "МБ", "ГБ", "ТБ"];
    let mut value = size as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit >= 3 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn show_drive_usage(ui: &mut egui::Ui, entry: &FileEntry, convert_units: bool) {
    match (entry.size, entry.total_size) {
        (Some(used), Some(total)) if total > 0 => {
            let fraction = used as f32 / total as f32;
            let free = total.saturating_sub(used);
            ui.add(egui::ProgressBar::new(fraction.clamp(0.0, 1.0)).animate(false));
            ui.label(format!(
                "{} свободно из {}",
                format_disk_size(free, convert_units),
                format_disk_size(total, convert_units)
            ));
        }
        _ => {
            ui.colored_label(Color32::GRAY, "Ёмкость недоступна");
        }
    }
}

struct PathSegment {
    label: String,
    target: NavigationTarget,
}

#[derive(Clone)]
enum NavigationTarget {
    ThisComputer,
    Folder(PathBuf),
}

fn path_segments(path: &Path) -> Vec<PathSegment> {
    let mut current_path = PathBuf::new();
    let mut segments = vec![PathSegment {
        label: "Этот компьютер".to_owned(),
        target: NavigationTarget::ThisComputer,
    }];

    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                current_path.push(prefix.as_os_str());
                segments.push(PathSegment {
                    label: prefix.as_os_str().to_string_lossy().into_owned(),
                    target: NavigationTarget::Folder(current_path.clone()),
                });
            }
            Component::RootDir => {
                current_path.push(component.as_os_str());
                if let Some(prefix) = segments.last_mut() {
                    prefix.label.push(std::path::MAIN_SEPARATOR);
                    prefix.target = NavigationTarget::Folder(current_path.clone());
                } else {
                    segments.push(PathSegment {
                        label: component.as_os_str().to_string_lossy().into_owned(),
                        target: NavigationTarget::Folder(current_path.clone()),
                    });
                }
            }
            Component::CurDir => {
                current_path.push(component.as_os_str());
                segments.push(PathSegment {
                    label: ".".to_owned(),
                    target: NavigationTarget::Folder(current_path.clone()),
                });
            }
            Component::ParentDir => {
                current_path.push(component.as_os_str());
                segments.push(PathSegment {
                    label: "..".to_owned(),
                    target: NavigationTarget::Folder(current_path.clone()),
                });
            }
            Component::Normal(name) => {
                current_path.push(name);
                segments.push(PathSegment {
                    label: name.to_string_lossy().into_owned(),
                    target: NavigationTarget::Folder(current_path.clone()),
                });
            }
        }
    }

    if segments.len() == 1 {
        segments.push(PathSegment {
            label: path.to_string_lossy().into_owned(),
            target: NavigationTarget::Folder(path.to_path_buf()),
        });
    }
    segments
}

fn breadcrumb_button_width(ui: &egui::Ui, label: &str) -> f32 {
    let font_id = egui::TextStyle::Button.resolve(ui.style());
    let text_width = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font_id, Color32::WHITE)
        .size()
        .x;
    (text_width + 8.0).max(24.0)
}

fn ancestor_paths(path: &Path) -> Vec<PathBuf> {
    path.ancestors()
        .skip(1)
        .filter(|ancestor| !ancestor.as_os_str().is_empty())
        .take(8)
        .map(Path::to_path_buf)
        .collect()
}

fn folder_segment_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

fn breadcrumb_subfolders(path: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(path) else {
        return Vec::new();
    };
    let mut folders = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            entry
                .file_type()
                .ok()
                .filter(|file_type| file_type.is_dir())
                .map(|_| entry.path())
        })
        .collect::<Vec<_>>();
    folders.sort_by(|left, right| {
        left.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
            .cmp(
                &right
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase(),
            )
    });
    folders
}

fn is_windows_shortcut(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
}

fn shortcut_display_name(name: &str) -> &str {
    let extension_start = name.len().saturating_sub(4);
    if name
        .get(extension_start..)
        .is_some_and(|extension| extension.eq_ignore_ascii_case(".lnk"))
    {
        &name[..extension_start]
    } else {
        name
    }
}

#[cfg(windows)]
fn resolve_windows_shortcut(path: &Path) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::{Interface, GUID, PCWSTR},
        Win32::{
            Foundation::HWND,
            Storage::FileSystem::WIN32_FIND_DATAW,
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile,
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
            },
            UI::Shell::IShellLinkW,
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

    let wide_path = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _apartment = ComApartment(initialized.is_ok());
        let shell_link: IShellLinkW = CoCreateInstance(
            &GUID::from_u128(0x00021401_0000_0000_c000_000000000046),
            None,
            CLSCTX_INPROC_SERVER,
        )
        .ok()?;
        let persist_file: IPersistFile = shell_link.cast().ok()?;
        persist_file
            .Load(PCWSTR(wide_path.as_ptr()), STGM_READ)
            .ok()?;
        let _ = shell_link.Resolve(HWND::default(), 0);

        let mut target = [0u16; 32768];
        let mut find_data = WIN32_FIND_DATAW::default();
        shell_link.GetPath(&mut target, &mut find_data, 0x2).ok()?;

        let length = target
            .iter()
            .position(|character| *character == 0)
            .unwrap_or(target.len());
        let target = String::from_utf16_lossy(&target[..length]);
        if target.is_empty() {
            None
        } else {
            Some(PathBuf::from(target))
        }
    }
}

#[cfg(not(windows))]
fn resolve_windows_shortcut(_path: &Path) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
fn load_shell_icon(path: &Path) -> Option<egui::ColorImage> {
    load_shell_image(path, true)
}

#[cfg(windows)]
fn load_sidebar_shell_icon(path: &Path) -> Option<egui::ColorImage> {
    use std::{mem::size_of, os::windows::ffi::OsStrExt};
    use windows::{
        core::PCWSTR,
        Win32::{
            Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES,
            UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON},
        },
    };

    let wide_path = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    unsafe {
        let mut shell_info = SHFILEINFOW::default();
        let result = SHGetFileInfoW(
            PCWSTR(wide_path.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut shell_info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_SMALLICON,
        );
        if result == 0 || shell_info.hIcon.is_invalid() {
            return None;
        }
        hicon_to_image(shell_info.hIcon)
    }
}

#[cfg(windows)]
fn load_custom_folder_icon(path: &Path) -> Option<egui::ColorImage> {
    use std::{fs, os::windows::ffi::OsStrExt};
    use windows::{
        core::PCWSTR,
        Win32::UI::WindowsAndMessaging::{LoadImageW, IMAGE_ICON, LR_LOADFROMFILE},
    };

    let desktop_ini = fs::read(path.join("desktop.ini")).ok()?;
    let contents = if let Some(utf16) = desktop_ini.strip_prefix(&[0xff, 0xfe]) {
        String::from_utf16_lossy(
            &utf16
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect::<Vec<_>>(),
        )
    } else {
        String::from_utf8_lossy(&desktop_ini).into_owned()
    };
    let icon_path = folder_icon_path_from_ini(path, &contents)?;
    if !icon_path.is_file() {
        return None;
    }
    let wide_path = icon_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();

    unsafe {
        let icon = LoadImageW(
            None,
            PCWSTR(wide_path.as_ptr()),
            IMAGE_ICON,
            64,
            64,
            LR_LOADFROMFILE,
        )
        .ok()?;
        hicon_to_image(windows::Win32::UI::WindowsAndMessaging::HICON(icon.0))
    }
}

#[cfg(not(windows))]
fn load_custom_folder_icon(_path: &Path) -> Option<egui::ColorImage> {
    None
}

fn folder_icon_path_from_ini(directory: &Path, contents: &str) -> Option<PathBuf> {
    let mut in_shell_class_info = false;
    for line in contents.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.starts_with('[') && line.ends_with(']') {
            in_shell_class_info = line[1..line.len() - 1].eq_ignore_ascii_case(".ShellClassInfo");
            continue;
        }
        if !in_shell_class_info {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case("IconResource")
            && !key.trim().eq_ignore_ascii_case("IconFile")
        {
            continue;
        }
        let value = value.trim().trim_matches('"');
        let icon_path = value
            .rsplit_once(',')
            .filter(|(_, index)| index.trim().parse::<i32>().is_ok())
            .map_or(value, |(path, _)| path.trim().trim_matches('"'));
        let icon_path = PathBuf::from(icon_path);
        let icon_path = if icon_path.is_absolute() {
            icon_path
        } else {
            directory.join(icon_path)
        };
        return Some(icon_path);
    }
    None
}

#[cfg(windows)]
fn load_windows_shortcut_icon(path: &Path) -> Option<egui::ColorImage> {
    use std::{mem::size_of, os::windows::ffi::OsStrExt};
    use windows::{
        core::PCWSTR,
        Win32::{
            Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES,
            UI::Shell::{
                SHGetFileInfoW, SHFILEINFOW, SHGFI_ADDOVERLAYS, SHGFI_ICON, SHGFI_LARGEICON,
            },
        },
    };

    let wide_path = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    unsafe {
        let mut shell_info = SHFILEINFOW::default();
        let result = SHGetFileInfoW(
            PCWSTR(wide_path.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut shell_info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON | SHGFI_ADDOVERLAYS,
        );
        if result == 0 || shell_info.hIcon.is_invalid() {
            return None;
        }
        hicon_to_image(shell_info.hIcon)
    }
}

#[cfg(windows)]
fn hicon_to_image(
    icon: windows::Win32::UI::WindowsAndMessaging::HICON,
) -> Option<egui::ColorImage> {
    use windows::Win32::{
        Graphics::Gdi::{DeleteObject, HBITMAP},
        UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO},
    };

    struct ShellIcon(HICON);
    impl Drop for ShellIcon {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyIcon(self.0);
            }
        }
    }

    struct Bitmap(HBITMAP);
    impl Drop for Bitmap {
        fn drop(&mut self) {
            unsafe {
                let _ = DeleteObject(self.0.into());
            }
        }
    }

    let icon = ShellIcon(icon);
    let mut icon_info = ICONINFO::default();
    unsafe { GetIconInfo(icon.0, &mut icon_info).ok()? };
    if icon_info.hbmColor.is_invalid() {
        return None;
    }
    let color_bitmap = Bitmap(icon_info.hbmColor);
    let _mask_bitmap = (!icon_info.hbmMask.is_invalid()).then(|| Bitmap(icon_info.hbmMask));
    color_bitmap_to_image(color_bitmap.0)
}

#[cfg(not(windows))]
fn load_windows_shortcut_icon(_path: &Path) -> Option<egui::ColorImage> {
    None
}

#[cfg(windows)]
fn color_bitmap_to_image(
    bitmap: windows::Win32::Graphics::Gdi::HBITMAP,
) -> Option<egui::ColorImage> {
    use std::mem::size_of;
    use windows::Win32::Graphics::Gdi::{
        GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        DIB_RGB_COLORS,
    };

    unsafe {
        let mut bitmap_info = BITMAP::default();
        if GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some((&mut bitmap_info as *mut BITMAP).cast()),
        ) != size_of::<BITMAP>() as i32
            || bitmap_info.bmWidth <= 0
            || bitmap_info.bmHeight <= 0
        {
            return None;
        }
        let width = bitmap_info.bmWidth as usize;
        let height = bitmap_info.bmHeight as usize;
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: bitmap_info.bmWidth,
                biHeight: -bitmap_info.bmHeight,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0_u8; width * height * 4];
        let dc = GetDC(None);
        if dc.is_invalid() {
            return None;
        }
        let copied = GetDIBits(
            dc,
            bitmap,
            0,
            height as u32,
            Some(bgra.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = ReleaseDC(None, dc);
        if copied == 0 {
            return None;
        }
        let mut rgba = Vec::with_capacity(bgra.len());
        for pixel in bgra.chunks_exact(4) {
            rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
        }
        Some(egui::ColorImage::from_rgba_unmultiplied(
            [width, height],
            &rgba,
        ))
    }
}

#[cfg(windows)]
fn load_shell_thumbnail(path: &Path) -> Option<egui::ColorImage> {
    load_shell_image(path, false)
}

#[cfg(windows)]
fn load_shell_image(path: &Path, icon_only: bool) -> Option<egui::ColorImage> {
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

    const ICON_SIZE: i32 = 256;
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _apartment = ComApartment(initialized.is_ok());
        let wide_path = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let shell_item = SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(
            PCWSTR(wide_path.as_ptr()),
            None,
        )
        .ok()?;
        let size = SIZE {
            cx: ICON_SIZE,
            cy: ICON_SIZE,
        };
        let flags = if icon_only {
            SIIGBF_RESIZETOFIT | SIIGBF_ICONONLY
        } else {
            SIIGBF_RESIZETOFIT
        };
        let bitmap = shell_item.GetImage(size, flags).ok()?;
        let bitmap = Bitmap(bitmap);
        let mut bitmap_info = BITMAP::default();
        if GetObjectW(
            bitmap.0.into(),
            size_of::<BITMAP>() as i32,
            Some((&mut bitmap_info as *mut BITMAP).cast()),
        ) != size_of::<BITMAP>() as i32
            || bitmap_info.bmWidth <= 0
            || bitmap_info.bmHeight <= 0
        {
            return None;
        }
        let width = bitmap_info.bmWidth as usize;
        let height = bitmap_info.bmHeight as usize;
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: bitmap_info.bmWidth,
                biHeight: -bitmap_info.bmHeight,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0_u8; width * height * 4];
        let dc = GetDC(None);
        if dc.is_invalid() {
            return None;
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
            return None;
        }
        let mut rgba = Vec::with_capacity(bgra.len());
        for pixel in bgra.chunks_exact(4) {
            rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
        }
        Some(egui::ColorImage::from_rgba_unmultiplied(
            [width, height],
            &rgba,
        ))
    }
}

#[cfg(not(windows))]
fn load_shell_icon(_path: &Path) -> Option<egui::ColorImage> {
    None
}

#[cfg(not(windows))]
fn load_sidebar_shell_icon(_path: &Path) -> Option<egui::ColorImage> {
    None
}

#[cfg(not(windows))]
fn load_shell_thumbnail(_path: &Path) -> Option<egui::ColorImage> {
    None
}

fn treemap_layout(entries: &[FileEntry], bounds: Rect) -> Vec<(usize, Rect)> {
    if entries.is_empty() || bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return Vec::new();
    }
    let weights: Vec<f64> = entries
        .iter()
        .map(|entry| entry.size.unwrap_or(1).max(1) as f64)
        .collect();
    let mut remaining_weight: f64 = weights.iter().sum();
    let mut remaining = bounds;
    let mut layouts = Vec::with_capacity(entries.len());
    let mut row = Vec::new();
    let mut row_weight = 0.0;
    let mut index = 0;
    while index < entries.len() {
        let short_side = remaining.width().min(remaining.height()) as f64;
        let candidate_weight = weights[index];
        if row.is_empty()
            || worst_row(&row, &weights, row_weight + candidate_weight, short_side)
                <= worst_row(&row, &weights, row_weight, short_side)
        {
            row.push(index);
            row_weight += candidate_weight;
            index += 1;
        } else {
            place_row(
                &mut layouts,
                &row,
                &weights,
                row_weight,
                &mut remaining_weight,
                &mut remaining,
            );
            row.clear();
            row_weight = 0.0;
        }
    }
    if !row.is_empty() {
        place_row(
            &mut layouts,
            &row,
            &weights,
            row_weight,
            &mut remaining_weight,
            &mut remaining,
        );
    }
    layouts
}

fn worst_row(row: &[usize], weights: &[f64], row_weight: f64, short_side: f64) -> f64 {
    if row.is_empty() || row_weight <= 0.0 || short_side <= 0.0 {
        return f64::INFINITY;
    }
    let min_weight = row
        .iter()
        .map(|&index| weights[index])
        .fold(f64::INFINITY, f64::min);
    let max_weight = row.iter().map(|&index| weights[index]).fold(0.0, f64::max);
    let side_squared = short_side * short_side;
    (side_squared * max_weight / (row_weight * row_weight))
        .max((row_weight * row_weight) / (side_squared * min_weight))
}

fn place_row(
    layouts: &mut Vec<(usize, Rect)>,
    row: &[usize],
    weights: &[f64],
    row_weight: f64,
    remaining_weight: &mut f64,
    remaining: &mut Rect,
) {
    let area = remaining.area() as f64 * row_weight / *remaining_weight;
    if remaining.width() >= remaining.height() {
        let strip_width = (area / remaining.height() as f64) as f32;
        let mut y = remaining.top();
        for &index in row {
            let height = (remaining.height() as f64 * weights[index] / row_weight) as f32;
            let bottom = if Some(index) == row.last().copied() {
                remaining.bottom()
            } else {
                (y + height).min(remaining.bottom())
            };
            layouts.push((
                index,
                Rect::from_min_max(
                    egui::pos2(remaining.left(), y),
                    egui::pos2(remaining.left() + strip_width, bottom),
                ),
            ));
            y = bottom;
        }
        remaining.min.x += strip_width.min(remaining.width());
    } else {
        let strip_height = (area / remaining.width() as f64) as f32;
        let mut x = remaining.left();
        for &index in row {
            let width = (remaining.width() as f64 * weights[index] / row_weight) as f32;
            let right = if Some(index) == row.last().copied() {
                remaining.right()
            } else {
                (x + width).min(remaining.right())
            };
            layouts.push((
                index,
                Rect::from_min_max(
                    egui::pos2(x, remaining.top()),
                    egui::pos2(right, remaining.top() + strip_height),
                ),
            ));
            x = right;
        }
        remaining.min.y += strip_height.min(remaining.height());
    }
    *remaining_weight -= row_weight;
}

fn paint_window_icon(ui: &egui::Ui, rect: Rect, button: WindowButton) {
    if button == WindowButton::Customize {
        let center = rect.center();
        let painter = ui.painter();
        let color = Color32::from_rgb(220, 220, 220);
        for offset in [-4.0, 0.0, 4.0] {
            let y = center.y + offset;
            painter.line_segment(
                [egui::pos2(center.x - 6.0, y), egui::pos2(center.x + 6.0, y)],
                egui::Stroke::new(1.3, color),
            );
            painter.circle_filled(
                egui::pos2(center.x + if offset == 0.0 { 2.0 } else { -2.0 }, y),
                1.6,
                color,
            );
        }
        return;
    }

    if button == WindowButton::Settings {
        let center = rect.center();
        let painter = ui.painter();
        let color = Color32::from_rgb(220, 220, 220);
        painter.circle_stroke(center, 4.0, egui::Stroke::new(1.5, color));
        painter.circle_filled(center, 1.2, color);
        for angle in 0..8 {
            let radians = (angle as f32 * std::f32::consts::PI) / 4.0;
            let start = center + Vec2::new(radians.cos(), radians.sin()) * 5.0;
            let end = center + Vec2::new(radians.cos(), radians.sin()) * 7.0;
            painter.line_segment([start, end], egui::Stroke::new(1.5, color));
        }
        return;
    }

    let (uri, svg) = match button {
        WindowButton::Customize => unreachable!("customization icon is painted before SVG match"),
        WindowButton::Settings => unreachable!("settings icon is painted before SVG match"),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_video_frame_rate_property_is_in_milli_frames_per_second() {
        assert_eq!(video_frame_rate_from_property(60_000), Some(60.0));
        assert_eq!(video_frame_rate_from_property(29_970), Some(29.97));
        assert_eq!(video_frame_rate_from_property(0), None);
    }

    #[test]
    fn dragged_tab_uses_a_transparent_native_cursor_bitmap() {
        let cursor = dragged_tab_cursor_image("Downloads");

        assert_eq!(cursor.size, [220, 40]);
        assert_eq!(cursor.hotspot, [10, 10]);
        assert_eq!(cursor.rgba.len(), 220 * 40 * 4);
        assert_eq!(cursor.rgba[3], 0);
        assert_eq!(cursor.rgba[(20 * 220 + 20) * 4 + 3], 255);
    }

    #[test]
    fn splitting_a_tab_keeps_it_in_its_new_pane() {
        let mut panes = PaneNode::leaf(1, 10);
        assert!(panes.add_tab(1, 11));
        panes.remove_tab(10);
        assert!(panes.split_with_tab(1, 2, 10, SplitOrientation::Vertical, false));

        assert_eq!(panes.pane_for_tab(10), Some(2));
        assert_eq!(panes.pane_for_tab(11), Some(1));
    }

    #[test]
    fn removing_the_last_tab_from_a_pane_collapses_the_split() {
        let mut panes = PaneNode::leaf(1, 10);
        assert!(panes.split_with_tab(1, 2, 11, SplitOrientation::Horizontal, false));

        panes.remove_tab(10);

        assert_eq!(panes.first_leaf_id(), Some(2));
        assert_eq!(panes.pane_for_tab(11), Some(2));
    }

    #[test]
    fn split_panes_keep_independent_display_modes() {
        let mut panes = PaneNode::leaf(1, 10);
        assert!(panes.split_with_tab(1, 2, 11, SplitOrientation::Horizontal, false));

        match &mut panes {
            PaneNode::Split { first, second, .. } => {
                if let PaneNode::Leaf { display_mode, .. } = first.as_mut() {
                    *display_mode = DisplayMode::LargeIcons;
                }
                if let PaneNode::Leaf { display_mode, .. } = second.as_ref() {
                    assert!(*display_mode == DisplayMode::default());
                }
            }
            PaneNode::Leaf { .. } => panic!("expected split panes"),
        }
    }

    #[test]
    fn reordering_a_tab_changes_only_its_position_in_the_pane() {
        let mut panes = PaneNode::leaf(1, 10);
        assert!(panes.add_tab(1, 11));
        assert!(panes.add_tab(1, 12));

        assert!(panes.reorder_tab(1, 10, 1));

        match panes {
            PaneNode::Leaf {
                tabs, selected_tab, ..
            } => {
                assert_eq!(tabs, vec![11, 10, 12]);
                assert_eq!(selected_tab, Some(12));
            }
            PaneNode::Split { .. } => panic!("expected a single pane"),
        }
    }

    #[test]
    fn tab_drop_preview_index_matches_the_target_position() {
        let rects = [
            (
                1,
                10,
                Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(90.0, 30.0)),
            ),
            (
                1,
                11,
                Rect::from_min_size(egui::pos2(100.0, 0.0), Vec2::new(90.0, 30.0)),
            ),
            (
                1,
                12,
                Rect::from_min_size(egui::pos2(200.0, 0.0), Vec2::new(90.0, 30.0)),
            ),
        ];

        assert_eq!(MyApp::tab_insertion_index(&rects, 1, 10, 160.0), 1);
        assert_eq!(MyApp::tab_insertion_index(&rects, 1, 10, 280.0), 2);
    }

    #[test]
    fn new_folder_tab_starts_at_this_computer() {
        let tab = TabState::this_computer();

        assert!(tab.folder.is_none());
        assert!(tab.navigation_history.is_empty());
        assert!(tab.path_text.is_empty());
    }

    #[test]
    fn folder_tabs_can_be_serialized_for_cross_window_transfer() {
        let tab = TabState {
            id: 7,
            folder: Some(PathBuf::from(r"C:\Users\alice\Pictures")),
            navigation_history: vec![None, Some(PathBuf::from(r"C:\Users\alice"))],
            selected_items: vec![PathBuf::from(r"C:\Users\alice\Pictures\photo.jpg")],
            selected_path: Some(PathBuf::from(r"C:\Users\alice\Pictures\photo.jpg")),
            selection_anchor: Some(PathBuf::from(r"C:\Users\alice\Pictures\photo.jpg")),
            path_text: r"C:\Users\alice\Pictures".to_owned(),
            editing_path: false,
            focus_path_input: false,
        };
        let restored: TabState =
            serde_json::from_slice(&serde_json::to_vec(&tab).unwrap()).unwrap();

        assert_eq!(restored.id, tab.id);
        assert_eq!(restored.folder, tab.folder);
        assert_eq!(restored.navigation_history, tab.navigation_history);
        assert_eq!(restored.selected_items, tab.selected_items);
        assert_eq!(restored.selected_path, tab.selected_path);
        assert_eq!(restored.selection_anchor, tab.selection_anchor);
    }

    #[test]
    fn shortcut_display_name_hides_lnk_extension() {
        assert_eq!(shortcut_display_name("Video.lnk"), "Video");
        assert_eq!(shortcut_display_name("Документ.LNK"), "Документ");
        assert_eq!(shortcut_display_name("archive.tar.gz"), "archive.tar.gz");
        assert_eq!(
            shortcut_display_name("шишелов-2026-10-18-исрпо.dt"),
            "шишелов-2026-10-18-исрпо.dt"
        );
    }

    #[test]
    fn hidden_icon_opacity_is_half() {
        let color = Color32::from_rgba_unmultiplied(10, 20, 30, 200);
        assert_eq!(
            icon_opacity(color, true),
            Color32::from_rgba_premultiplied(
                color.r() / 2,
                color.g() / 2,
                color.b() / 2,
                color.a() / 2,
            )
        );
        assert_eq!(icon_opacity(color, false), color);
    }

    fn test_entry(name: &str, is_dir: bool) -> FileEntry {
        FileEntry {
            path: PathBuf::from(name),
            name: name.to_owned(),
            size: Some(1),
            total_size: None,
            created: None,
            modified: None,
            is_dir,
            is_hidden: false,
        }
    }

    #[test]
    fn command_parts_separate_executable_and_arguments() {
        assert_eq!(command_parts("cmd /k echo test"), ("cmd", "/k echo test"));
        assert_eq!(
            command_parts("\"C:\\Program Files\\Tool.exe\" --help"),
            ("C:\\Program Files\\Tool.exe", "--help")
        );
    }

    #[test]
    fn path_breadcrumb_starts_with_this_computer() {
        let path = PathBuf::from("alpha").join("beta");
        let segments = path_segments(&path);

        assert_eq!(segments[0].label, "Этот компьютер");
        assert!(matches!(
            &segments[0].target,
            NavigationTarget::ThisComputer
        ));
        assert!(matches!(
            &segments.last().expect("folder path should have a segment").target,
            NavigationTarget::Folder(folder) if folder == &path
        ));
    }

    #[test]
    fn file_sizes_are_loaded_without_folder_size_calculation() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock should be after UNIX epoch")
            .as_nanos();
        let folder = std::env::temp_dir().join(format!(
            "eframe-file-manager-{}-{unique}",
            std::process::id()
        ));
        let nested = folder.join("nested");
        std::fs::create_dir_all(&nested).expect("temporary folder should be created");
        std::fs::write(folder.join("file.txt"), b"hello").expect("test file should be created");
        std::fs::write(nested.join("nested.txt"), b"hi").expect("nested file should be created");

        let (entries, warnings) =
            read_folder(&folder, false).expect("temporary folder should be readable");
        assert!(warnings.is_empty());
        assert_eq!(
            entries
                .iter()
                .find(|entry| entry.name == "file.txt")
                .and_then(|entry| entry.size),
            Some(5)
        );
        assert_eq!(
            entries
                .iter()
                .find(|entry| entry.name == "nested")
                .and_then(|entry| entry.size),
            None
        );

        let (entries, warnings) =
            read_folder(&folder, true).expect("temporary folder should be readable");
        assert!(warnings.is_empty());
        assert_eq!(
            entries
                .iter()
                .find(|entry| entry.name == "file.txt")
                .and_then(|entry| entry.size),
            Some(5)
        );
        assert_eq!(
            entries
                .iter()
                .find(|entry| entry.name == "nested")
                .and_then(|entry| entry.size),
            Some(2)
        );

        std::fs::remove_dir_all(folder).expect("temporary folder should be removed");
    }

    #[test]
    fn sorts_files_by_type_and_then_name() {
        let mut app = MyApp::new(egui::Context::default(), None);
        app.entries = vec![
            test_entry("b.txt", false),
            test_entry("z.rs", false),
            test_entry("folder", true),
            test_entry("a.rs", false),
        ];
        app.sort_criterion = SortCriterion::FileType;
        app.sort_entries();

        assert_eq!(
            app.entries
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>(),
            ["folder", "a.rs", "z.rs", "b.txt"]
        );
    }

    #[test]
    fn sorts_this_computer_drives_by_drive_letter_not_volume_name() {
        let mut app = MyApp::new(egui::Context::default(), None);
        app.entries = vec![
            test_entry("D:\\", true),
            test_entry("C:\\", true),
            test_entry("F:\\", true),
        ];
        app.entries[0].name = "Games".to_owned();
        app.entries[1].name = "System".to_owned();
        app.entries[2].name = "Archive".to_owned();
        app.sort_entries();

        assert_eq!(
            app.entries
                .iter()
                .map(|entry| entry.path.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
            ["C:\\", "D:\\", "F:\\"]
        );
    }

    #[test]
    fn grouping_keeps_matching_types_together() {
        let mut app = MyApp::new(egui::Context::default(), None);
        app.entries = vec![
            test_entry("a.txt", false),
            test_entry("z.rs", false),
            test_entry("b.txt", false),
        ];
        app.grouping = GroupingCriterion::FileType;
        app.sort_entries();

        let types = app
            .entries
            .iter()
            .map(|entry| group_key(entry, app.grouping))
            .collect::<Vec<_>>();
        assert_eq!(types, ["rs", "txt", "txt"]);
        assert_eq!(group_title(&app.entries[0], app.grouping), "Тип файла: rs");
    }

    #[test]
    fn treemap_layout_covers_available_area() {
        let entries = [100, 50, 20]
            .into_iter()
            .enumerate()
            .map(|(index, size)| FileEntry {
                path: PathBuf::from(index.to_string()),
                name: index.to_string(),
                size: Some(size),
                total_size: None,
                created: None,
                modified: None,
                is_dir: false,
                is_hidden: false,
            })
            .collect::<Vec<_>>();
        let bounds = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(500.0, 300.0));
        let layouts = treemap_layout(&entries, bounds);
        assert_eq!(layouts.len(), entries.len());
        let area: f32 = layouts.iter().map(|(_, rect)| rect.area()).sum();
        assert!((area - bounds.area()).abs() < 1.0);
        assert!(layouts.iter().all(|(_, rect)| bounds.contains_rect(*rect)));
    }

    #[test]
    fn icon_size_preserves_source_aspect_ratio() {
        assert_eq!(
            fit_icon_size(Vec2::new(256.0, 128.0), 48.0),
            Vec2::new(48.0, 24.0)
        );
        assert_eq!(
            fit_icon_size(Vec2::new(128.0, 256.0), 48.0),
            Vec2::new(24.0, 48.0)
        );
    }

    #[test]
    fn reads_custom_folder_icon_resource_from_shell_class_info() {
        let directory = Path::new("folder");
        let icon_path = folder_icon_path_from_ini(
            directory,
            "[.ShellClassInfo]\nIconResource=icons/custom.ico,0\n",
        );

        assert_eq!(icon_path, Some(PathBuf::from("folder/icons/custom.ico")));
    }
}
