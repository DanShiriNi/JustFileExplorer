use std::path::Path;

#[derive(Clone, Debug)]
pub(crate) struct QuickAccessFolder {
    pub(crate) name: String,
    pub(crate) path: String,
}

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "windows")]
pub(crate) fn show_item(path: &Path) -> Result<(), String> {
    windows::show_item(path)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn show_item(_path: &Path) -> Result<(), String> {
    Err(String::from(
        "Нативные контекстные меню доступны только в Windows.",
    ))
}

#[cfg(target_os = "windows")]
pub(crate) fn show_folder_background(path: &Path) -> Result<(), String> {
    windows::show_folder_background(path)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn show_folder_background(_path: &Path) -> Result<(), String> {
    Err(String::from(
        "Нативные контекстные меню доступны только в Windows.",
    ))
}

#[cfg(target_os = "windows")]
pub(crate) fn show_shell_item(parsing_name: &str) -> Result<(), String> {
    windows::show_shell_item(parsing_name)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn show_shell_item(_parsing_name: &str) -> Result<(), String> {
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
