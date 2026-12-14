use std::{
    collections::HashSet,
    mem::size_of,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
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
                SetWindowSubclass, CMF_CANRENAME, CMF_NORMAL, CMINVOKECOMMANDINFO,
                CMINVOKECOMMANDINFOEX, SHCONTF_FOLDERS, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
                SVGIO_BACKGROUND,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, DeleteMenu, DestroyMenu, GetCursorPos,
                GetForegroundWindow, GetMenuItemCount, GetMenuItemID, GetMenuStringW, GetSubMenu,
                InsertMenuW, PostMessageW, SetForegroundWindow, TrackPopupMenu, HMENU,
                MF_BYPOSITION, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, TPM_RETURNCMD,
                TPM_RIGHTBUTTON, WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM, WM_NULL,
            },
        },
    },
};

const MENU_SUBCLASS_ID: usize = 1;
const APP_COMMAND_COUNT: u32 = 17;
const CMIC_MASK_UNICODE: u32 = 0x0000_4000;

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

pub(super) fn show_item(
    path: &Path,
    selection: crate::context_menu::MenuSelection,
) -> Result<Option<crate::context_menu::Action>, String> {
    let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let allow_rename =
        (path.file_name().is_some() && path.parent().is_some()) || is_drive_root(path);
    with_com(|| unsafe {
        let item_pidl = parse_display_name(PCWSTR(wide_path.as_ptr()))
            .map_err(|error| format!("Не удалось открыть путь «{}»: {error}", path.display()))?;
        show_item_pidl(&item_pidl, allow_rename, path.parent(), selection)
    })
}

pub(super) fn show_items(
    paths: &[PathBuf],
    selection: crate::context_menu::MenuSelection,
) -> Result<Option<crate::context_menu::Action>, String> {
    if paths.is_empty() {
        return Ok(None);
    }
    if paths.len() == 1 {
        return show_item(&paths[0], selection);
    }
    with_com(|| unsafe {
        let mut pidls = Vec::with_capacity(paths.len());
        for path in paths {
            let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            pidls.push(
                parse_display_name(PCWSTR(wide_path.as_ptr())).map_err(|error| {
                    format!("Не удалось открыть путь «{}»: {error}", path.display())
                })?,
            );
        }

        let mut first_child = null_mut();
        let parent = SHBindToParent::<IShellFolder>(pidls[0].0, Some(&mut first_child))
            .map_err(|error| format!("Не удалось получить родительскую папку: {error}"))?;

        let mut child_pidls: Vec<*const ITEMIDLIST> = Vec::with_capacity(paths.len());
        child_pidls.push(first_child.cast());
        for pidl in pidls.iter().skip(1) {
            let mut child = null_mut();
            let _ = SHBindToParent::<IShellFolder>(pidl.0, Some(&mut child))
                .map_err(|error| format!("Не удалось получить элемент выделения: {error}"))?;
            child_pidls.push(child.cast());
        }

        let context_menu = parent
            .GetUIObjectOf::<IContextMenu>(GetForegroundWindow(), &child_pidls, None)
            .map_err(|error| format!("Не удалось получить контекстное меню: {error}"))?;
        show_context_menu(&context_menu, false, paths[0].parent(), selection, false)
    })
}

fn is_drive_root(path: &Path) -> bool {
    use std::path::Component;

    let components: Vec<_> = path.components().collect();
    matches!(
        components.as_slice(),
        [Component::Prefix(_), Component::RootDir] | [Component::RootDir]
    )
}

pub(super) fn show_shell_item(
    parsing_name: &str,
    selection: crate::context_menu::MenuSelection,
) -> Result<Option<crate::context_menu::Action>, String> {
    let wide_name: Vec<u16> = parsing_name.encode_utf16().chain(Some(0)).collect();
    with_com(|| unsafe {
        let item_pidl = parse_display_name(PCWSTR(wide_name.as_ptr())).map_err(|error| {
            format!("Не удалось открыть элемент оболочки «{parsing_name}»: {error}")
        })?;
        show_item_pidl(&item_pidl, false, None, selection)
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

        folders.dedup_by(|left, right| left.path.eq_ignore_ascii_case(&right.path));
        Ok(folders)
    })
}

