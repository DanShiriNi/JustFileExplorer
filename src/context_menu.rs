use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ViewMode {
    List,
    SmallIcons,
    MediumIcons,
    LargeIcons,
    HugeIcons,
    Weight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SortCriterion {
    Name,
    Created,
    Modified,
    FileType,
    Weight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SortDirection {
    Ascending,
    Descending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GroupingCriterion {
    None,
    Name,
    FileType,
    Weight,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Rename,
    RenameCreated(std::path::PathBuf),
    SetView(ViewMode),
    SetSortCriterion(SortCriterion),
    SetSortDirection(SortDirection),
    SetGrouping(GroupingCriterion),
    Refresh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MenuSelection {
    pub(crate) view: ViewMode,
    pub(crate) sort_criterion: SortCriterion,
    pub(crate) sort_direction: SortDirection,
    pub(crate) grouping: GroupingCriterion,
}

#[derive(Clone, Debug)]
pub(crate) struct QuickAccessFolder {
    pub(crate) name: String,
    pub(crate) path: String,
}

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "windows")]
pub(crate) fn show_item(path: &Path, selection: MenuSelection) -> Result<Option<Action>, String> {
    windows::show_item(path, selection)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn show_item(_path: &Path, _selection: MenuSelection) -> Result<Option<Action>, String> {
    Err(String::from(
        "Нативные контекстные меню доступны только в Windows.",
    ))
}

#[cfg(target_os = "windows")]
pub(crate) fn show_items(
    paths: &[std::path::PathBuf],
    selection: MenuSelection,
) -> Result<Option<Action>, String> {
    if paths.len() == 1 {
        return windows::show_item(&paths[0], selection);
    }
    windows::show_items(paths, selection)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn show_items(
    _paths: &[std::path::PathBuf],
    _selection: MenuSelection,
) -> Result<Option<Action>, String> {
    Err(String::from(
        "Нативные контекстные меню доступны только в Windows.",
    ))
}

#[cfg(target_os = "windows")]
pub(crate) fn show_folder_background(
    path: &Path,
    selection: MenuSelection,
) -> Result<Option<Action>, String> {
    windows::show_folder_background(path, selection)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn show_folder_background(
    _path: &Path,
    _selection: MenuSelection,
) -> Result<Option<Action>, String> {
    Err(String::from(
        "Нативные контекстные меню доступны только в Windows.",
    ))
}

#[cfg(target_os = "windows")]
pub(crate) fn show_shell_item(
    parsing_name: &str,
    selection: MenuSelection,
) -> Result<Option<Action>, String> {
    windows::show_shell_item(parsing_name, selection)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn show_shell_item(
    _parsing_name: &str,
    _selection: MenuSelection,
) -> Result<Option<Action>, String> {
    Err(String::from(
        "Нативные контекстные меню доступны только в Windows.",
    ))
}

#[cfg(target_os = "windows")]
pub(crate) fn show_quick_access_item(
    path: &Path,
    selection: MenuSelection,
) -> Result<Option<Action>, String> {
    windows::show_quick_access_item(path, selection)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn show_quick_access_item(
    _path: &Path,
    _selection: MenuSelection,
) -> Result<Option<Action>, String> {
    Err(String::from(
        "Нативные контекстные меню доступны только в Windows.",
    ))
}

#[cfg(target_os = "windows")]
pub(crate) fn list_quick_access_folders() -> Result<Vec<QuickAccessFolder>, String> {
    windows::list_quick_access_folders()
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn list_quick_access_folders() -> Result<Vec<QuickAccessFolder>, String> {
    Err(String::from(
        "Нативные контекстные меню доступны только в Windows.",
    ))
}
