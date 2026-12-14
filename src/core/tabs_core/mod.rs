// Tab-panel engine.
use crate::*;

impl crate::MyApp {
    pub(crate) fn sync_active_tab(&mut self) {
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

    pub(crate) fn activate_tab(&mut self, tab_id: u64) {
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

    pub(crate) fn sync_focused_tab(&mut self) {
        if let Some(tab_id) = self.selected_tab_in_pane(self.focused_pane_id) {
            self.activate_tab(tab_id);
        }
    }

    pub(crate) fn add_tab(&mut self, pane_id: u64) {
        self.sync_active_tab();
        let tab = TabState::this_computer();
        let tab_id = tab.id;
        self.tabs.push(tab);
        self.pane_root.add_tab(pane_id, tab_id);
        self.focused_pane_id = pane_id;
        self.activate_tab(tab_id);
    }

    pub(crate) fn cycle_focused_tab(&mut self, reverse: bool) {
        if let Some(tab_id) = self.pane_root.cycle_tab(self.focused_pane_id, reverse) {
            self.activate_tab(tab_id);
        }
    }

    pub(crate) fn split_focused_pane_right(&mut self) {
        self.sync_active_tab();
        let Some(mut tab) = self
            .tabs
            .iter()
            .find(|tab| tab.id == self.active_tab_id)
            .cloned()
        else {
            return;
        };
        let target_pane = self.focused_pane_id;
        let new_pane_id = unique_id();
        tab.id = unique_id();
        let tab_id = tab.id;
        if self.pane_root.split_with_tab(
            target_pane,
            new_pane_id,
            tab_id,
            SplitOrientation::Vertical,
            false,
        ) {
            self.tabs.push(tab);
            self.focused_pane_id = new_pane_id;
            self.activate_tab(tab_id);
        }
    }

    pub(crate) fn close_tab(&mut self, tab_id: u64) {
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
                self.focused_pane_id = self
                    .pane_root
                    .first_leaf_id()
                    .unwrap_or(self.focused_pane_id);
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

    pub(crate) fn selected_tab_in_pane(&self, pane_id: u64) -> Option<u64> {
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

    pub(crate) fn move_tab_to_pane(&mut self, tab_id: u64, target_pane: u64) {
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

    pub(crate) fn reorder_tab_in_pane(&mut self, pane_id: u64, tab_id: u64, index: usize) {
        if self.pane_root.reorder_tab(pane_id, tab_id, index) {
            self.pane_root.select_tab(pane_id, tab_id);
            self.focused_pane_id = pane_id;
            self.activate_tab(tab_id);
        }
    }

    pub(crate) fn tab_insertion_index(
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

    pub(crate) fn split_tab_into_pane(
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
}