pub(super) fn show_quick_access_item(
    path: &Path,
    selection: crate::context_menu::MenuSelection,
) -> Result<Option<crate::context_menu::Action>, String> {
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
                return Err(format!(
                    "Папка «{}» не найдена в Быстром доступе.",
                    path.display()
                ));
            }

            let child_pidl = Pidl(child_pidls[0]);
            let item: IShellItem =
                SHCreateItemWithParent(Some(quick_access_pidl.0), &quick_access, child_pidl.0)
                    .map_err(|error| {
                        format!("Не удалось прочитать папку из Быстрого доступа: {error}")
                    })?;
            let Ok(item_path) = shell_item_display_name(&item, SIGDN_FILESYSPATH) else {
                continue;
            };
            if !item_path.eq_ignore_ascii_case(&path.to_string_lossy()) {
                continue;
            }

            let context_menu = quick_access
                .GetUIObjectOf::<IContextMenu>(GetForegroundWindow(), &[child_pidl.0.cast()], None)
                .map_err(|error| format!("Не удалось получить контекстное меню: {error}"))?;
            return show_context_menu(&context_menu, false, path.parent(), selection, false);
        }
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
    selection: crate::context_menu::MenuSelection,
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
        show_context_menu(
            &context_menu,
            false,
            path.is_dir().then_some(path),
            selection,
            true,
        )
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
    working_dir: Option<&Path>,
    selection: crate::context_menu::MenuSelection,
) -> Result<Option<crate::context_menu::Action>, String> {
    let mut child_pidl = null_mut();
    let parent = SHBindToParent::<IShellFolder>(item_pidl.0, Some(&mut child_pidl))
        .map_err(|error| format!("Не удалось получить родительскую папку: {error}"))?;
    let context_menu = parent
        .GetUIObjectOf::<IContextMenu>(GetForegroundWindow(), &[child_pidl], None)
        .map_err(|error| format!("Не удалось получить контекстное меню: {error}"))?;
    show_context_menu(&context_menu, allow_rename, working_dir, selection, false)
}

unsafe fn show_context_menu(
    context_menu: &IContextMenu,
    allow_rename: bool,
    working_dir: Option<&Path>,
    selection: crate::context_menu::MenuSelection,
    include_app_menus: bool,
) -> Result<Option<crate::context_menu::Action>, String> {
    let menu =
        PopupMenu(CreatePopupMenu().map_err(|error| format!("Не удалось создать меню: {error}"))?);
    let flags = CMF_NORMAL
        | if allow_rename {
            CMF_CANRENAME
        } else {
            Default::default()
        };
    let query_result = context_menu.QueryContextMenu(menu.0, 0, 1, 0x7fff, flags);
    query_result
        .ok()
        .map_err(|error| format!("Не удалось заполнить контекстное меню: {error}"))?;
    let first_app_command = if include_app_menus {
        let first_command = (query_result.0 as u32 & 0xffff).saturating_add(1);
        if first_command + APP_COMMAND_COUNT - 1 > 0x7fff {
            return Err(String::from(
                "Не удалось добавить команды отображения и сортировки в контекстное меню.",
            ));
        }
        append_app_submenus(menu.0, first_command, selection)?;
        Some(first_command)
    } else {
        None
    };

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
        if let Some(first_command) = first_app_command {
            if let Some(action) = app_action_for_command(command.0 as u32, first_command) {
                return Ok(Some(action));
            }
        }
        if let Some(action) = find_intercepted_action(menu.0, command.0 as u32) {
            return Ok(Some(action));
        }

        let is_create_command = is_new_item_command(menu.0, command.0 as u32);
        let entries_before_creation = if is_create_command {
            working_dir.map(directory_entries).transpose()?
        } else {
            None
        };
        let command_offset = command.0 as u32 - 1;
        let working_dir_wide = working_dir.map(|directory| {
            directory
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>()
        });
        let working_dir_wide = working_dir_wide
            .as_ref()
            .map_or(PCWSTR::null(), |directory| PCWSTR(directory.as_ptr()));
        let command_info = CMINVOKECOMMANDINFOEX {
            cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: CMIC_MASK_UNICODE,
            hwnd: owner,
            lpVerb: PCSTR(command_offset as *const u8),
            lpParameters: PCSTR(null()),
            lpDirectory: PCSTR(null()),
            nShow: 1,
            dwHotKey: 0,
            hIcon: Default::default(),
            lpTitle: PCSTR(null()),
            lpVerbW: PCWSTR(command_offset as *const u16),
            lpParametersW: PCWSTR(null()),
            lpDirectoryW: working_dir_wide,
            lpTitleW: PCWSTR(null()),
            ptInvoke: POINT::default(),
        };
        context_menu
            .InvokeCommand(&command_info as *const _ as *const CMINVOKECOMMANDINFO)
            .map_err(|error| format!("Не удалось выполнить команду меню: {error}"))?;

        if let (Some(directory), Some(entries_before_creation)) =
            (working_dir, entries_before_creation)
        {
            if let Some(created_path) = single_created_entry(directory, &entries_before_creation)? {
                return Ok(Some(crate::context_menu::Action::RenameCreated(
                    created_path,
                )));
            }
        }
    }

    Ok(None)
}

