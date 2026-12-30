use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use git::repository::Branch;
use git_ui_core::worktree_dialog::{NewWorktreeRequest, WorktreeBranch, worktree_folder_name};
use git_ui_core::worktree_service::RemoteBranchName;
use gpui::SharedString;
use util::paths::PathExt as _;

use crate::worktree::WorktreeEntry;

const SHORT_SHA_LENGTH: usize = 7;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum CheckoutAction {
    Local,
    NewWorktree,
    ExistingWorktree(PathBuf),
    BranchWorktree(NewWorktreeRequest),
}

#[derive(Clone, PartialEq)]
pub(crate) struct CheckoutRow {
    pub(crate) selector: String,
    pub(crate) name: SharedString,
    pub(crate) detail: Option<SharedString>,
    pub(crate) search_text: String,
    pub(crate) action: CheckoutAction,
}

pub(crate) struct CheckoutSnapshot {
    pub(crate) branches: Vec<Branch>,
    pub(crate) worktrees: Vec<WorktreeEntry>,
    pub(crate) missing_worktrees: Vec<WorktreeEntry>,
    pub(crate) folder: Option<PathBuf>,
    pub(crate) work_directory: Option<PathBuf>,
    pub(crate) real_work_directory: Option<PathBuf>,
    pub(crate) anchor_path: PathBuf,
    pub(crate) default_location: Option<PathBuf>,
}

fn is_folder_worktree(snapshot: &CheckoutSnapshot, path: &Path) -> bool {
    snapshot
        .folder
        .as_ref()
        .is_some_and(|folder| folder.starts_with(path))
        || snapshot.work_directory.as_deref() == Some(path)
        || snapshot.real_work_directory.as_deref() == Some(path)
}

fn compact_path(path: &Path) -> String {
    path.compact().to_string_lossy().into_owned()
}

fn new_worktree_path(
    snapshot: &CheckoutSnapshot,
    local_name: &str,
    taken: &HashSet<PathBuf>,
    reusable: Option<&Path>,
) -> Option<PathBuf> {
    let location = snapshot.default_location.clone().or_else(|| {
        let parent = snapshot.anchor_path.parent()?;
        let repo_name = snapshot.anchor_path.file_name()?;
        Some(parent.join("worktrees").join(repo_name))
    })?;
    let folder = worktree_folder_name(local_name);
    let mut candidate = location.join(&folder);
    let mut suffix = 2usize;
    while taken.contains(&candidate) && reusable != Some(candidate.as_path()) {
        candidate = location.join(format!("{folder}-{suffix}"));
        suffix += 1;
    }
    Some(candidate)
}

fn branch_worktree_request(
    snapshot: &CheckoutSnapshot,
    branch: WorktreeBranch,
    local_name: &str,
    taken: &HashSet<PathBuf>,
    reusable: Option<&Path>,
) -> Option<NewWorktreeRequest> {
    let path = new_worktree_path(snapshot, local_name, taken, reusable)?;
    let repository = snapshot
        .work_directory
        .clone()
        .unwrap_or_else(|| snapshot.anchor_path.clone());
    Some(NewWorktreeRequest {
        repository,
        path,
        branch,
    })
}

pub(crate) fn checkout_rows(snapshot: &CheckoutSnapshot) -> (Vec<CheckoutRow>, usize) {
    let present_by_branch: HashMap<String, &WorktreeEntry> = snapshot
        .worktrees
        .iter()
        .filter_map(|worktree| {
            worktree
                .branch
                .as_ref()
                .map(|branch| (branch.clone(), worktree))
        })
        .collect();
    let missing_by_branch: HashMap<String, &WorktreeEntry> = snapshot
        .missing_worktrees
        .iter()
        .filter_map(|worktree| {
            worktree
                .branch
                .as_ref()
                .map(|branch| (branch.clone(), worktree))
        })
        .collect();
    let local_names: HashSet<String> = snapshot
        .branches
        .iter()
        .filter(|branch| !branch.is_remote())
        .map(|branch| branch.name().to_string())
        .collect();
    let taken: HashSet<PathBuf> = snapshot
        .worktrees
        .iter()
        .chain(snapshot.missing_worktrees.iter())
        .map(|worktree| worktree.path.clone())
        .collect();

    let mut inputs: Vec<&Branch> = snapshot
        .branches
        .iter()
        .filter(|branch| {
            if branch.is_remote() {
                branch
                    .remote_branch_name()
                    .is_some_and(|name| name != "HEAD")
                    && !local_names.contains(branch.name_without_remote())
            } else {
                true
            }
        })
        .collect();
    inputs.sort_by(|left, right| {
        right
            .priority_key()
            .1
            .cmp(&left.priority_key().1)
            .then_with(|| left.name().cmp(right.name()))
            .then_with(|| left.name_without_remote().cmp(right.name_without_remote()))
    });

    let mut rows = Vec::new();
    for branch in inputs {
        if let Some(row) = branch_row(
            snapshot,
            branch,
            &present_by_branch,
            &missing_by_branch,
            &taken,
        ) {
            rows.push(row);
        }
    }
    let branch_rows = rows.len();

    let mut detached: Vec<&WorktreeEntry> = snapshot
        .worktrees
        .iter()
        .filter(|worktree| {
            worktree.branch.is_none() && !is_folder_worktree(snapshot, &worktree.path)
        })
        .collect();
    detached.sort_by(|left, right| left.path.cmp(&right.path));
    rows.extend(detached.into_iter().map(detached_row));
    (rows, branch_rows)
}

