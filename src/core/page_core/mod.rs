// Current-page engine.
use crate::*;

pub(crate) fn show_entry_name(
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
pub(crate) fn delete_items_to_recycle_bin(paths: &[PathBuf]) -> Result<(), String> {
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
pub(crate) fn delete_items_permanently_native(paths: &[PathBuf]) -> Result<(), String> {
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
        hwnd: HWND(foreground as *mut std::ffi::c_void),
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
pub(crate) fn open_file_with_default_app(path: &Path) -> Result<(), String> {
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
pub(crate) fn default_command_working_dir(command: &str) -> Option<PathBuf> {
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
pub(crate) fn default_command_working_dir(command: &str) -> Option<PathBuf> {
    let _ = command;
    std::env::current_dir().ok()
}

pub(crate) fn command_executable(command: &str) -> &str {
    command_parts(command).0
}

pub(crate) fn command_parts(command: &str) -> (&str, &str) {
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

pub(crate) fn command_candidate_names(executable: &str) -> Vec<String> {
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
pub(crate) fn open_command_with_working_dir(command: &str, working_dir: &Path) -> Result<(), String> {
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
pub(crate) fn open_command_with_working_dir(command: &str, working_dir: &Path) -> Result<(), String> {
    Command::new(command)
        .current_dir(working_dir)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Не удалось запустить команду {command}: {error}"))
}

#[cfg(target_os = "macos")]
pub(crate) fn open_file_with_default_app(path: &Path) -> Result<(), String> {
    Command::new("open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Не удалось открыть файл {}: {error}", path.display()))
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub(crate) fn open_file_with_default_app(path: &Path) -> Result<(), String> {
    Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Не удалось открыть файл {}: {error}", path.display()))
}

pub(crate) fn normalized_path_for_compare(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

pub(crate) fn paths_are_same_or_child(source: &Path, destination: &Path) -> bool {
    let source = normalized_path_for_compare(source);
    let destination = normalized_path_for_compare(destination);
    destination == source || destination.starts_with(&source)
}

pub(crate) fn available_paste_destination(source: &Path, destination_folder: &Path) -> Option<PathBuf> {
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

pub(crate) fn copy_path_for_paste(source: &Path, destination: &Path) -> Result<(), String> {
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

pub(crate) fn move_path_for_paste(source: &Path, destination: &Path) -> Result<(), String> {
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



impl crate::MyApp {
    pub(crate) fn request_drive_refresh(&mut self) {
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

    pub(crate) fn request_sidebar_children(&mut self, path: &Path) -> Vec<PathBuf> {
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

    pub(crate) fn poll_background_results(&mut self, ctx: &egui::Context) {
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

    pub(crate) fn open_folder(&mut self, folder: PathBuf) {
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

    pub(crate) fn open_folder_without_history(&mut self, folder: PathBuf) {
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

    pub(crate) fn apply_opened_folder(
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

    pub(crate) fn show_this_computer(&mut self) {
        if self.folder.is_some() {
            self.navigation_history.push(self.folder.clone());
        }
        self.show_this_computer_without_history();
    }

    pub(crate) fn show_this_computer_without_history(&mut self) {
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

    pub(crate) fn navigate_to(&mut self, target: NavigationTarget) {
        match target {
            NavigationTarget::ThisComputer => self.show_this_computer(),
            NavigationTarget::Folder(path) => self.open_folder(path),
        }
    }

    pub(crate) fn navigate_back(&mut self) {
        match self.navigation_history.pop() {
            Some(Some(folder)) => self.open_folder_without_history(folder),
            Some(None) => self.show_this_computer_without_history(),
            None => {}
        }
    }

    pub(crate) fn refresh_folder(&mut self) {
        if let Some(folder) = self.folder.clone() {
            self.open_folder(folder);
        } else {
            self.request_drive_refresh();
        }
    }

    pub(crate) fn check_folder_changes(&mut self) {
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

    pub(crate) fn set_display_mode(&mut self, mode: DisplayMode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.icon_cache.clear();
        self.refresh_folder();
    }

    pub(crate) fn set_sort_criterion(&mut self, criterion: SortCriterion) {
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

    pub(crate) fn set_sort_direction(&mut self, direction: SortDirection) {
        if self.sort_direction == direction {
            return;
        }
        self.sort_direction = direction;
        self.sort_entries();
    }

    pub(crate) fn set_grouping(&mut self, grouping: GroupingCriterion) {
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

    pub(crate) fn context_menu_selection(&self) -> context_menu::MenuSelection {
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

    pub(crate) fn is_selected(&self, path: &Path) -> bool {
        self.selected_items.iter().any(|selected| selected == path)
    }

    pub(crate) fn select_single(&mut self, path: PathBuf) {
        self.selected = Some(path.clone());
        self.selected_items = vec![path.clone()];
        self.selection_anchor = Some(path);
    }

    pub(crate) fn toggle_selection(&mut self, path: PathBuf) {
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

    pub(crate) fn select_range(&mut self, path: PathBuf) {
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

    pub(crate) fn clear_selection(&mut self) {
        self.selected = None;
        self.selected_items.clear();
        self.selection_anchor = None;
        self.shift_delete_armed = false;
    }

    pub(crate) fn show_file_info_panel(&mut self, ui: &mut egui::Ui) {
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

    pub(crate) fn copy_selected_items(&mut self, cut: bool) {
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

    pub(crate) fn paste_clipboard_items(&mut self) {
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

    pub(crate) fn handle_item_click(&mut self, path: PathBuf, ui: &egui::Ui) {
        let modifiers = ui.input(|input| input.modifiers);
        if modifiers.shift {
            self.select_range(path);
        } else if modifiers.ctrl || modifiers.command {
            self.toggle_selection(path);
        } else {
            self.select_single(path);
        }
    }

    pub(crate) fn show_item_context_menu(&mut self, path: PathBuf) {
        if !self.is_selected(&path) {
            self.select_single(path.clone());
        }
        let selection = self.context_menu_selection();
        match context_menu::show_items(&self.selected_items, selection) {
            Ok(action) => self.handle_context_menu_action(action, Some(path)),
            Err(error) => self.error = Some(error),
        }
    }

    pub(crate) fn show_folder_background_context_menu(&mut self, path: PathBuf) {
        let selection = self.context_menu_selection();
        match context_menu::show_folder_background(&path, selection) {
            Ok(action) => self.handle_context_menu_action(action, None),
            Err(error) => self.error = Some(error),
        }
    }

    pub(crate) fn handle_context_menu_action(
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

    pub(crate) fn rename_selected_item(&mut self) {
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

    pub(crate) fn finish_rename_input(&mut self, confirm: bool, cancel: bool) {
        if cancel {
            self.rename_target = None;
            self.rename_focus_pending = false;
            self.error = None;
        } else if confirm {
            self.rename_selected_item();
        }
    }

    pub(crate) fn sort_entries(&mut self) {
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

    pub(crate) fn open_entry(&mut self, path: PathBuf, is_dir: bool) {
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

    pub(crate) fn handle_file_navigation_keys(&mut self, ui: &egui::Ui) {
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

    pub(crate) fn refresh_folder_icon(&mut self, ctx: &egui::Context) {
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

    pub(crate) fn commit_path_input(&mut self) {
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
}