fn directory_entries(directory: &Path) -> Result<HashSet<PathBuf>, String> {
    std::fs::read_dir(directory)
        .map_err(|error| {
            format!(
                "Не удалось прочитать папку {}: {error}",
                directory.display()
            )
        })?
        .map(|entry| {
            entry.map(|entry| entry.path()).map_err(|error| {
                format!(
                    "Не удалось прочитать содержимое папки {}: {error}",
                    directory.display()
                )
            })
        })
        .collect()
}

fn single_created_entry(
    directory: &Path,
    entries_before_creation: &HashSet<PathBuf>,
) -> Result<Option<PathBuf>, String> {
    let entries_after_creation = directory_entries(directory)?;
    if entries_before_creation
        .iter()
        .any(|path| !entries_after_creation.contains(path))
    {
        return Ok(None);
    }

    let mut created = entries_after_creation
        .difference(entries_before_creation)
        .cloned();
    let Some(path) = created.next() else {
        return Ok(None);
    };
    if created.next().is_some() {
        return Ok(None);
    }
    Ok(Some(path))
}

unsafe fn is_new_item_command(menu: HMENU, command_id: u32) -> bool {
    is_new_item_command_in_menu(menu, command_id, false)
}

unsafe fn is_new_item_command_in_menu(
    menu: HMENU,
    command_id: u32,
    inside_new_submenu: bool,
) -> bool {
    for position in 0..GetMenuItemCount(Some(menu)) {
        let label = normalize_menu_label(&menu_item_label(menu, position));
        let submenu = GetSubMenu(menu, position);
        if !submenu.is_invalid() {
            if is_new_item_command_in_menu(
                submenu,
                command_id,
                inside_new_submenu || is_new_submenu_label(&label),
            ) {
                return true;
            }
        } else if inside_new_submenu && GetMenuItemID(menu, position) == command_id {
            return true;
        }
    }
    false
}

fn is_new_submenu_label(label: &str) -> bool {
    matches!(label, "создать" | "new")
}

