use std::{
    mem::size_of,
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::{null, null_mut},
};
use windows::{
    core::{Interface, PCSTR, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED},
        UI::{
            Shell::{
                Common::ITEMIDLIST, DefSubclassProc, IContextMenu, IContextMenu2, IEnumIDList,
                IShellFolder, IShellItem, IShellView, RemoveWindowSubclass, SHBindToObject,
                SHBindToParent, SHCreateItemWithParent, SHGetDesktopFolder, SHParseDisplayName,
                SetWindowSubclass, CMF_CANRENAME, CMF_NORMAL, CMINVOKECOMMANDINFO, SHCONTF_FOLDERS,
                SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SVGIO_BACKGROUND,
            },
            WindowsAndMessaging::{
                CreatePopupMenu, DestroyMenu, GetCursorPos, GetForegroundWindow, GetMenuItemCount,
                GetMenuItemID, GetMenuStringW, GetSubMenu, PostMessageW, SetForegroundWindow,
                TrackPopupMenu, HMENU, MF_BYPOSITION, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_DRAWITEM,
                WM_INITMENUPOPUP, WM_MEASUREITEM, WM_NULL,
            },
        },
    },
};

const MENU_SUBCLASS_ID: usize = 1;

struct ComApartment;

impl ComApartment {
    fn initialize() -> Result<Self, String> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .map_err(|error| format!("Не удалось инициализировать COM: {error}"))?;
        }
        Ok(Self)
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

pub(super) fn show_item(path: &Path) -> Result<Option<crate::context_menu::Action>, String> {
    let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let allow_rename = path.file_name().is_some() && path.parent().is_some();
    with_com(|| unsafe {
        let item_pidl = parse_display_name(PCWSTR(wide_path.as_ptr()))
            .map_err(|error| format!("Не удалось открыть путь «{}»: {error}", path.display()))?;
        show_item_pidl(&item_pidl, allow_rename)
    })
}

pub(super) fn show_shell_item(
    parsing_name: &str,
) -> Result<Option<crate::context_menu::Action>, String> {
    let wide_name: Vec<u16> = parsing_name.encode_utf16().chain(Some(0)).collect();
    with_com(|| unsafe {
        let item_pidl = parse_display_name(PCWSTR(wide_name.as_ptr())).map_err(|error| {
            format!("Не удалось открыть элемент оболочки «{parsing_name}»: {error}")
        })?;
        show_item_pidl(&item_pidl, false)
    })
}

pub(super) fn list_quick_access_folders(
) -> Result<Vec<crate::context_menu::QuickAccessFolder>, String> {
    let quick_access_name: Vec<u16> = "shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    with_com(|| unsafe {
        let quick_access_pidl = parse_display_name(PCWSTR(quick_access_name.as_ptr()))
            .map_err(|error| format!("Не удалось открыть Быстрый доступ: {error}"))?;
        let desktop = SHGetDesktopFolder()
            .map_err(|error| format!("Не удалось получить рабочий стол Windows: {error}"))?;
        let quick_access =
            SHBindToObject::<_, _, IShellFolder>(&desktop, quick_access_pidl.0, None).map_err(
                |error| format!("Не удалось получить содержимое Быстрого доступа: {error}"),
            )?;

        let mut items: Option<IEnumIDList> = None;
        quick_access
            .EnumObjects(GetForegroundWindow(), SHCONTF_FOLDERS.0 as u32, &mut items)
            .ok()
            .map_err(|error| {
                format!("Не удалось перечислить элементы Быстрого доступа: {error}")
            })?;
        let items = items.ok_or_else(|| {
            String::from("Не удалось получить список элементов Быстрого доступа.")
        })?;
        let mut folders = Vec::new();

        loop {
            let mut child_pidls = [null_mut()];
            let mut fetched = 0;
            items
                .Next(&mut child_pidls, Some(&mut fetched))
                .ok()
                .map_err(|error| {
                    format!("Не удалось прочитать список элементов Быстрого доступа: {error}")
                })?;
            if fetched == 0 {
                break;
            }

            let child_pidl = Pidl(child_pidls[0]);
            let quick_access_item: IShellItem =
                SHCreateItemWithParent(Some(quick_access_pidl.0), &quick_access, child_pidl.0)
                    .map_err(|error| {
                        format!("Не удалось прочитать папку из Быстрого доступа: {error}")
                    })?;
            let name = shell_item_display_name(&quick_access_item, SIGDN_NORMALDISPLAY)?;
            let path = match shell_item_display_name(&quick_access_item, SIGDN_FILESYSPATH) {
                Ok(path) if !path.is_empty() => path,
                _ => continue,
            };
            folders.push(crate::context_menu::QuickAccessFolder { name, path });
        }

        folders.sort_by(|left, right| {
            left.name
                .to_lowercase()
                .cmp(&right.name.to_lowercase())
                .then_with(|| left.path.cmp(&right.path))
        });
        folders.dedup_by(|left, right| left.path.eq_ignore_ascii_case(&right.path));
        if folders.is_empty() {
            return Err(String::from(
                "В Быстром доступе не найдено закреплённых папок.",
            ));
        }
        Ok(folders)
    })
}