fn branch_row(
    snapshot: &CheckoutSnapshot,
    branch: &Branch,
    present_by_branch: &HashMap<String, &WorktreeEntry>,
    missing_by_branch: &HashMap<String, &WorktreeEntry>,
    taken: &HashSet<PathBuf>,
) -> Option<CheckoutRow> {
    let name: SharedString = branch.name().to_string().into();
    let local_name = branch.name_without_remote().to_string();
    if branch.is_remote() {
        let remote = RemoteBranchName::from_branch(branch)?;
        let request = branch_worktree_request(
            snapshot,
            WorktreeBranch::Tracking { remote },
            &local_name,
            taken,
            None,
        );
        let detail = match &request {
            Some(request) => format!(
                "tracks {} · new worktree {}",
                branch.name(),
                compact_path(&request.path)
            ),
            None => format!("tracks {} · new worktree", branch.name()),
        };
        return Some(CheckoutRow {
            selector: format!("checkout-branch-{name}"),
            search_text: name.to_string(),
            detail: Some(detail.into()),
            name,
            action: CheckoutAction::BranchWorktree(request?),
        });
    }
    if let Some(worktree) = present_by_branch.get(&local_name) {
        if is_folder_worktree(snapshot, &worktree.path) {
            return None;
        }
        let place = compact_path(&worktree.path);
        return Some(CheckoutRow {
            selector: format!("checkout-branch-{name}"),
            search_text: format!("{name} {}", worktree.path.display()),
            detail: Some(place.into()),
            name,
            action: CheckoutAction::ExistingWorktree(worktree.path.clone()),
        });
    }
    let missing_path = missing_by_branch
        .get(&local_name)
        .map(|worktree| worktree.path.clone());
    let request = branch_worktree_request(
        snapshot,
        WorktreeBranch::Existing {
            name: local_name.clone(),
        },
        &local_name,
        taken,
        missing_path.as_deref(),
    );
    let detail = match (&request, &missing_path) {
        (Some(request), Some(missing)) => format!(
            "new worktree {} · missing {}",
            compact_path(&request.path),
            compact_path(missing)
        ),
        (Some(request), None) => format!("new worktree {}", compact_path(&request.path)),
        (None, Some(missing)) => format!("new worktree · missing {}", compact_path(missing)),
        (None, None) => "new worktree".to_string(),
    };
    let search_text = match &missing_path {
        Some(missing) => format!("{name} {}", missing.display()),
        None => name.to_string(),
    };
    Some(CheckoutRow {
        selector: format!("checkout-branch-{name}"),
        name,
        detail: Some(detail.into()),
        search_text,
        action: CheckoutAction::BranchWorktree(request?),
    })
}