unsafe fn append_app_submenus(
    menu: HMENU,
    first_command: u32,
    selection: crate::context_menu::MenuSelection,
) -> Result<(), String> {
    let view_menu = CreatePopupMenu()
        .map_err(|error| format!("Не удалось создать меню отображения: {error}"))?;
    let sort_menu = match CreatePopupMenu() {
        Ok(menu) => menu,
        Err(error) => {
            let _ = DestroyMenu(view_menu);
            return Err(format!("Не удалось создать меню сортировки: {error}"));
        }
    };
    let grouping_menu = match CreatePopupMenu() {
        Ok(menu) => menu,
        Err(error) => {
            let _ = DestroyMenu(view_menu);
            let _ = DestroyMenu(sort_menu);
            return Err(format!("Не удалось создать меню группировки: {error}"));
        }
    };

    let view_items = [
        ("Список", 0),
        ("Маленькие значки", 1),
        ("Средние значки", 2),
        ("Большие значки", 3),
        ("Огромные значки", 4),
        ("Вес элементов", 5),
    ];
    let sort_items = [
        ("Название", 6),
        ("Дата создания", 7),
        ("Дата изменения", 8),
        ("Тип файла", 9),
        ("Вес", 10),
        ("А–Я", 11),
        ("Я–А", 12),
    ];
    let grouping_items = [
        ("Без группировки", 13),
        ("По имени", 14),
        ("По типу файла", 15),
        ("По размеру", 16),
    ];

    for (label, offset) in view_items {
        let checked = matches!(
            (offset, selection.view),
            (0, crate::context_menu::ViewMode::List)
                | (1, crate::context_menu::ViewMode::SmallIcons)
                | (2, crate::context_menu::ViewMode::MediumIcons)
                | (3, crate::context_menu::ViewMode::LargeIcons)
                | (4, crate::context_menu::ViewMode::HugeIcons)
                | (5, crate::context_menu::ViewMode::Weight)
        );
        if let Err(error) =
            append_labeled_command(view_menu, label, first_command + offset, checked)
        {
            let _ = DestroyMenu(view_menu);
            let _ = DestroyMenu(sort_menu);
            let _ = DestroyMenu(grouping_menu);
            return Err(error);
        }
    }
    for (label, offset) in sort_items {
        let checked = matches!(
            (offset, selection.sort_criterion, selection.sort_direction),
            (6, crate::context_menu::SortCriterion::Name, _)
                | (7, crate::context_menu::SortCriterion::Created, _)
                | (8, crate::context_menu::SortCriterion::Modified, _)
                | (9, crate::context_menu::SortCriterion::FileType, _)
                | (10, crate::context_menu::SortCriterion::Weight, _)
                | (11, _, crate::context_menu::SortDirection::Ascending)
                | (12, _, crate::context_menu::SortDirection::Descending)
        );
        if let Err(error) =
            append_labeled_command(sort_menu, label, first_command + offset, checked)
        {
            let _ = DestroyMenu(view_menu);
            let _ = DestroyMenu(sort_menu);
            let _ = DestroyMenu(grouping_menu);
            return Err(error);
        }
        if offset == 10 {
            if let Err(error) =
                AppendMenuW(sort_menu, MF_SEPARATOR, 0, PCWSTR(null())).map_err(|error| {
                    format!("Не удалось добавить разделитель в меню сортировки: {error}")
                })
            {
                let _ = DestroyMenu(view_menu);
                let _ = DestroyMenu(sort_menu);
                let _ = DestroyMenu(grouping_menu);
                return Err(error);
            }
        }
    }
    for (label, offset) in grouping_items {
        let checked = matches!(
            (offset, selection.grouping),
            (13, crate::context_menu::GroupingCriterion::None)
                | (14, crate::context_menu::GroupingCriterion::Name)
                | (15, crate::context_menu::GroupingCriterion::FileType)
                | (16, crate::context_menu::GroupingCriterion::Weight)
        );
        if let Err(error) =
            append_labeled_command(grouping_menu, label, first_command + offset, checked)
        {
            let _ = DestroyMenu(view_menu);
            let _ = DestroyMenu(sort_menu);
            let _ = DestroyMenu(grouping_menu);
            return Err(error);
        }
    }

    for position in (0..GetMenuItemCount(Some(menu))).rev() {
        if is_builtin_view_sort_group(&menu_item_label(menu, position)) {
            if let Err(error) = DeleteMenu(menu, position as u32, MF_BYPOSITION) {
                let _ = DestroyMenu(view_menu);
                let _ = DestroyMenu(sort_menu);
                let _ = DestroyMenu(grouping_menu);
                return Err(format!("Не удалось убрать системный пункт меню: {error}"));
            }
        }
    }

    let custom_menus = [
        ("Вид", view_menu),
        ("Сортировка", sort_menu),
        ("Группировка", grouping_menu),
    ];
    for (position, (label, submenu)) in custom_menus.into_iter().enumerate() {
        let label: Vec<u16> = label.encode_utf16().chain(Some(0)).collect();
        if let Err(error) = InsertMenuW(
            menu,
            position as u32,
            MF_BYPOSITION | MF_POPUP,
            submenu.0 as usize,
            PCWSTR(label.as_ptr()),
        ) {
            for (_, unowned_submenu) in custom_menus.into_iter().skip(position) {
                let _ = DestroyMenu(unowned_submenu);
            }
            return Err(format!(
                "Не удалось добавить собственные пункты меню: {error}"
            ));
        }
    }
    Ok(())
}

unsafe fn append_labeled_command(
    menu: HMENU,
    label: &str,
    command: u32,
    checked: bool,
) -> Result<(), String> {
    let label: Vec<u16> = label.encode_utf16().chain(Some(0)).collect();
    let flags = MF_STRING
        | if checked {
            MF_CHECKED
        } else {
            Default::default()
        };
    AppendMenuW(menu, flags, command as usize, PCWSTR(label.as_ptr()))
        .map_err(|error| format!("Не удалось добавить пункт контекстного меню: {error}"))
}