unsafe fn shell_item_display_name(
    item: &IShellItem,
    name_kind: windows::Win32::UI::Shell::SIGDN,
) -> Result<String, String> {
    let display_name = item
        .GetDisplayName(name_kind)
        .map_err(|error| format!("Не удалось получить имя папки: {error}"))?;
    let result = display_name
        .to_string()
        .map_err(|error| format!("Имя папки содержит некорректный UTF-16: {error}"));
    CoTaskMemFree(Some(display_name.0.cast()));
    result
}

pub(super) fn show_folder_background(
    path: &Path,
) -> Result<Option<crate::context_menu::Action>, String> {
    let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    with_com(|| unsafe {
        let folder_pidl = parse_display_name(PCWSTR(wide_path.as_ptr()))
            .map_err(|error| format!("Не удалось открыть папку «{}»: {error}", path.display()))?;
        let desktop = SHGetDesktopFolder()
            .map_err(|error| format!("Не удалось получить рабочий стол Windows: {error}"))?;
        let folder = SHBindToObject::<_, _, IShellFolder>(&desktop, folder_pidl.0, None)
            .map_err(|error| format!("Не удалось получить объект папки: {error}"))?;
        let shell_view = folder
            .CreateViewObject::<IShellView>(GetForegroundWindow())
            .map_err(|error| format!("Не удалось получить представление папки: {error}"))?;
        let context_menu = shell_view
            .GetItemObject::<IContextMenu>(SVGIO_BACKGROUND)
            .map_err(|error| format!("Не удалось получить меню фона папки: {error}"))?;
        show_context_menu(&context_menu, false)
    })
}

fn with_com<T>(operation: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let _apartment = ComApartment::initialize()?;
    operation()
}

struct Pidl(*mut ITEMIDLIST);

impl Drop for Pidl {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.cast())) };
    }
}

unsafe fn parse_display_name(name: PCWSTR) -> Result<Pidl, windows::core::Error> {
    let mut pidl = null_mut();
    SHParseDisplayName(name, None, &mut pidl, 0, None)?;
    Ok(Pidl(pidl))
}

unsafe fn show_item_pidl(
    item_pidl: &Pidl,
    allow_rename: bool,
) -> Result<Option<crate::context_menu::Action>, String> {
    let mut child_pidl = null_mut();
    let parent = SHBindToParent::<IShellFolder>(item_pidl.0, Some(&mut child_pidl))
        .map_err(|error| format!("Не удалось получить родительскую папку: {error}"))?;
    let context_menu = parent
        .GetUIObjectOf::<IContextMenu>(GetForegroundWindow(), &[child_pidl], None)
        .map_err(|error| format!("Не удалось получить контекстное меню: {error}"))?;
    show_context_menu(&context_menu, allow_rename)
}

unsafe fn show_context_menu(
    context_menu: &IContextMenu,
    allow_rename: bool,
) -> Result<Option<crate::context_menu::Action>, String> {
    let menu =
        PopupMenu(CreatePopupMenu().map_err(|error| format!("Не удалось создать меню: {error}"))?);
    let flags = CMF_NORMAL
        | if allow_rename {
            CMF_CANRENAME
        } else {
            Default::default()
        };
    context_menu
        .QueryContextMenu(menu.0, 0, 1, 0x7fff, flags)
        .ok()
        .map_err(|error| format!("Не удалось заполнить контекстное меню: {error}"))?;

    let mut point = POINT::default();
    GetCursorPos(&mut point)
        .map_err(|error| format!("Не удалось определить позицию курсора: {error}"))?;

    let owner = GetForegroundWindow();
    let _ = SetForegroundWindow(owner);
    let context_menu2 = context_menu.cast::<IContextMenu2>().ok();
    let _menu_message_forwarder = if let Some(context_menu2) = context_menu2.as_ref() {
        let ref_data = context_menu2 as *const IContextMenu2 as usize;
        if !SetWindowSubclass(
            owner,
            Some(context_menu_subclass_proc),
            MENU_SUBCLASS_ID,
            ref_data,
        )
        .as_bool()
        {
            return Err(String::from(
                "Не удалось включить обработку подменю контекстного меню.",
            ));
        }
        Some(MenuMessageForwarder { owner })
    } else {
        None
    };
    let command = TrackPopupMenu(
        menu.0,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        point.x,
        point.y,
        None,
        owner,
        None,
    );
    let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
    drop(_menu_message_forwarder);
    if command.0 != 0 {
        if let Some(action) = find_intercepted_action(menu.0, command.0 as u32) {
            return Ok(Some(action));
        }

        let command_info = CMINVOKECOMMANDINFO {
            cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
            fMask: 0,
            hwnd: owner,
            lpVerb: PCSTR((command.0 as u32 - 1) as *const u8),
            lpParameters: PCSTR(null()),
            lpDirectory: PCSTR(null()),
            nShow: 1,
            dwHotKey: 0,
            hIcon: Default::default(),
        };
        context_menu
            .InvokeCommand(&command_info as *const _)
            .map_err(|error| format!("Не удалось выполнить команду меню: {error}"))?;
    }

    Ok(None)
}