fn detached_row(worktree: &WorktreeEntry) -> CheckoutRow {
    let folder = worktree
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| compact_path(&worktree.path));
    let short_sha: String = worktree.sha.chars().take(SHORT_SHA_LENGTH).collect();
    let name: SharedString = format!("{folder} · detached {short_sha}").into();
    let place = compact_path(&worktree.path);
    CheckoutRow {
        selector: format!("checkout-detached-{folder}"),
        search_text: format!("{name} {} {}", worktree.path.display(), worktree.sha),
        detail: Some(place.into()),
        name,
        action: CheckoutAction::ExistingWorktree(worktree.path.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use git::repository::Branch;

    fn branch(name: &str, timestamp: Option<i64>) -> Branch {
        let ref_name = if name.starts_with("origin/") {
            format!("refs/remotes/{name}")
        } else {
            format!("refs/heads/{name}")
        };
        Branch {
            is_head: false,
            ref_name: ref_name.into(),
            slashed_remote: None,
            upstream: None,
            most_recent_commit: timestamp.map(|commit_timestamp| git::repository::CommitSummary {
                sha: "abc".into(),
                subject: "subject".into(),
                commit_timestamp,
                author_name: "test".into(),
                has_parent: false,
            }),
        }
    }

    fn entry(path: &str, branch: Option<&str>) -> WorktreeEntry {
        WorktreeEntry {
            path: PathBuf::from(path),
            branch: branch.map(ToOwned::to_owned),
            sha: "0123456789abcdef".into(),
            is_main: path == "/code/app",
        }
    }

    fn snapshot(branches: Vec<Branch>) -> CheckoutSnapshot {
        CheckoutSnapshot {
            branches,
            worktrees: vec![
                entry("/code/app", Some("main")),
                entry("/code/trees/topic", Some("topic")),
                entry("/code/trees/detached-one", None),
            ],
            missing_worktrees: vec![entry("/code/trees/gone", Some("gone"))],
            folder: Some(PathBuf::from("/code/app")),
            work_directory: Some(PathBuf::from("/code/app")),
            real_work_directory: Some(PathBuf::from("/code/app")),
            anchor_path: PathBuf::from("/code/app"),
            default_location: Some(PathBuf::from("/code/worktrees/app")),
        }
    }

    #[test]
    fn rows_order_branches_by_latest_commit_and_name_detached_worktrees_by_folder() {
        let snapshot = snapshot(vec![
            branch("main", Some(10)),
            branch("topic", Some(30)),
            branch("plain", Some(20)),
            branch("gone", Some(40)),
            branch("origin/remote-topic", Some(50)),
            branch("origin/main", Some(60)),
        ]);
        let (rows, branch_rows) = checkout_rows(&snapshot);
        let names: Vec<String> = rows.iter().map(|row| row.name.to_string()).collect();
        assert_eq!(
            names,
            [
                "origin/remote-topic",
                "gone",
                "topic",
                "plain",
                "detached-one · detached 0123456",
            ],
            "the folder's own branch is left to Work in the folder, and origin/main to its local twin: {names:?}"
        );
        assert_eq!(branch_rows, 4);
        let gone = &rows[1];
        assert_eq!(
            gone.action,
            CheckoutAction::BranchWorktree(NewWorktreeRequest {
                repository: PathBuf::from("/code/app"),
                path: PathBuf::from("/code/worktrees/app/gone"),
                branch: WorktreeBranch::Existing {
                    name: "gone".to_string(),
                },
            })
        );
        assert!(
            gone.detail
                .as_ref()
                .is_some_and(|detail| detail.contains("missing"))
        );
        assert!(gone.search_text.contains("/code/trees/gone"));
        assert!(!gone.search_text.contains("worktrees/app"));
        let remote = &rows[0];
        assert!(
            matches!(&remote.action, CheckoutAction::BranchWorktree(request)
                if matches!(&request.branch, WorktreeBranch::Tracking { .. })),
            "{:?}",
            remote.action
        );
        assert_eq!(remote.search_text, "origin/remote-topic");
        let topic = &rows[2];
        assert_eq!(
            topic.action,
            CheckoutAction::ExistingWorktree(PathBuf::from("/code/trees/topic"))
        );
        assert!(topic.search_text.contains("/code/trees/topic"));
        let plain = &rows[3];
        assert_eq!(plain.search_text, "plain");
    }

    #[test]
    fn a_branch_with_a_taken_folder_gets_the_next_folder_before_it_is_chosen() {
        let mut snapshot = snapshot(vec![branch("main", Some(1)), branch("topic/x", Some(2))]);
        snapshot.worktrees = vec![
            entry("/code/app", Some("main")),
            entry("/code/worktrees/app/topic_x", Some("other")),
        ];
        let (rows, _) = checkout_rows(&snapshot);
        let row = rows
            .iter()
            .find(|row| row.name.as_ref() == "topic/x")
            .expect("the branch is listed");
        assert_eq!(
            row.action,
            CheckoutAction::BranchWorktree(NewWorktreeRequest {
                repository: PathBuf::from("/code/app"),
                path: PathBuf::from("/code/worktrees/app/topic_x-2"),
                branch: WorktreeBranch::Existing {
                    name: "topic/x".to_string(),
                },
            })
        );
    }
}
