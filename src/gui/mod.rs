pub mod arrow_bar_gui;
pub mod customization_gui;
pub mod disk_pannel_gui;
pub mod filter_gui;
pub mod page_gui;
pub mod preview_info_gui;
pub mod settings_gui;
pub mod status_bar_gui;
pub mod tabs_gui;
pub mod toolbar_gui;

use crate::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WindowButton {
    Customize,
    Settings,
    Minimize,
    Maximize,
    Close,
}

pub(crate) fn paint_item_background(ui: &egui::Ui, rect: Rect, response: &egui::Response, selected: bool) {
    let fill = if selected {
        Color32::from_rgb(70, 96, 130)
    } else if response.hovered() {
        Color32::from_white_alpha(18)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 4.0, fill);
}

pub(crate) fn compact_grid_item_rect(rect: Rect, _icon_size: f32) -> Rect {
    rect.shrink(1.0)
}

pub(crate) fn draw_item_icon(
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

pub(crate) fn fit_icon_size(source_size: Vec2, max_size: f32) -> Vec2 {
    let longest_side = source_size.x.max(source_size.y);
    if longest_side <= 0.0 {
        return Vec2::splat(max_size);
    }
    source_size * (max_size / longest_side)
}

pub(crate) fn paint_fallback_icon(ui: &mut egui::Ui, is_dir: bool, is_hidden: bool, size: f32) {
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

pub(crate) fn icon_opacity(color: Color32, is_hidden: bool) -> Color32 {
    if is_hidden {
        Color32::from_rgba_premultiplied(color.r() / 2, color.g() / 2, color.b() / 2, color.a() / 2)
    } else {
        color
    }
}

#[cfg(windows)]
pub(crate) fn start_page_entries() -> Vec<FileEntry> {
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

pub(crate) fn start_page_entries_changed(current: &[FileEntry], refreshed: &[FileEntry]) -> bool {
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
pub(crate) fn drive_volume_name(path: &Path) -> Option<String> {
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
pub(crate) fn drive_volume_name(_path: &Path) -> Option<String> {
    None
}

pub(crate) fn is_drive_root(path: &Path) -> bool {
    let components: Vec<_> = path.components().collect();
    matches!(
        components.as_slice(),
        [Component::Prefix(_), Component::RootDir] | [Component::RootDir]
    )
}

#[cfg(windows)]
pub(crate) fn set_drive_volume_name(path: &Path, name: &str) -> Result<(), String> {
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
pub(crate) fn set_drive_volume_name(_path: &Path, _name: &str) -> Result<(), String> {
    Err(String::from(
        "Переименование дисков доступно только в Windows.",
    ))
}

#[cfg(windows)]
pub(crate) fn disk_space(path: &Path) -> Option<(u64, u64)> {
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
pub(crate) fn start_page_entries() -> Vec<FileEntry> {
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

pub(crate) fn read_folder_snapshot(folder: &Path) -> Result<Vec<FolderSnapshotEntry>, String> {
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

pub(crate) fn read_folder(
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
        let worker_count = thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(1)
            .min(directories.len());
        if worker_count > 0 {
            let next_directory = AtomicUsize::new(0);
            let results = thread::scope(|scope| {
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

pub(crate) fn sidebar_row_rect(ui: &mut egui::Ui, height: f32, content_width: f32) -> Rect {
    let width = ui.available_width().max(content_width);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    rect
}

pub(crate) fn paint_sidebar_icon(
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

pub(crate) fn paint_sidebar_chevron(ui: &egui::Ui, rect: Rect, expanded: bool, section: bool, indent: f32) {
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

pub(crate) fn paint_sidebar_pin(ui: &egui::Ui, center: egui::Pos2) {
    ui.painter().text(
        center,
        egui::Align2::CENTER_CENTER,
        "📌",
        egui::FontId::proportional(14.0),
        Color32::WHITE,
    );
}

pub(crate) fn user_folder(name: &str) -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|profile| PathBuf::from(profile).join(name))
}

pub(crate) fn prioritize_quick_access_folders(folders: &mut [context_menu::QuickAccessFolder]) {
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
pub(crate) fn list_wsl_distributions() -> Result<Vec<String>, String> {
    let output = Command::new("wsl.exe")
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
pub(crate) fn list_wsl_distributions() -> Result<Vec<String>, String> {
    Ok(Vec::new())
}

pub(crate) fn sidebar_child_directories(path: &Path) -> Vec<PathBuf> {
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
pub(crate) fn is_hidden_file(_path: &Path, metadata: Option<&std::fs::Metadata>) -> bool {
    use std::os::windows::fs::MetadataExt;

    metadata.is_some_and(|metadata| metadata.file_attributes() & 0x2 != 0)
}

#[cfg(not(windows))]
pub(crate) fn is_hidden_file(path: &Path, _metadata: Option<&std::fs::Metadata>) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'))
}

pub(crate) fn directory_size(folder: &Path, warnings: &mut Vec<PathBuf>) -> u64 {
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

pub(crate) fn compare_optional_time(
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

pub(crate) fn file_type_key(entry: &FileEntry) -> String {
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

pub(crate) fn drive_sort_key(entry: &FileEntry) -> Option<char> {
    let path = entry.path.as_os_str().to_string_lossy();
    let mut chars = path.chars();
    let drive = chars.next()?.to_ascii_uppercase();
    if !drive.is_ascii_alphabetic() || chars.next() != Some(':') {
        return None;
    }
    Some(drive)
}

pub(crate) fn group_key(entry: &FileEntry, grouping: GroupingCriterion) -> String {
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

pub(crate) fn group_title(entry: &FileEntry, grouping: GroupingCriterion) -> String {
    let value = group_key(entry, grouping);
    match grouping {
        GroupingCriterion::None => String::new(),
        GroupingCriterion::Name => format!("Имя: {value}"),
        GroupingCriterion::FileType => format!("Тип файла: {value}"),
        GroupingCriterion::Weight => format!("Размер: {value}"),
    }
}

pub(crate) fn is_group_start(entries: &[FileEntry], index: usize, grouping: GroupingCriterion) -> bool {
    grouping != GroupingCriterion::None
        && (index == 0
            || group_key(&entries[index - 1], grouping) != group_key(&entries[index], grouping))
}

pub(crate) fn paint_group_label(ui: &egui::Ui, rect: Rect, entry: &FileEntry, grouping: GroupingCriterion) {
    ui.painter().with_clip_rect(rect).text(
        rect.left_top() + Vec2::new(6.0, 4.0),
        egui::Align2::LEFT_TOP,
        group_title(entry, grouping),
        egui::FontId::proportional(10.0),
        Color32::LIGHT_BLUE,
    );
}

pub(crate) fn paint_list_sort_arrow(ui: &egui::Ui, rect: Rect, direction: SortDirection) {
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

pub(crate) fn format_file_type(entry: &FileEntry) -> String {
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

pub(crate) fn format_media_duration(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let seconds = seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

pub(crate) fn is_media_file(path: &Path) -> bool {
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

pub(crate) fn platform_media_info(path: &Path) -> MediaInfo {
    platform_media_info_shell(path)
}

pub(crate) fn video_frame_rate_from_property(value: u32) -> Option<f64> {
    (value > 0).then(|| f64::from(value) / 1000.0)
}

#[cfg(windows)]
pub(crate) fn platform_media_info_shell(path: &Path) -> MediaInfo {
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
pub(crate) fn platform_media_info_shell(_path: &Path) -> MediaInfo {
    MediaInfo::default()
}

pub(crate) fn format_modified_time(time: Option<SystemTime>) -> String {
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

pub(crate) fn format_size(size: u64, convert_units: bool) -> String {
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

pub(crate) fn file_info_detail_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(label).color(Color32::from_gray(160)));
        ui.add(egui::Label::new(value).wrap().selectable(true));
    });
    ui.add_space(6.0);
}

pub(crate) fn format_disk_size(size: u64, convert_units: bool) -> String {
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

pub(crate) fn show_drive_usage(ui: &mut egui::Ui, entry: &FileEntry, convert_units: bool) {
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

pub(crate) struct PathSegment {
    pub(crate) label: String,
    pub(crate) target: NavigationTarget,
}

#[derive(Clone)]
pub(crate) enum NavigationTarget {
    ThisComputer,
    Folder(PathBuf),
}

pub(crate) fn path_segments(path: &Path) -> Vec<PathSegment> {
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

pub(crate) fn breadcrumb_button_width(ui: &egui::Ui, label: &str) -> f32 {
    let font_id = egui::TextStyle::Button.resolve(ui.style());
    let text_width = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font_id, Color32::WHITE)
        .size()
        .x;
    (text_width + 8.0).max(24.0)
}

pub(crate) fn ancestor_paths(path: &Path) -> Vec<PathBuf> {
    path.ancestors()
        .skip(1)
        .filter(|ancestor| !ancestor.as_os_str().is_empty())
        .take(8)
        .map(Path::to_path_buf)
        .collect()
}

pub(crate) fn folder_segment_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

pub(crate) fn breadcrumb_subfolders(path: &Path) -> Vec<PathBuf> {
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

pub(crate) fn is_windows_shortcut(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
}

pub(crate) fn shortcut_display_name(name: &str) -> &str {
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
pub(crate) fn resolve_windows_shortcut(path: &Path) -> Option<PathBuf> {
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
pub(crate) fn resolve_windows_shortcut(_path: &Path) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
pub(crate) fn load_shell_icon(path: &Path) -> Option<egui::ColorImage> {
    load_shell_image(path, true)
}

#[cfg(windows)]
pub(crate) fn load_sidebar_shell_icon(path: &Path) -> Option<egui::ColorImage> {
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
pub(crate) fn load_custom_folder_icon(path: &Path) -> Option<egui::ColorImage> {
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
pub(crate) fn load_custom_folder_icon(_path: &Path) -> Option<egui::ColorImage> {
    None
}

pub(crate) fn folder_icon_path_from_ini(directory: &Path, contents: &str) -> Option<PathBuf> {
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
pub(crate) fn load_windows_shortcut_icon(path: &Path) -> Option<egui::ColorImage> {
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
pub(crate) fn hicon_to_image(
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
pub(crate) fn load_windows_shortcut_icon(_path: &Path) -> Option<egui::ColorImage> {
    None
}

#[cfg(windows)]
pub(crate) fn color_bitmap_to_image(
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
pub(crate) fn load_shell_thumbnail(path: &Path) -> Option<egui::ColorImage> {
    load_shell_image(path, false)
}

#[cfg(windows)]
pub(crate) fn load_shell_image(path: &Path, icon_only: bool) -> Option<egui::ColorImage> {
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
pub(crate) fn load_shell_icon(_path: &Path) -> Option<egui::ColorImage> {
    None
}

#[cfg(not(windows))]
pub(crate) fn load_sidebar_shell_icon(_path: &Path) -> Option<egui::ColorImage> {
    None
}

#[cfg(not(windows))]
pub(crate) fn load_shell_thumbnail(_path: &Path) -> Option<egui::ColorImage> {
    None
}

pub(crate) fn treemap_layout(entries: &[FileEntry], bounds: Rect) -> Vec<(usize, Rect)> {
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

pub(crate) fn worst_row(row: &[usize], weights: &[f64], row_weight: f64, short_side: f64) -> f64 {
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

pub(crate) fn place_row(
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

pub(crate) fn paint_window_icon(ui: &egui::Ui, rect: Rect, button: WindowButton) {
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
            include_bytes!("../../assets/window-controls/minimize.svg").as_slice(),
        ),
        WindowButton::Maximize => {
            let maximized = ui.input(|input| input.viewport().maximized.unwrap_or(false));
            if maximized {
                (
                    "bytes://window-controls/maximize-active.svg",
                    include_bytes!("../../assets/window-controls/maximize-active.svg").as_slice(),
                )
            } else {
                (
                    "bytes://window-controls/maximize.svg",
                    include_bytes!("../../assets/window-controls/maximize.svg").as_slice(),
                )
            }
        }
        WindowButton::Close => (
            "bytes://window-controls/close.svg",
            include_bytes!("../../assets/window-controls/close.svg").as_slice(),
        ),
    };

    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(12.0));
    egui::Image::from_bytes(uri, svg)
        .fit_to_exact_size(icon_rect.size())
        .paint_at(ui, icon_rect);
}