unsafe extern "system" fn context_menu_subclass_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _subclass_id: usize,
    ref_data: usize,
) -> LRESULT {
    if matches!(message, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM) {
        let context_menu = &*(ref_data as *const IContextMenu2);
        if context_menu.HandleMenuMsg(message, wparam, lparam).is_ok() {
            return LRESULT(0);
        }
    }

    DefSubclassProc(hwnd, message, wparam, lparam)
}

struct MenuMessageForwarder {
    owner: HWND,
}

impl Drop for MenuMessageForwarder {
    fn drop(&mut self) {
        unsafe {
            let _ = RemoveWindowSubclass(
                self.owner,
                Some(context_menu_subclass_proc),
                MENU_SUBCLASS_ID,
            );
        }
    }
}

unsafe fn find_intercepted_action(
    menu: HMENU,
    command_id: u32,
) -> Option<crate::context_menu::Action> {
    find_intercepted_action_in_menu(menu, command_id, &mut Vec::new())
}

unsafe fn find_intercepted_action_in_menu(
    menu: HMENU,
    command_id: u32,
    parents: &mut Vec<String>,
) -> Option<crate::context_menu::Action> {
    for position in 0..GetMenuItemCount(Some(menu)) {
        let label = menu_item_label(menu, position);
        let submenu = GetSubMenu(menu, position);
        if !submenu.is_invalid() {
            parents.push(label);
            let action = find_intercepted_action_in_menu(submenu, command_id, parents);
            parents.pop();
            if action.is_some() {
                return action;
            }
            continue;
        }

        if GetMenuItemID(menu, position) != command_id {
            continue;
        }

        let normalized_label = normalize_menu_label(&label);
        if parents.iter().any(|parent| is_view_menu(parent)) {
            if let Some(mode) = parse_view_mode(&normalized_label) {
                return Some(crate::context_menu::Action::SetView(mode));
            }
        }
        if matches!(normalized_label.as_str(), "переименовать" | "rename") {
            return Some(crate::context_menu::Action::Rename);
        }
        if normalized_label == "обновить" || normalized_label == "refresh" {
            return Some(crate::context_menu::Action::Refresh);
        }
    }

    None
}

unsafe fn menu_item_label(menu: HMENU, position: i32) -> String {
    let mut buffer = [0u16; 256];
    let length = GetMenuStringW(menu, position as u32, Some(&mut buffer), MF_BYPOSITION);
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
        .split('\t')
        .next()
        .unwrap_or_default()
        .replace('&', "")
        .trim()
        .to_string()
}

fn normalize_menu_label(label: &str) -> String {
    label.to_lowercase()
}

fn is_view_menu(label: &str) -> bool {
    matches!(
        normalize_menu_label(label).as_str(),
        "вид" | "view" | "просмотр"
    )
}

fn parse_view_mode(label: &str) -> Option<crate::context_menu::ViewMode> {
    use crate::context_menu::ViewMode;

    if label.contains("очень круп")
        || label.contains("огром")
        || label.contains("extra large")
        || label.contains("huge")
    {
        Some(ViewMode::HugeIcons)
    } else if label.contains("крупн") || label.contains("large") {
        Some(ViewMode::LargeIcons)
    } else if label.contains("средн") || label.contains("medium") || label.contains("tile") {
        Some(ViewMode::MediumIcons)
    } else if label.contains("мелк") || label.contains("малень") || label.contains("small")
    {
        Some(ViewMode::SmallIcons)
    } else if label.contains("список")
        || label.contains("list")
        || label.contains("таблиц")
        || label.contains("подробн")
        || label.contains("detail")
        || label.contains("content")
    {
        Some(ViewMode::List)
    } else {
        None
    }
}

struct PopupMenu(HMENU);

impl Drop for PopupMenu {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}
