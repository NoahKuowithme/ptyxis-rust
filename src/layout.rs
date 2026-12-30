// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Ptyxis Rust contributors

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub type PaneId = u64;
pub type SplitId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SplitOrientation {
    /// Panes are placed side by side; the divider is vertical.
    Horizontal,
    /// Panes are stacked; the divider is horizontal.
    Vertical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum LayoutNode {
    Leaf {
        pane: PaneId,
    },
    Split {
        id: SplitId,
        orientation: SplitOrientation,
        ratio: f64,
        first: Box<LayoutNode>,
        second: Box<LayoutNode>,
    },
}

impl LayoutNode {
    pub fn leaf(pane: PaneId) -> Self {
        Self::Leaf { pane }
    }

    pub fn leaves(&self) -> Vec<PaneId> {
        let mut leaves = Vec::new();
        self.collect_leaves(&mut leaves);
        leaves
    }

    fn collect_leaves(&self, leaves: &mut Vec<PaneId>) {
        match self {
            Self::Leaf { pane } => leaves.push(*pane),
            Self::Split { first, second, .. } => {
                first.collect_leaves(leaves);
                second.collect_leaves(leaves);
            }
        }
    }

    pub fn contains(&self, pane: PaneId) -> bool {
        match self {
            Self::Leaf { pane: id } => *id == pane,
            Self::Split { first, second, .. } => first.contains(pane) || second.contains(pane),
        }
    }

    fn leaf_count(&self) -> usize {
        match self {
            Self::Leaf { .. } => 1,
            Self::Split { first, second, .. } => first.leaf_count() + second.leaf_count(),
        }
    }

    fn split_leaf(
        &mut self,
        target: PaneId,
        new_pane: PaneId,
        split_id: SplitId,
        orientation: SplitOrientation,
    ) -> bool {
        match self {
            Self::Leaf { pane } if *pane == target => {
                let old = *pane;
                *self = Self::Split {
                    id: split_id,
                    orientation,
                    ratio: 0.5,
                    first: Box::new(Self::leaf(old)),
                    second: Box::new(Self::leaf(new_pane)),
                };
                true
            }
            Self::Leaf { .. } => false,
            Self::Split { first, second, .. } => {
                first.split_leaf(target, new_pane, split_id, orientation)
                    || second.split_leaf(target, new_pane, split_id, orientation)
            }
        }
    }

    /// Removes `target`. Returns `None` when this node itself was the target.
    fn remove_leaf(self, target: PaneId) -> Option<Self> {
        match self {
            Self::Leaf { pane } => {
                if pane == target {
                    None
                } else {
                    Some(Self::leaf(pane))
                }
            }
            Self::Split {
                id,
                orientation,
                ratio,
                first,
                second,
            } => {
                if first.contains(target) {
                    match first.remove_leaf(target) {
                        Some(first) => Some(Self::Split {
                            id,
                            orientation,
                            ratio,
                            first: Box::new(first),
                            second,
                        }),
                        None => Some(*second),
                    }
                } else if second.contains(target) {
                    match second.remove_leaf(target) {
                        Some(second) => Some(Self::Split {
                            id,
                            orientation,
                            ratio,
                            first,
                            second: Box::new(second),
                        }),
                        None => Some(*first),
                    }
                } else {
                    Some(Self::Split {
                        id,
                        orientation,
                        ratio,
                        first,
                        second,
                    })
                }
            }
        }
    }

    fn set_ratio(&mut self, split_id: SplitId, ratio: f64) -> bool {
        match self {
            Self::Leaf { .. } => false,
            Self::Split {
                id,
                ratio: current,
                first,
                second,
                ..
            } => {
                if *id == split_id {
                    *current = ratio.clamp(0.05, 0.95);
                    true
                } else {
                    first.set_ratio(split_id, ratio) || second.set_ratio(split_id, ratio)
                }
            }
        }
    }

    pub fn ratio(&self, split_id: SplitId) -> Option<f64> {
        match self {
            Self::Leaf { .. } => None,
            Self::Split {
                id,
                ratio,
                first,
                second,
                ..
            } => {
                if *id == split_id {
                    Some(*ratio)
                } else {
                    first.ratio(split_id).or_else(|| second.ratio(split_id))
                }
            }
        }
    }

    fn equalize(&mut self) {
        if let Self::Split {
            ratio,
            first,
            second,
            ..
        } = self
        {
            let first_count = first.leaf_count() as f64;
            let total = first_count + second.leaf_count() as f64;
            *ratio = first_count / total;
            first.equalize();
            second.equalize();
        }
    }

    fn validate(&self, panes: &mut HashSet<PaneId>, splits: &mut HashSet<SplitId>) -> bool {
        match self {
            Self::Leaf { pane } => panes.insert(*pane),
            Self::Split {
                id,
                ratio,
                first,
                second,
                ..
            } => {
                splits.insert(*id)
                    && ratio.is_finite()
                    && (0.05..=0.95).contains(ratio)
                    && first.validate(panes, splits)
                    && second.validate(panes, splits)
            }
        }
    }

    fn max_ids(&self) -> (PaneId, SplitId) {
        match self {
            Self::Leaf { pane } => (*pane, 0),
            Self::Split {
                id, first, second, ..
            } => {
                let (first_pane, first_split) = first.max_ids();
                let (second_pane, second_split) = second.max_ids();
                (
                    first_pane.max(second_pane),
                    (*id).max(first_split).max(second_split),
                )
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClosePaneResult {
    Closed { focus: PaneId },
    LastPane,
    NotFound,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    root: LayoutNode,
    focused: PaneId,
    maximized: Option<PaneId>,
    next_pane_id: PaneId,
    next_split_id: SplitId,
}

impl Default for Layout {
    fn default() -> Self {
        Self::new()
    }
}

impl Layout {
    pub fn new() -> Self {
        Self {
            root: LayoutNode::leaf(1),
            focused: 1,
            maximized: None,
            next_pane_id: 2,
            next_split_id: 1,
        }
    }

    pub fn from_root(root: LayoutNode, focused: PaneId, maximized: Option<PaneId>) -> Option<Self> {
        if !root.contains(focused) {
            return None;
        }
        if let Some(maximized) = maximized {
            if !root.contains(maximized) {
                return None;
            }
        }
        let (max_pane, max_split) = root.max_ids();
        let layout = Self {
            root,
            focused,
            maximized,
            next_pane_id: max_pane.saturating_add(1).max(2),
            next_split_id: max_split.saturating_add(1).max(1),
        };
        layout.is_valid().then_some(layout)
    }

    pub fn root(&self) -> &LayoutNode {
        &self.root
    }

    pub fn focused(&self) -> PaneId {
        self.focused
    }

    pub fn maximized(&self) -> Option<PaneId> {
        self.maximized
    }

    pub fn leaves(&self) -> Vec<PaneId> {
        self.root.leaves()
    }

    pub fn pane_count(&self) -> usize {
        self.root.leaf_count()
    }

    pub fn contains(&self, pane: PaneId) -> bool {
        self.root.contains(pane)
    }

    pub fn set_focused(&mut self, pane: PaneId) -> bool {
        if self.contains(pane) {
            self.focused = pane;
            true
        } else {
            false
        }
    }

    pub fn split_focused(&mut self, orientation: SplitOrientation) -> PaneId {
        let new_pane = self.next_pane_id;
        self.next_pane_id += 1;
        let split_id = self.next_split_id;
        self.next_split_id += 1;
        let changed = self
            .root
            .split_leaf(self.focused, new_pane, split_id, orientation);
        debug_assert!(changed);
        self.focused = new_pane;
        self.maximized = None;
        new_pane
    }

    pub fn close_pane(&mut self, pane: PaneId) -> ClosePaneResult {
        if !self.contains(pane) {
            return ClosePaneResult::NotFound;
        }
        if self.pane_count() == 1 {
            return ClosePaneResult::LastPane;
        }

        let leaves_before = self.leaves();
        let removed_index = leaves_before
            .iter()
            .position(|candidate| *candidate == pane)
            .unwrap_or(0);
        let root = std::mem::replace(&mut self.root, LayoutNode::leaf(pane));
        self.root = root
            .remove_leaf(pane)
            .expect("a multi-pane layout remains after removing one pane");

        if self.maximized == Some(pane) {
            self.maximized = None;
        }
        if self.focused == pane || !self.contains(self.focused) {
            let leaves = self.leaves();
            let focus_index = removed_index.min(leaves.len().saturating_sub(1));
            self.focused = leaves[focus_index];
        }
        ClosePaneResult::Closed {
            focus: self.focused,
        }
    }

    pub fn close_focused(&mut self) -> ClosePaneResult {
        self.close_pane(self.focused)
    }

    pub fn focus_next(&mut self) -> PaneId {
        self.focus_by(1)
    }

    pub fn focus_previous(&mut self) -> PaneId {
        self.focus_by(-1)
    }

    fn focus_by(&mut self, delta: isize) -> PaneId {
        let leaves = self.leaves();
        if leaves.is_empty() {
            return self.focused;
        }
        let current = leaves
            .iter()
            .position(|pane| *pane == self.focused)
            .unwrap_or(0) as isize;
        let next = (current + delta).rem_euclid(leaves.len() as isize) as usize;
        self.focused = leaves[next];
        if self.maximized.is_some() {
            self.maximized = Some(self.focused);
        }
        self.focused
    }

    pub fn equalize(&mut self) {
        self.root.equalize();
    }

    pub fn set_ratio(&mut self, split_id: SplitId, ratio: f64) -> bool {
        self.root.set_ratio(split_id, ratio)
    }

    pub fn ratio(&self, split_id: SplitId) -> Option<f64> {
        self.root.ratio(split_id)
    }

    pub fn toggle_maximized(&mut self) -> Option<PaneId> {
        if self.pane_count() <= 1 {
            self.maximized = None;
        } else if self.maximized == Some(self.focused) {
            self.maximized = None;
        } else {
            self.maximized = Some(self.focused);
        }
        self.maximized
    }

    pub fn clear_maximized(&mut self) {
        self.maximized = None;
    }

    pub fn is_valid(&self) -> bool {
        let mut panes = HashSet::new();
        let mut splits = HashSet::new();
        self.root.validate(&mut panes, &mut splits)
            && panes.contains(&self.focused)
            && self
                .maximized
                .map(|pane| panes.contains(&pane))
                .unwrap_or(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_is_recursive_and_focuses_new_pane() {
        let mut layout = Layout::new();
        let second = layout.split_focused(SplitOrientation::Horizontal);
        let third = layout.split_focused(SplitOrientation::Vertical);
        assert_eq!(layout.leaves(), vec![1, second, third]);
        assert_eq!(layout.focused(), third);
        assert!(layout.is_valid());
    }

    #[test]
    fn close_collapses_split_and_chooses_neighbor() {
        let mut layout = Layout::new();
        let second = layout.split_focused(SplitOrientation::Horizontal);
        let third = layout.split_focused(SplitOrientation::Vertical);
        assert_eq!(
            layout.close_pane(second),
            ClosePaneResult::Closed { focus: third }
        );
        assert_eq!(layout.leaves(), vec![1, third]);
        assert!(layout.is_valid());
    }

    #[test]
    fn closing_last_pane_is_reported_without_mutation() {
        let mut layout = Layout::new();
        assert_eq!(layout.close_focused(), ClosePaneResult::LastPane);
        assert_eq!(layout.leaves(), vec![1]);
    }

    #[test]
    fn focus_wraps_in_leaf_order() {
        let mut layout = Layout::new();
        layout.split_focused(SplitOrientation::Horizontal);
        layout.split_focused(SplitOrientation::Horizontal);
        assert_eq!(layout.focus_next(), 1);
        assert_eq!(layout.focus_previous(), 3);
    }

    #[test]
    fn equalize_accounts_for_nested_leaf_counts() {
        let mut layout = Layout::new();
        layout.split_focused(SplitOrientation::Horizontal);
        layout.split_focused(SplitOrientation::Vertical);
        layout.set_ratio(1, 0.9);
        layout.set_ratio(2, 0.9);
        layout.equalize();
        assert!((layout.ratio(1).unwrap() - (1.0 / 3.0)).abs() < f64::EPSILON);
        assert!((layout.ratio(2).unwrap() - 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn ratio_is_clamped() {
        let mut layout = Layout::new();
        layout.split_focused(SplitOrientation::Horizontal);
        assert!(layout.set_ratio(1, 4.0));
        assert_eq!(layout.ratio(1), Some(0.95));
        assert!(layout.set_ratio(1, -4.0));
        assert_eq!(layout.ratio(1), Some(0.05));
    }

    #[test]
    fn maximize_toggles_and_split_restores_layout() {
        let mut layout = Layout::new();
        layout.split_focused(SplitOrientation::Horizontal);
        assert_eq!(layout.toggle_maximized(), Some(2));
        assert_eq!(layout.toggle_maximized(), None);
        assert_eq!(layout.toggle_maximized(), Some(2));
        layout.split_focused(SplitOrientation::Vertical);
        assert_eq!(layout.maximized(), None);
        assert_eq!(layout.pane_count(), 3);
    }
}
