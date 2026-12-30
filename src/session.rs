// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Ptyxis Rust contributors

use crate::layout::{Layout, LayoutNode, PaneId, SplitOrientation};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

pub const SESSION_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SessionNode {
    Leaf {
        cwd: String,
        /// Added in session version 2. Version 1 files omit this field and
        /// restore with the default profile.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile_uuid: Option<String>,
    },
    Split {
        orientation: SplitOrientation,
        ratio: f64,
        first: Box<SessionNode>,
        second: Box<SessionNode>,
    },
}

impl SessionNode {
    fn from_layout(
        node: &LayoutNode,
        cwd_by_pane: &HashMap<PaneId, PathBuf>,
        profile_by_pane: &HashMap<PaneId, String>,
    ) -> Self {
        match node {
            LayoutNode::Leaf { pane } => Self::Leaf {
                cwd: cwd_by_pane
                    .get(pane)
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                profile_uuid: profile_by_pane.get(pane).cloned(),
            },
            LayoutNode::Split {
                orientation,
                ratio,
                first,
                second,
                ..
            } => Self::Split {
                orientation: *orientation,
                ratio: *ratio,
                first: Box::new(Self::from_layout(first, cwd_by_pane, profile_by_pane)),
                second: Box::new(Self::from_layout(second, cwd_by_pane, profile_by_pane)),
            },
        }
    }

