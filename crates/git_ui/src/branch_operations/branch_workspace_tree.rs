use std::path::PathBuf;

use collections::HashSet;
use gpui::{App, Axis, Entity};
use project::Project;
use serde::{Deserialize, Serialize};
use workspace::{ItemHandle, Member, Pane, Workspace, item::ItemBufferKind};

/// A tab that is not a file (such as Uncommitted Changes), by the kind of
/// item it is and how many file tabs precede it in its side. Only the kind
/// and place are saved; the tab itself stays open and is matched back by
/// kind at a restore.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchOtherTab {
    pub kind: String,
    pub files_before: usize,
}

/// One side of the saved editor area: its files in tab order, how many of the
/// leading tabs are pinned, and the active file. A file can appear in several
/// sides when it is open in several of them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchPane {
    pub paths: Vec<PathBuf>,
    #[serde(default)]
    pub pinned_count: usize,
    #[serde(default)]
    pub active_path: Option<PathBuf>,
    #[serde(default)]
    pub others: Vec<BranchOtherTab>,
    #[serde(default)]
    pub active_other_kind: Option<String>,
}

/// The split tree saved for a branch: an axis with its sizes and its children,
/// or one side. Sizes are the flexes of the live split, in child order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BranchPaneGroup {
    Group {
        axis: Axis,
        #[serde(default)]
        flexes: Vec<f32>,
        children: Vec<BranchPaneGroup>,
    },
    Pane(BranchPane),
}

pub(super) fn single_file_path(
    item: &dyn ItemHandle,
    project: &Project,
    cx: &App,
) -> Option<PathBuf> {
    if item.buffer_kind(cx) != ItemBufferKind::Singleton {
        return None;
    }
    let project_path = item.project_path(cx)?;
    project.absolute_path(&project_path, cx)
}

/// A tab that can't be restored after a restart is told apart by its title.
pub(super) fn other_tab_kind(item: &dyn ItemHandle, cx: &App) -> String {
    match item.to_serializable_item_handle(cx) {
        Some(handle) => handle.serialized_item_kind().to_string(),
        None => format!("title:{}", item.tab_content_text(0, cx)),
    }
}

fn captured_pane(pane: &Entity<Pane>, project: &Project, cx: &App) -> BranchPane {
    let pane_ref = pane.read(cx);
    let mut paths = Vec::new();
    let mut others = Vec::new();
    for item in pane_ref.items() {
        match single_file_path(item.as_ref(), project, cx) {
            Some(path) => paths.push(path),
            None => others.push(BranchOtherTab {
                kind: other_tab_kind(item.as_ref(), cx),
                files_before: paths.len(),
            }),
        }
    }
    let active_path = pane_ref
        .active_item()
        .and_then(|item| single_file_path(item.as_ref(), project, cx));
    let active_other_kind = if active_path.is_none() {
        pane_ref
            .active_item()
            .map(|item| other_tab_kind(item.as_ref(), cx))
    } else {
        None
    };
    BranchPane {
        pinned_count: pane_ref.pinned_count().min(pane_ref.items_len()),
        paths,
        active_path,
        others,
        active_other_kind,
    }
}

fn captured_group(member: &Member, project: &Project, cx: &App) -> BranchPaneGroup {
    match member {
        Member::Pane(pane) => BranchPaneGroup::Pane(captured_pane(pane, project, cx)),
        Member::Axis(axis) => BranchPaneGroup::Group {
            axis: axis.axis,
            flexes: axis.flexes.lock().clone(),
            children: axis
                .members
                .iter()
                .map(|child| captured_group(child, project, cx))
                .collect(),
        },
    }
}

pub(super) fn collect_sides<'a>(group: &'a BranchPaneGroup, sides: &mut Vec<&'a BranchPane>) {
    match group {
        BranchPaneGroup::Pane(pane) => sides.push(pane),
        BranchPaneGroup::Group { children, .. } => {
            for child in children {
                collect_sides(child, sides);
            }
        }
    }
}