fn app_action_for_command(
    command_id: u32,
    first_command: u32,
) -> Option<crate::context_menu::Action> {
    use crate::context_menu::{Action, GroupingCriterion, SortCriterion, SortDirection, ViewMode};

    match command_id.checked_sub(first_command)? {
        0 => Some(Action::SetView(ViewMode::List)),
        1 => Some(Action::SetView(ViewMode::SmallIcons)),
        2 => Some(Action::SetView(ViewMode::MediumIcons)),
        3 => Some(Action::SetView(ViewMode::LargeIcons)),
        4 => Some(Action::SetView(ViewMode::HugeIcons)),
        5 => Some(Action::SetView(ViewMode::Weight)),
        6 => Some(Action::SetSortCriterion(SortCriterion::Name)),
        7 => Some(Action::SetSortCriterion(SortCriterion::Created)),
        8 => Some(Action::SetSortCriterion(SortCriterion::Modified)),
        9 => Some(Action::SetSortCriterion(SortCriterion::FileType)),
        10 => Some(Action::SetSortCriterion(SortCriterion::Weight)),
        11 => Some(Action::SetSortDirection(SortDirection::Ascending)),
        12 => Some(Action::SetSortDirection(SortDirection::Descending)),
        13 => Some(Action::SetGrouping(GroupingCriterion::None)),
        14 => Some(Action::SetGrouping(GroupingCriterion::Name)),
        15 => Some(Action::SetGrouping(GroupingCriterion::FileType)),
        16 => Some(Action::SetGrouping(GroupingCriterion::Weight)),
        _ => None,
    }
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
    find_intercepted_action_in_menu(menu, command_id)
}

unsafe fn find_intercepted_action_in_menu(
    menu: HMENU,
    command_id: u32,
) -> Option<crate::context_menu::Action> {
    for position in 0..GetMenuItemCount(Some(menu)) {
        let label = menu_item_label(menu, position);
        let submenu = GetSubMenu(menu, position);
        if !submenu.is_invalid() {
            let action = find_intercepted_action_in_menu(submenu, command_id);
            if action.is_some() {
                return action;
            }
            continue;
        }

        if GetMenuItemID(menu, position) != command_id {
            continue;
        }

        let normalized_label = normalize_menu_label(&label);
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

fn is_builtin_view_sort_group(label: &str) -> bool {
    matches!(
        normalize_menu_label(label).as_str(),
        "вид" | "view" | "сортировка" | "sort" | "группировка" | "group"
    )
}

#[cfg(test)]
mod tests {
    use super::{is_builtin_view_sort_group, is_new_submenu_label, single_created_entry};
    use crate::context_menu::{SortCriterion, SortDirection, ViewMode};

    #[test]
    fn identifies_shell_menus_to_replace_without_removing_refresh() {
        assert!(is_builtin_view_sort_group("Вид"));
        assert!(is_builtin_view_sort_group("Сортировка"));
        assert!(is_builtin_view_sort_group("Группировка"));
        assert!(!is_builtin_view_sort_group("Обновить"));
    }

    #[test]
    fn identifies_new_submenu_labels() {
        assert!(is_new_submenu_label("создать"));
        assert!(is_new_submenu_label("new"));
        assert!(!is_new_submenu_label("новая папка"));
    }

    #[test]
    fn finds_only_one_entry_created_by_a_menu_command() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock should be after UNIX epoch")
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "eframe-context-menu-create-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).expect("temporary folder should be created");
        std::fs::write(directory.join("existing.txt"), b"existing")
            .expect("existing file should be created");
        let entries_before_creation =
            super::directory_entries(&directory).expect("folder should be readable");

        let created_folder = directory.join("New Folder");
        std::fs::create_dir(&created_folder).expect("new folder should be created");
        assert_eq!(
            single_created_entry(&directory, &entries_before_creation)
                .expect("folder should be readable"),
            Some(created_folder)
        );

        std::fs::write(directory.join("new.txt"), b"new").expect("new file should be created");
        assert_eq!(
            single_created_entry(&directory, &entries_before_creation)
                .expect("folder should be readable"),
            None
        );
        std::fs::remove_dir_all(directory).expect("temporary folder should be removed");
    }

    #[test]
    fn maps_app_menu_commands_to_actions() {
        assert_eq!(
            super::app_action_for_command(105, 100),
            Some(crate::context_menu::Action::SetView(ViewMode::Weight))
        );
        assert_eq!(
            super::app_action_for_command(106, 100),
            Some(crate::context_menu::Action::SetSortCriterion(
                SortCriterion::Name
            ))
        );
        assert_eq!(
            super::app_action_for_command(112, 100),
            Some(crate::context_menu::Action::SetSortDirection(
                SortDirection::Descending
            ))
        );
        assert_eq!(
            super::app_action_for_command(109, 100),
            Some(crate::context_menu::Action::SetSortCriterion(
                SortCriterion::FileType
            ))
        );
        assert_eq!(
            super::app_action_for_command(116, 100),
            Some(crate::context_menu::Action::SetGrouping(
                crate::context_menu::GroupingCriterion::Weight
            ))
        );
        assert_eq!(super::app_action_for_command(117, 100), None);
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