    fn into_layout(
        self,
        next_pane: &mut PaneId,
        next_split: &mut u64,
        panes: &mut Vec<(PaneId, PathBuf, Option<String>)>,
    ) -> LayoutNode {
        match self {
            Self::Leaf { cwd, profile_uuid } => {
                let pane = *next_pane;
                *next_pane += 1;
                panes.push((pane, PathBuf::from(cwd), profile_uuid));
                LayoutNode::leaf(pane)
            }
            Self::Split {
                orientation,
                ratio,
                first,
                second,
            } => {
                let id = *next_split;
                *next_split += 1;
                // Preserve traversal order for pane IDs by converting the
                // first child before the second child.
                let first = first.into_layout(next_pane, next_split, panes);
                let second = second.into_layout(next_pane, next_split, panes);
                LayoutNode::Split {
                    id,
                    orientation,
                    ratio: if ratio.is_finite() {
                        ratio.clamp(0.05, 0.95)
                    } else {
                        0.5
                    },
                    first: Box::new(first),
                    second: Box::new(second),
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabSession {
    pub root: SessionNode,
    pub focused_index: usize,
    pub maximized_index: Option<usize>,
}

impl TabSession {
    pub fn from_layout(
        layout: &Layout,
        cwd_by_pane: &HashMap<PaneId, PathBuf>,
        profile_by_pane: &HashMap<PaneId, String>,
    ) -> Self {
        let leaves = layout.leaves();
        Self {
            root: SessionNode::from_layout(layout.root(), cwd_by_pane, profile_by_pane),
            focused_index: leaves
                .iter()
                .position(|pane| *pane == layout.focused())
                .unwrap_or(0),
            maximized_index: layout
                .maximized()
                .and_then(|pane| leaves.iter().position(|candidate| *candidate == pane)),
        }
    }

    pub fn into_layout(self) -> Option<(Layout, Vec<(PaneId, PathBuf, Option<String>)>)> {
        let mut next_pane = 1;
        let mut next_split = 1;
        let mut panes = Vec::new();
        let root = self
            .root
            .into_layout(&mut next_pane, &mut next_split, &mut panes);
        if panes.is_empty() {
            return None;
        }
        let focused = panes
            .get(self.focused_index)
            .map(|(pane, _, _)| *pane)
            .unwrap_or(panes[0].0);
        let maximized = self
            .maximized_index
            .and_then(|index| panes.get(index))
            .map(|(pane, _, _)| *pane)
            .filter(|_| panes.len() > 1);
        Layout::from_root(root, focused, maximized).map(|layout| (layout, panes))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub version: u32,
    pub selected_tab: usize,
    pub tabs: Vec<TabSession>,
}

impl Session {
    pub fn new(selected_tab: usize, tabs: Vec<TabSession>) -> Self {
        Self {
            version: SESSION_VERSION,
            selected_tab,
            tabs,
        }
    }

    pub fn is_supported(&self) -> bool {
        (self.version == 1 || self.version == SESSION_VERSION) && !self.tabs.is_empty()
    }

    /// Point every leaf at `profile_uuid` (used by CLI theme apply so the
    /// next launch restores panes on the applied profile instead of the
    /// pre-apply one). Format and layout are unchanged. Returns how many
    /// leaves changed.
    pub fn remap_all_profiles(&mut self, profile_uuid: &str) -> usize {
        fn remap(node: &mut SessionNode, profile_uuid: &str) -> usize {
            match node {
                SessionNode::Leaf {
                    profile_uuid: leaf, ..
                } => {
                    if leaf.as_deref() == Some(profile_uuid) {
                        0
                    } else {
                        *leaf = Some(profile_uuid.to_string());
                        1
                    }
                }
                SessionNode::Split { first, second, .. } => {
                    remap(first, profile_uuid) + remap(second, profile_uuid)
                }
            }
        }
        self.tabs
            .iter_mut()
            .map(|tab| remap(&mut tab.root, profile_uuid))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_round_trip_preserves_tree_ratio_focus_and_cwd() {
        let mut layout = Layout::new();
        let second = layout.split_focused(SplitOrientation::Horizontal);
        let third = layout.split_focused(SplitOrientation::Vertical);
        layout.set_ratio(1, 0.35);
        layout.set_ratio(2, 0.65);
        layout.set_focused(second);
        layout.toggle_maximized();

        let cwd = HashMap::from([
            (1, PathBuf::from("/tmp/one")),
            (second, PathBuf::from("/tmp/two")),
            (third, PathBuf::from("/tmp/three")),
        ]);
        let profiles = HashMap::from([
            (1, "profile-a".to_string()),
            (second, "profile-b".to_string()),
            (third, "profile-a".to_string()),
        ]);
        let tab = TabSession::from_layout(&layout, &cwd, &profiles);
        let json = serde_json::to_string(&Session::new(0, vec![tab])).unwrap();
        let decoded: Session = serde_json::from_str(&json).unwrap();
        assert!(decoded.is_supported());

        let (restored, panes) = decoded
            .tabs
            .into_iter()
            .next()
            .unwrap()
            .into_layout()
            .unwrap();
        assert_eq!(restored.leaves(), vec![1, 2, 3]);
        assert_eq!(restored.focused(), 2);
        assert_eq!(restored.maximized(), Some(2));
        assert_eq!(restored.ratio(1), Some(0.35));
        assert_eq!(restored.ratio(2), Some(0.65));
        assert_eq!(
            panes,
            vec![
                (1, PathBuf::from("/tmp/one"), Some("profile-a".to_string())),
                (2, PathBuf::from("/tmp/two"), Some("profile-b".to_string())),
                (
                    3,
                    PathBuf::from("/tmp/three"),
                    Some("profile-a".to_string())
                ),
            ]
        );
    }

    #[test]
    fn remap_all_profiles_points_every_leaf_at_applied_profile() {
        let tab = TabSession {
            root: SessionNode::Split {
                orientation: SplitOrientation::Horizontal,
                ratio: 0.5,
                first: Box::new(SessionNode::Leaf {
                    cwd: "/tmp".into(),
                    profile_uuid: Some("old-default".into()),
                }),
                second: Box::new(SessionNode::Leaf {
                    cwd: "/tmp".into(),
                    profile_uuid: None,
                }),
            },
            focused_index: 0,
            maximized_index: None,
        };
        let mut session = Session::new(0, vec![tab]);
        assert_eq!(session.remap_all_profiles("applied"), 2);
        assert_eq!(session.remap_all_profiles("applied"), 0);
        let json = serde_json::to_string(&session).unwrap();
        assert_eq!(json.matches("applied").count(), 2);
        assert!(!json.contains("old-default"));
    }

    #[test]
    fn invalid_ratio_is_sanitized_on_restore() {
        let tab = TabSession {
            root: SessionNode::Split {
                orientation: SplitOrientation::Horizontal,
                ratio: f64::NAN,
                first: Box::new(SessionNode::Leaf {
                    cwd: "/tmp".into(),
                    profile_uuid: None,
                }),
                second: Box::new(SessionNode::Leaf {
                    cwd: "/tmp".into(),
                    profile_uuid: None,
                }),
            },
            focused_index: 99,
            maximized_index: Some(99),
        };
        // JSON cannot represent NaN, but a hand-edited model value must still
        // not produce an invalid layout when converted directly.
        let (layout, _) = tab.into_layout().unwrap();
        assert_eq!(layout.ratio(1), Some(0.5));
        assert_eq!(layout.focused(), 1);
        assert_eq!(layout.maximized(), None);
    }
    #[test]
    fn version_one_session_without_profiles_still_restores() {
        let json = r#"{
            "version": 1,
            "selected_tab": 0,
            "tabs": [{
                "root": {"kind": "leaf", "cwd": "/tmp"},
                "focused_index": 0,
                "maximized_index": null
            }]
        }"#;
        let decoded: Session = serde_json::from_str(json).unwrap();
        assert!(decoded.is_supported());
        let (_, panes) = decoded
            .tabs
            .into_iter()
            .next()
            .unwrap()
            .into_layout()
            .unwrap();
        assert_eq!(panes, vec![(1, PathBuf::from("/tmp"), None)]);
    }
}