/// The files of every side of `group`, in reading order, with repeats removed.
pub fn group_paths(group: &BranchPaneGroup) -> Vec<PathBuf> {
    let mut sides = Vec::new();
    collect_sides(group, &mut sides);
    let mut paths = Vec::new();
    for side in sides {
        for path in &side.paths {
            if !paths.contains(path) {
                paths.push(path.clone());
            }
        }
    }
    paths
}

/// Builds the tree of `workspace`'s editor area and the index of its active
/// side in reading order. Reading the tree needs no window, so a branch
/// change made outside Flint saves it as well.
pub fn capture_tree(workspace: &Workspace, cx: &App) -> (BranchPaneGroup, usize) {
    let project = workspace.project().read(cx);
    let tree = captured_group(workspace.center_tree(), &project, cx);
    let center_panes = workspace.center_panes();
    let active_side = center_panes
        .iter()
        .position(|pane| pane == workspace.active_pane())
        .unwrap_or(0);
    (tree, active_side)
}

/// Drops the files in `removed` and the other tabs that are no longer open
/// (`open_others` holds the kinds of those that are). A side left without tabs
/// disappears, and a group with one child collapses to it. The active file and
/// the pinned count follow the tabs that remain. `kept` gets one entry per
/// side, in reading order. Returns false when the group has no side left.
pub(super) fn prune_group(
    group: &mut BranchPaneGroup,
    removed: &HashSet<PathBuf>,
    open_others: &mut Vec<String>,
    kept: &mut Vec<bool>,
) -> bool {
    match group {
        BranchPaneGroup::Pane(pane) => {
            let keep = prune_side(pane, removed, open_others);
            kept.push(keep);
            keep
        }
        BranchPaneGroup::Group {
            children, flexes, ..
        } => {
            let mut members = Vec::new();
            let mut member_flexes = Vec::new();
            let sizes = flexes.iter().copied().chain(std::iter::repeat(1.0));
            for (child, flex) in children.iter_mut().zip(sizes) {
                if prune_group(child, removed, open_others, kept) {
                    members.push(child.clone());
                    member_flexes.push(flex);
                }
            }
            // The flexes of a split add up to its number of members.
            let scale = members.len() as f32 / member_flexes.iter().sum::<f32>();
            for flex in &mut member_flexes {
                *flex *= scale;
            }
            *children = members;
            *flexes = member_flexes;
            match children.len() {
                0 => false,
                1 => {
                    if let Some(only) = children.pop() {
                        *group = only;
                    }
                    true
                }
                _ => true,
            }
        }
    }
}

fn prune_side(
    side: &mut BranchPane,
    removed: &HashSet<PathBuf>,
    open_others: &mut Vec<String>,
) -> bool {
    let pinned = side.pinned_count;
    let removed_among = |count: usize| {
        side.paths
            .iter()
            .take(count)
            .filter(|path| removed.contains(*path))
            .count()
    };
    let mut pinned_others = 0;
    let mut closed_pinned_others = 0;
    let mut others = Vec::new();
    for (ordinal, other) in side.others.iter().enumerate() {
        let is_pinned = other.files_before + ordinal < pinned;
        pinned_others += usize::from(is_pinned);
        match open_others.iter().position(|kind| *kind == other.kind) {
            Some(slot) => {
                open_others.swap_remove(slot);
                others.push(BranchOtherTab {
                    kind: other.kind.clone(),
                    files_before: other.files_before - removed_among(other.files_before),
                });
            }
            None => closed_pinned_others += usize::from(is_pinned),
        }
    }
    let gone = removed_among(pinned.saturating_sub(pinned_others)) + closed_pinned_others;
    side.pinned_count = pinned.saturating_sub(gone);
    side.others = others;
    side.paths.retain(|path| !removed.contains(path));
    if let Some(active) = &side.active_path
        && !side.paths.contains(active)
    {
        side.active_path = side.paths.first().cloned();
    }
    !side.paths.is_empty() || !side.others.is_empty()
}
