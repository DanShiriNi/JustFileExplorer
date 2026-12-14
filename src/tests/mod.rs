    use crate::*;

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
    fn cycling_tabs_wraps_in_both_directions() {
        let mut panes = PaneNode::leaf(1, 10);
        assert!(panes.add_tab(1, 11));
        panes.select_tab(1, 10);

        assert_eq!(panes.cycle_tab(1, false), Some(11));
        assert_eq!(panes.cycle_tab(1, false), Some(10));
        assert_eq!(panes.cycle_tab(1, true), Some(11));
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
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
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
