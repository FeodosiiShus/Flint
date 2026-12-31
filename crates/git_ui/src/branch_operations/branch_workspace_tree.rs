use std::path::{Path, PathBuf};

use anyhow::Result;
use collections::HashSet;
use gpui::{App, AsyncWindowContext, Axis, Context, Entity, EntityId, Window};
use project::Project;
use serde::{Deserialize, Serialize};
use util::ResultExt as _;
use workspace::{ItemHandle, Member, Pane, PaneAxis, SaveIntent, Workspace};

use workspace::item::ItemBufferKind;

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

fn single_file_path(item: &dyn ItemHandle, project: &Project, cx: &App) -> Option<PathBuf> {
    if item.buffer_kind(cx) != ItemBufferKind::Singleton {
        return None;
    }
    let project_path = item.project_path(cx)?;
    project.absolute_path(&project_path, cx)
}

fn other_tab_kind(item: &dyn ItemHandle, cx: &App) -> Option<String> {
    item.to_serializable_item_handle(cx)
        .map(|handle| handle.serialized_item_kind().to_string())
}

fn captured_pane(pane: &Entity<Pane>, project: &Project, cx: &App) -> BranchPane {
    let pane_ref = pane.read(cx);
    let mut paths = Vec::new();
    let mut others = Vec::new();
    for item in pane_ref.items() {
        match single_file_path(item.as_ref(), project, cx) {
            Some(path) => paths.push(path),
            None => {
                if let Some(kind) = other_tab_kind(item.as_ref(), cx) {
                    others.push(BranchOtherTab {
                        kind,
                        files_before: paths.len(),
                    });
                }
            }
        }
    }
    let active_path = pane_ref
        .active_item()
        .and_then(|item| single_file_path(item.as_ref(), project, cx));
    let active_other_kind = if active_path.is_none() {
        pane_ref
            .active_item()
            .and_then(|item| other_tab_kind(item.as_ref(), cx))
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

fn collect_sides<'a>(group: &'a BranchPaneGroup, sides: &mut Vec<&'a BranchPane>) {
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

/// Drops the files in `removed` from every side. A side left without tabs
/// disappears, and a group with one child collapses to it. The active file
/// and the pinned count follow the tabs that remain. Returns false when the
/// group has no side left.
fn prune_group(group: &mut BranchPaneGroup, removed: &HashSet<PathBuf>) -> bool {
    match group {
        BranchPaneGroup::Pane(pane) => {
            pane.paths.retain(|path| !removed.contains(path));
            if let Some(active) = &pane.active_path
                && !pane.paths.contains(active)
            {
                pane.active_path = pane.paths.first().cloned();
            }
            pane.pinned_count = pane.pinned_count.min(pane.paths.len());
            !pane.paths.is_empty()
        }
        BranchPaneGroup::Group {
            children, flexes, ..
        } => {
            let mut kept = Vec::new();
            let mut kept_flexes = Vec::new();
            for (child, flex) in children.iter_mut().zip(flexes.iter().copied()) {
                if prune_group(child, removed) {
                    kept.push(child.clone());
                    kept_flexes.push(flex);
                }
            }
            *children = kept;
            *flexes = kept_flexes;
            match children.len() {
                0 => false,
                1 => {
                    if let Some(only) = children.first().cloned() {
                        *group = only;
                    }
                    true
                }
                _ => true,
            }
        }
    }
}

/// Whether `path` has no file left. Opening it would make an empty new buffer
/// that Save would write there. A tab that is still open stays as it is. The
/// file system is asked directly, because a buffer loaded for a file that a
/// checkout has just brought back can still report the state it had while the
/// file was gone.
async fn is_removed(
    workspace: &Entity<Workspace>,
    path: &Path,
    cx: &mut AsyncWindowContext,
) -> bool {
    let Some((is_open, fs)) = workspace
        .update_in(cx, |workspace, _, cx| {
            let project = workspace.project().read(cx);
            let is_open = workspace
                .items(cx)
                .any(|item| single_file_path(item.as_ref(), &project, cx).as_deref() == Some(path));
            (is_open, workspace.app_state().fs.clone())
        })
        .log_err()
    else {
        return false;
    };
    if is_open {
        return false;
    }
    fs.metadata(path)
        .await
        .log_err()
        .is_some_and(|metadata| metadata.is_none())
}

/// Closes the file tabs of `pane` that are not kept. Tabs that are not files
/// are never closed here.
fn close_unkept(
    pane: &Entity<Pane>,
    keep: &HashSet<PathBuf>,
    project: &Entity<Project>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<gpui::Task<anyhow::Result<()>>> {
    let to_close = {
        let project_ref = project.read(cx);
        pane.read(cx)
            .items()
            .filter_map(|item| {
                let path = single_file_path(item.as_ref(), &project_ref, cx)?;
                (!keep.contains(&path)).then(|| item.item_id())
            })
            .collect::<Vec<_>>()
    };
    to_close
        .into_iter()
        .map(|item_id| {
            pane.update(cx, |pane, cx| {
                pane.close_item_by_id(item_id, SaveIntent::Close, window, cx)
            })
        })
        .collect()
}

/// Opens `path` in `pane`, activating it there when `focus` is set. A pane
/// that already has the file reuses its editor; a pane that has not gets one
/// of its own, so a file saved in two sides ends up open in both.
async fn open_in(
    workspace: &Entity<Workspace>,
    pane: &Entity<Pane>,
    path: &Path,
    focus: bool,
    cx: &mut AsyncWindowContext,
) {
    let opening = workspace.update_in(cx, |workspace, window, cx| {
        let project_path = workspace.project().read(cx).find_project_path(path, cx)?;
        Some(workspace.open_path(project_path, Some(pane.downgrade()), focus, window, cx))
    });
    match opening {
        Ok(Some(task)) => {
            task.await.log_err();
        }
        Ok(None) => {}
        Err(error) => log::error!("could not restore {}: {error:#}", path.display()),
    }
}

fn pane_files(pane: &Entity<Pane>, project: &Project, cx: &App) -> Vec<PathBuf> {
    pane.read(cx)
        .items()
        .filter_map(|item| single_file_path(item.as_ref(), project, cx))
        .collect()
}

/// How many of `side_paths`' leading paths are already the pane's file tabs,
/// in order. Tabs that are not files do not count.
fn placed_prefix(
    pane: &Entity<Pane>,
    side_paths: &[PathBuf],
    project: &Project,
    cx: &App,
) -> usize {
    let mut placed = 0;
    for item in pane.read(cx).items() {
        let Some(path) = single_file_path(item.as_ref(), project, cx) else {
            continue;
        };
        if side_paths.get(placed) == Some(&path) {
            placed += 1;
        } else {
            break;
        }
    }
    placed
}

/// The absolute tab index where file tab `index` of `side` belongs in `pane`:
/// the file index plus the other tabs already ahead of that place.
fn absolute_index(pane: &Entity<Pane>, index: usize, project: &Project, cx: &App) -> usize {
    index
        + other_tabs(pane, project, cx)
            .iter()
            .filter(|(before, _)| *before <= index)
            .count()
}

/// One live side before a restore: its pane, its file tabs, and its other
/// tabs by (files before them, item id).
type LiveSide = (Entity<Pane>, Vec<PathBuf>, Vec<(usize, EntityId)>);

/// Snapshots the live center panes and holds them in place while the restore
/// runs: one that empties must not close on the restore about to fill it.
fn snapshot_live(
    workspace: &Entity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<Vec<LiveSide>> {
    workspace.update_in(cx, |workspace, _window, cx| {
        let project_handle = workspace.project().clone();
        let panes = workspace.center_panes();
        for pane in &panes {
            pane.update(cx, |pane, cx| pane.set_close_pane_if_empty(false, cx));
        }
        panes
            .into_iter()
            .map(|pane| {
                let project = project_handle.read(cx);
                let files = pane_files(&pane, &project, cx);
                let others = other_tabs(&pane, &project, cx);
                (pane, files, others)
            })
            .collect::<Vec<_>>()
    })
}

/// Closes the file tabs the restore does not keep. Tabs that are not files
/// are never closed here.
async fn close_unkept_tabs(
    workspace: &Entity<Workspace>,
    keep: &HashSet<PathBuf>,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let closing = workspace.update_in(cx, |workspace, window, cx| {
        let project_handle = workspace.project().clone();
        let mut tasks = Vec::new();
        for pane in workspace.center_panes() {
            tasks.extend(close_unkept(&pane, keep, &project_handle, window, cx));
        }
        tasks
    })?;
    for close in closing {
        close.await.log_err();
    }
    Ok(())
}

/// Builds the new tree from the saved one, reusing the live center panes in
/// reading order and minting panes for the sides beyond them. It is not
/// installed yet: every editor is put in its side first.
fn build_root(
    workspace: &Entity<Workspace>,
    tree: &BranchPaneGroup,
    live: &[LiveSide],
    cx: &mut AsyncWindowContext,
) -> Result<Option<Member>> {
    workspace.update_in(cx, |workspace, window, cx| {
        let mut pool = live
            .iter()
            .map(|(pane, _files, _others)| pane.clone())
            .collect::<Vec<_>>();
        build_member(tree, &mut pool, workspace, window, cx)
    })
}

/// Editors that are open somewhere move to their side, in side order, so
/// each one lands where its tab belongs among the tabs already placed.
fn move_open_editors(
    workspace: &Entity<Workspace>,
    targets: &[Entity<Pane>],
    sides: &[BranchPane],
    live: &[LiveSide],
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    workspace.update_in(cx, |workspace, window, cx| {
        let project_handle = workspace.project().clone();
        for (target, side) in targets.iter().zip(sides.iter()) {
            for (index, path) in side.paths.iter().enumerate() {
                let placed = {
                    let project = project_handle.read(cx);
                    let prefix = side.paths.get(..=index).unwrap_or(&side.paths);
                    placed_prefix(target, prefix, &project, cx)
                };
                if placed > index {
                    continue;
                }
                let source = {
                    let project = project_handle.read(cx);
                    live.iter().find_map(|(source_pane, _files, _others)| {
                        (source_pane != target).then(|| {
                            source_pane
                                .read(cx)
                                .items()
                                .find_map(|item| {
                                    let item_path = single_file_path(item.as_ref(), &project, cx)?;
                                    (item_path == *path).then(|| item.item_id())
                                })
                                .map(|item_id| (source_pane.clone(), item_id))
                        })?
                    })
                };
                if let Some((source_pane, item_id)) = source {
                    let dest = {
                        let project = project_handle.read(cx);
                        absolute_index(target, index, &project, cx)
                    };
                    workspace::move_item(&source_pane, target, item_id, dest, false, window, cx);
                }
            }
        }
    })?;
    Ok(())
}

/// Files that are open in no pane yet are opened in their side. A file saved
/// in two sides gets a clone of its editor in the second side: `open_path`
/// in that pane would reuse the editor from the first side.
async fn open_missing_files(
    workspace: &Entity<Workspace>,
    targets: &[Entity<Pane>],
    sides: &[BranchPane],
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    for (target, side) in targets.iter().zip(sides.iter()) {
        for (path_index, path) in side.paths.iter().enumerate() {
            let placement = workspace.update_in(cx, |workspace, _window, cx| {
                let project = workspace.project().read(cx);
                let here = target.read(cx).items().any(|item| {
                    single_file_path(item.as_ref(), &project, cx).as_ref() == Some(path)
                });
                let elsewhere = workspace.center_panes().into_iter().find_map(|pane| {
                    (pane != *target).then(|| {
                        pane.read(cx).items().find_map(|item| {
                            let item_path = single_file_path(item.as_ref(), &project, cx)?;
                            (item_path == *path).then(|| item.boxed_clone())
                        })
                    })?
                });
                let can_clone = elsewhere.as_ref().is_some_and(|item| item.can_split(cx));
                let database_id = workspace.database_id();
                (here, elsewhere, can_clone, database_id)
            })?;
            if placement.0 {
                continue;
            }
            if let Some(existing) = &placement.1 {
                if placement.2 {
                    let task = workspace.update_in(cx, |_workspace, window, cx| {
                        existing.clone_on_split(placement.3, window, cx)
                    })?;
                    if let Some(clone) = task.await {
                        workspace.update_in(cx, |workspace, window, cx| {
                            let project_handle = workspace.project().clone();
                            let index = {
                                let project = project_handle.read(cx);
                                absolute_index(target, path_index, &project, cx)
                            };
                            target.update(cx, |pane, cx| {
                                pane.add_item(clone, false, false, Some(index), window, cx);
                            });
                        })?;
                        continue;
                    }
                }
            }
            open_in(workspace, target, path, false, cx).await;
        }
    }
    Ok(())
}

/// Files opened during the checkout stay open, in the active side.
async fn open_during_checkout(
    workspace: &Entity<Workspace>,
    targets: &[Entity<Pane>],
    active_side: usize,
    also_open: &[PathBuf],
    removed: &HashSet<PathBuf>,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let Some(active_pane) = targets.get(active_side).or_else(|| targets.first()) else {
        return Ok(());
    };
    for path in also_open {
        if removed.contains(path) {
            continue;
        }
        let is_open_here = workspace.update_in(cx, |workspace, _window, cx| {
            let project = workspace.project().read(cx);
            active_pane
                .read(cx)
                .items()
                .any(|item| single_file_path(item.as_ref(), &project, cx).as_ref() == Some(path))
        })?;
        if !is_open_here {
            open_in(workspace, active_pane, path, false, cx).await;
        }
    }
    Ok(())
}

/// Every file tab in its saved place. An editor that was opened or moved in
/// can land after the active tab instead of where its tab belongs, so put
/// each one right within its pane.
fn order_file_tabs(
    workspace: &Entity<Workspace>,
    targets: &[Entity<Pane>],
    sides: &[BranchPane],
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    workspace.update_in(cx, |workspace, window, cx| {
        let project_handle = workspace.project().clone();
        for (target, side) in targets.iter().zip(sides.iter()) {
            for (index, path) in side.paths.iter().enumerate() {
                let placement = {
                    let project = project_handle.read(cx);
                    let item_id = target.read(cx).items().find_map(|item| {
                        let item_path = single_file_path(item.as_ref(), &project, cx)?;
                        (item_path == *path).then(|| item.item_id())
                    });
                    let dest = item_id.map(|_| absolute_index(target, index, &project, cx));
                    (item_id, dest)
                };
                let Some(item_id) = placement.0 else {
                    continue;
                };
                let dest = placement.1.unwrap_or(index);
                let current = target
                    .read(cx)
                    .items()
                    .position(|item| item.item_id() == item_id);
                if current != Some(dest) {
                    workspace::move_item(target, target, item_id, dest, false, window, cx);
                }
            }
        }
        Ok(())
    })?
}

/// Tabs that are not files go back to the side and place the save recorded
/// for them, matched by kind. A tab the save does not hold stays where it
/// is, unless its pane is not in the new tree, in which case it moves to
/// the first side.
fn place_other_tabs(
    workspace: &Entity<Workspace>,
    targets: &[Entity<Pane>],
    sides: &[BranchPane],
    live: &[LiveSide],
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    workspace.update_in(cx, |workspace, window, cx| {
        let project_handle = workspace.project().clone();
        let mut available: Vec<(Entity<Pane>, EntityId, Option<String>)> = Vec::new();
        for (pane, _files, others) in live {
            for (_files_before, item_id) in others {
                let kind = {
                    let project = project_handle.read(cx);
                    pane.read(cx)
                        .items()
                        .find(|item| item.item_id() == *item_id)
                        .and_then(|item| other_tab_kind(item.as_ref(), cx))
                };
                available.push((pane.clone(), *item_id, kind));
            }
        }
        let mut used: HashSet<EntityId> = HashSet::default();
        for (target, side) in targets.iter().zip(sides.iter()) {
            for other in &side.others {
                let found = available.iter().position(|(_pane, item_id, kind)| {
                    !used.contains(item_id) && kind.as_ref() == Some(&other.kind)
                });
                let Some(slot) = found else {
                    continue;
                };
                let Some((source_pane, item_id, _kind)) = available.get(slot).cloned() else {
                    continue;
                };
                let still_there = source_pane
                    .read(cx)
                    .items()
                    .any(|item| item.item_id() == item_id);
                if !still_there {
                    continue;
                }
                used.insert(item_id);
                let dest = {
                    let project = project_handle.read(cx);
                    absolute_index(target, other.files_before, &project, cx)
                };
                workspace::move_item(&source_pane, target, item_id, dest, false, window, cx);
            }
        }
        if let Some(first) = targets.first() {
            for (pane, item_id, _kind) in &available {
                if used.contains(item_id) || targets.contains(pane) {
                    continue;
                }
                let still_there = pane.read(cx).items().any(|item| item.item_id() == *item_id);
                if still_there {
                    let at_end = first.read(cx).items_len();
                    workspace::move_item(pane, first, *item_id, at_end, false, window, cx);
                }
            }
        }
        Ok(())
    })?
}

/// Pins and the active tab of every side, the tree itself, and the live
/// panes' normal close-on-empty behavior. Panes the new tree does not
/// contain are empty by now and left behind.
fn install_tree(
    workspace: &Entity<Workspace>,
    root: Member,
    targets: &[Entity<Pane>],
    sides: &[BranchPane],
    live: &[LiveSide],
    active_side: usize,
    active_hint: Option<&Path>,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    workspace.update_in(cx, |workspace, window, cx| {
        let project_handle = workspace.project().clone();
        for (target, side) in targets.iter().zip(sides.iter()) {
            settle_pins_and_active(target, side, &project_handle, window, cx);
        }
        let orphans: Vec<Entity<Pane>> = workspace
            .panes()
            .iter()
            .filter(|pane| !targets.contains(pane))
            .cloned()
            .collect();
        workspace.set_center_tree(root, cx);
        if let Some(pane) = targets.get(active_side).or_else(|| targets.first()) {
            workspace.activate_restored_pane(pane, window, cx);
            // A file opened during the checkout that was the selected one
            // keeps the selection, in the active side.
            if let Some(hint) = active_hint {
                let index = {
                    let project = project_handle.read(cx);
                    pane.read(cx).items().position(|item| {
                        single_file_path(item.as_ref(), &project, cx).as_deref() == Some(hint)
                    })
                };
                if let Some(index) = index {
                    pane.update(cx, |pane, cx| {
                        pane.activate_item(index, true, true, window, cx);
                    });
                }
            }
        }
        for orphan in orphans {
            workspace.forget_restored_pane(&orphan);
        }
        for (pane, _files, _others) in live {
            workspace.finish_restored_pane(pane, cx);
        }
        Ok(())
    })?
}

/// The other tabs of `pane`: for each, how many file tabs precede it and its
/// item id.
fn other_tabs(pane: &Entity<Pane>, project: &Project, cx: &App) -> Vec<(usize, EntityId)> {
    let mut files_seen = 0;
    let mut others = Vec::new();
    for item in pane.read(cx).items() {
        if single_file_path(item.as_ref(), project, cx).is_some() {
            files_seen += 1;
        } else {
            others.push((files_seen, item.item_id()));
        }
    }
    others
}

/// Sets `pane`'s pinned count to the side's and activates the side's active
/// file in it.
fn settle_pins_and_active(
    pane: &Entity<Pane>,
    side: &BranchPane,
    project: &Entity<Project>,
    window: &mut Window,
    cx: &mut App,
) {
    pane.update(cx, |pane, cx| {
        pane.set_pinned_count(side.pinned_count.min(pane.items_len()));
        let index = {
            let project_ref = project.read(cx);
            match &side.active_path {
                Some(active) => pane.items().position(|item| {
                    single_file_path(item.as_ref(), &project_ref, cx).as_ref() == Some(active)
                }),
                None => match &side.active_other_kind {
                    Some(kind) => pane
                        .items()
                        .position(|item| other_tab_kind(item.as_ref(), cx).as_ref() == Some(kind)),
                    None => None,
                },
            }
        };
        if let Some(index) = index {
            pane.activate_item(index, false, false, window, cx);
        }
    });
}

/// Builds the live member for `group`, reusing the panes of `pool` in reading
/// order and minting new ones after it. A side with no files is not built, a
/// group with no surviving child is `None`, and a group with one child
/// collapses to it.
fn build_member(
    group: &BranchPaneGroup,
    pool: &mut Vec<Entity<Pane>>,
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Option<Member> {
    match group {
        BranchPaneGroup::Pane(side) => {
            if side.paths.is_empty() {
                return None;
            }
            let pane = if pool.is_empty() {
                workspace.add_pane_for_restore(window, cx)
            } else {
                pool.remove(0)
            };
            Some(Member::Pane(pane))
        }
        BranchPaneGroup::Group {
            axis,
            flexes,
            children,
        } => {
            let mut members = Vec::new();
            let mut kept_flexes = Vec::new();
            for (child, flex) in children.iter().zip(flexes.iter().copied()) {
                if let Some(member) = build_member(child, pool, workspace, window, cx) {
                    members.push(member);
                    kept_flexes.push(flex);
                }
            }
            match members.len() {
                0 => None,
                1 => members.into_iter().next(),
                _ => Some(Member::Axis(PaneAxis::load(
                    *axis,
                    members,
                    Some(kept_flexes),
                ))),
            }
        }
    }
}

/// The live panes of `root`, in reading order.
fn member_panes(root: &Member) -> Vec<Entity<Pane>> {
    fn collect(member: &Member, panes: &mut Vec<Entity<Pane>>) {
        match member {
            Member::Pane(pane) => panes.push(pane.clone()),
            Member::Axis(axis) => {
                for child in &axis.members {
                    collect(child, panes);
                }
            }
        }
    }
    let mut panes = Vec::new();
    collect(root, &mut panes);
    panes
}

/// Restores `group` into `workspace`.
///
/// A file that is open keeps its editor, which moves to its side, so unsaved
/// changes and the undo history stay. Only files that are not open are opened,
/// in their side and never in the active one by accident. A file saved in two
/// sides is open in both. Tabs that are not files stay in their side, at the
/// same place among the file tabs, or move to the first side when theirs is
/// gone. Files in `also_open` (opened during the checkout) are kept, in the
/// active side, after the saved tabs.
pub async fn restore_tree(
    workspace: &Entity<Workspace>,
    group: &BranchPaneGroup,
    also_open: &[PathBuf],
    active_side: usize,
    active_hint: Option<&Path>,
    cx: &mut AsyncWindowContext,
) -> Result<Vec<PathBuf>> {
    // A file that is gone is left out with its pin, and a side without tabs
    // disappears.
    let mut tree = group.clone();
    let all_paths = group_paths(&tree);
    let mut removed = HashSet::default();
    for path in &all_paths {
        if is_removed(workspace, path, cx).await {
            removed.insert(path.clone());
        }
    }
    prune_group(&mut tree, &removed);
    let missing: Vec<PathBuf> = all_paths
        .into_iter()
        .filter(|path| removed.contains(path))
        .collect();
    let side_count = {
        let mut refs = Vec::new();
        collect_sides(&tree, &mut refs);
        refs.len()
    };
    let active_side = if side_count == 0 {
        0
    } else {
        active_side.min(side_count - 1)
    };

    let keep: HashSet<PathBuf> = group_paths(&tree)
        .into_iter()
        .chain(also_open.iter().cloned())
        .collect();

    let live = snapshot_live(workspace, cx)?;
    close_unkept_tabs(workspace, &keep, cx).await?;

    // The new tree is built from the saved one, reusing the live center panes
    // in reading order and minting panes for the sides beyond them. It is
    // installed only once every editor is in its side, so a pane that the
    // tree does not need stays in the old tree until then.
    let Some(root) = build_root(workspace, &tree, &live, cx)? else {
        return Ok(missing);
    };
    let targets = member_panes(&root);
    let mut side_refs = Vec::new();
    collect_sides(&tree, &mut side_refs);
    let sides: Vec<BranchPane> = side_refs.into_iter().cloned().collect();

    move_open_editors(workspace, &targets, &sides, &live, cx)?;
    open_missing_files(workspace, &targets, &sides, cx).await?;
    open_during_checkout(workspace, &targets, active_side, also_open, &removed, cx).await?;
    order_file_tabs(workspace, &targets, &sides, cx)?;
    place_other_tabs(workspace, &targets, &sides, &live, cx)?;
    install_tree(
        workspace,
        root,
        &targets,
        &sides,
        &live,
        active_side,
        active_hint,
        cx,
    )?;

    Ok(missing)
}
