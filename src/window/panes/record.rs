use std::collections::HashSet;

use super::{clamp_ratio, Layout, Node};

impl Layout {
    pub(crate) fn to_record(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub(crate) fn split_record(&self) -> Option<String> {
        (self.panes().len() > 1).then(|| self.to_record())
    }

    pub(crate) fn without_tabs(&self) -> Self {
        let mut empty = self.clone();
        for id in self.panes().iter().map(|pane| pane.id) {
            empty.set_tabs(id, Vec::new());
        }
        empty
    }
}

/// An entry of `flat` that no pane names goes to the active pane.
pub(crate) fn restore(flat: &[String], layout: Option<&str>) -> Layout {
    let parsed = layout
        .filter(|text| !text.is_empty())
        .and_then(|text| serde_json::from_str::<Layout>(text).ok())
        .filter(ids_are_unique);
    let Some(mut layout) = parsed else {
        return Layout::single(flat.to_vec());
    };
    let wanted: HashSet<&str> = flat.iter().map(String::as_str).collect();
    let mut seen: HashSet<String> = HashSet::new();
    trim(&mut layout.root, &wanted, &mut seen);
    if layout.pane(layout.active).is_none() {
        layout.active = layout.panes()[0].id;
    }
    let active = layout.active;
    let missing: Vec<String> = flat
        .iter()
        .filter(|entry| !seen.contains(*entry))
        .cloned()
        .collect();
    if let Some(Node::Leaf(pane)) = super::find_leaf_mut(&mut layout.root, active) {
        pane.tabs.extend(missing);
    }
    layout
}

fn trim(node: &mut Node, wanted: &HashSet<&str>, seen: &mut HashSet<String>) {
    match node {
        Node::Leaf(pane) => pane
            .tabs
            .retain(|tab| wanted.contains(tab.as_str()) && seen.insert(tab.clone())),
        Node::Split {
            ratio,
            first,
            second,
            ..
        } => {
            *ratio = clamp_ratio(*ratio);
            trim(first, wanted, seen);
            trim(second, wanted, seen);
        }
    }
}

fn ids_are_unique(layout: &Layout) -> bool {
    let panes = layout.panes();
    let ids: HashSet<_> = panes.iter().map(|pane| pane.id).collect();
    ids.len() == panes.len() && !ids.contains(&super::PLACEHOLDER)
}
