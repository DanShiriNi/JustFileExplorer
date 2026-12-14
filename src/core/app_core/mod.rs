use crate::*;

#[derive(Clone)]
pub(crate) struct FileEntry {
    pub(crate) path: PathBuf,
    pub(crate) name: String,
    pub(crate) size: Option<u64>,
    pub(crate) total_size: Option<u64>,
    pub(crate) created: Option<SystemTime>,
    pub(crate) modified: Option<SystemTime>,
    pub(crate) is_dir: bool,
    pub(crate) is_hidden: bool,
}

#[derive(Clone, Default)]
pub(crate) struct MediaInfo {
    pub(crate) duration_seconds: Option<u64>,
    pub(crate) video_resolution: Option<(u32, u32)>,
    pub(crate) video_frame_rate: Option<f64>,
    pub(crate) audio_bitrate_kbps: Option<u64>,
    pub(crate) video_bitrate_kbps: Option<u64>,
}

pub(crate) enum BackgroundResult {
    Drives(Vec<FileEntry>),
    SidebarChildren(PathBuf, Vec<PathBuf>),
    SidebarIcon(PathBuf, Option<egui::ColorImage>),
    QuickAccess(Result<Vec<context_menu::QuickAccessFolder>, String>),
}

pub(crate) enum ShellTask {
    SidebarIcon(PathBuf),
    QuickAccess,
}

#[derive(PartialEq, Eq)]
pub(crate) struct FolderSnapshotEntry {
    pub(crate) path: PathBuf,
    pub(crate) is_dir: bool,
    pub(crate) modified: Option<SystemTime>,
    pub(crate) len: u64,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SortCriterion {
    #[default]
    Name,
    Created,
    Modified,
    FileType,
    Weight,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum GroupingCriterion {
    #[default]
    None,
    Name,
    FileType,
    Weight,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SortDirection {
    #[default]
    Ascending,
    Descending,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum DisplayMode {
    #[default]
    List,
    SmallIcons,
    MediumIcons,
    LargeIcons,
    HugeIcons,
    Weight,
}

impl DisplayMode {
    pub(crate) fn tile_size(self) -> Option<(f32, f32, f32)> {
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
pub(crate) struct TabState {
    pub(crate) id: u64,
    pub(crate) folder: Option<PathBuf>,
    pub(crate) navigation_history: Vec<Option<PathBuf>>,
    #[serde(default)]
    pub(crate) selected_items: Vec<PathBuf>,
    #[serde(default)]
    pub(crate) selected_path: Option<PathBuf>,
    #[serde(default)]
    pub(crate) selection_anchor: Option<PathBuf>,
    #[serde(default)]
    pub(crate) path_text: String,
    #[serde(default)]
    pub(crate) editing_path: bool,
    #[serde(default)]
    pub(crate) focus_path_input: bool,
}

impl TabState {
    pub(crate) fn this_computer() -> Self {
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
pub(crate) enum SplitOrientation {
    Vertical,
    Horizontal,
}

pub(crate) enum TabAction {
    New(u64),
    Close(u64),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LayoutObject {
    QuickAccess,
    FolderPage,
    FileInfo,
}

impl LayoutObject {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::QuickAccess => "Быстрый доступ",
            Self::FolderPage => "Страница текущего пути",
            Self::FileInfo => "Информация о файле/папке",
        }
    }
}

pub(crate) enum PaneNode {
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
    pub(crate) fn leaf(id: u64, tab_id: u64) -> Self {
        Self::Leaf {
            id,
            tabs: vec![tab_id],
            selected_tab: Some(tab_id),
            display_mode: DisplayMode::default(),
        }
    }

    pub(crate) fn first_leaf_id(&self) -> Option<u64> {
        match self {
            Self::Leaf { id, .. } => Some(*id),
            Self::Split { first, second, .. } => {
                first.first_leaf_id().or_else(|| second.first_leaf_id())
            }
        }
    }

    pub(crate) fn tab_count_in_pane(&self, pane_id: u64) -> Option<usize> {
        match self {
            Self::Leaf { id, tabs, .. } if *id == pane_id => Some(tabs.len()),
            Self::Leaf { .. } => None,
            Self::Split { first, second, .. } => first
                .tab_count_in_pane(pane_id)
                .or_else(|| second.tab_count_in_pane(pane_id)),
        }
    }

    pub(crate) fn pane_for_tab(&self, tab_id: u64) -> Option<u64> {
        match self {
            Self::Leaf { id, tabs, .. } if tabs.contains(&tab_id) => Some(*id),
            Self::Leaf { .. } => None,
            Self::Split { first, second, .. } => first
                .pane_for_tab(tab_id)
                .or_else(|| second.pane_for_tab(tab_id)),
        }
    }

    pub(crate) fn remove_tab(&mut self, tab_id: u64) {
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

    pub(crate) fn is_empty(&self) -> bool {
        match self {
            Self::Leaf { tabs, .. } => tabs.is_empty(),
            Self::Split { first, second, .. } => first.is_empty() && second.is_empty(),
        }
    }

    pub(crate) fn take(&mut self) -> Self {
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

    pub(crate) fn add_tab(&mut self, pane_id: u64, tab_id: u64) -> bool {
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

    pub(crate) fn reorder_tab(&mut self, pane_id: u64, tab_id: u64, index: usize) -> bool {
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

    pub(crate) fn select_tab(&mut self, pane_id: u64, tab_id: u64) {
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

    pub(crate) fn cycle_tab(&mut self, pane_id: u64, reverse: bool) -> Option<u64> {
        match self {
            Self::Leaf {
                id,
                tabs,
                selected_tab,
                ..
            } if *id == pane_id && !tabs.is_empty() => {
                let current = selected_tab
                    .and_then(|selected| tabs.iter().position(|tab| *tab == selected))
                    .unwrap_or(0);
                let next = if reverse {
                    (current + tabs.len() - 1) % tabs.len()
                } else {
                    (current + 1) % tabs.len()
                };
                let tab_id = tabs[next];
                *selected_tab = Some(tab_id);
                Some(tab_id)
            }
            Self::Leaf { .. } => None,
            Self::Split { first, second, .. } => first
                .cycle_tab(pane_id, reverse)
                .or_else(|| second.cycle_tab(pane_id, reverse)),
        }
    }

    pub(crate) fn split_with_tab(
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


impl crate::MyApp {
    pub(crate) fn new(ctx: egui::Context, transferred_tab: Option<TabState>) -> Self {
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
}
