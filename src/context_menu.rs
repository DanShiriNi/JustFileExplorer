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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Rename,
    SetView(ViewMode),
    SetSortCriterion(SortCriterion),
    SetSortDirection(SortDirection),
    SetGrouping(GroupingCriterion),
    Refresh,
}

#[derive(Clone, Debug)]
pub(crate) struct QuickAccessFolder {
    pub(crate) name: String,
    pub(crate) path: String,
}

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "windows")]
pub(crate) fn show_item(path: &Path) -> Result<Option<Action>, String> {
    windows::show_item(path)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn show_item(_path: &Path) -> Result<Option<Action>, String> {
    Err(String::from(
        "Нативные контекстные меню доступны только в Windows.",
    ))
}

#[cfg(target_os = "windows")]
pub(crate) fn show_folder_background(path: &Path) -> Result<Option<Action>, String> {
    windows::show_folder_background(path)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn show_folder_background(_path: &Path) -> Result<Option<Action>, String> {
    Err(String::from(
        "Нативные контекстные меню доступны только в Windows.",
    ))
}

#[cfg(target_os = "windows")]
pub(crate) fn show_shell_item(parsing_name: &str) -> Result<Option<Action>, String> {
    windows::show_shell_item(parsing_name)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn show_shell_item(_parsing_name: &str) -> Result<Option<Action>, String> {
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
