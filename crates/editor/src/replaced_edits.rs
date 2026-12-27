//! Offers back what the user typed when another program's write of the file took it away.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use edit_history::History;
use gpui::{App, AppContext as _, Context, Entity, Task, TaskExt as _, WeakEntity, Window};
use language::{Buffer, Language};
use util::ResultExt as _;
use workspace::{Toast, Workspace, notifications::NotificationId};

use crate::Editor;

struct ReplacedEditsToast;
struct OverlapToast;
static OFFERS: AtomicU64 = AtomicU64::new(1);

pub(crate) fn init(cx: &mut App) {
    // Tests choose their own directory.
    if cfg!(not(any(test, feature = "test-support"))) {
        let directory = paths::data_dir().join("edit-history");
        let history = History::new(directory, edit_history::SIZE_LIMIT);
        language::set_edit_history(Arc::new(history), cx);
    }
    cx.on_app_quit(|cx| language::edit_history_written(cx))
        .detach();
    cx.observe_new(|workspace: &mut Workspace, _, cx| {
        cx.observe_global::<language::EditHistoryFailure>(report_failure)
            .detach();
        let project = workspace.project().clone();
        cx.subscribe(&project, |workspace, _, event, cx| {
            if let project::Event::WorktreeUpdatedEntries(worktree_id, entries) = event {
                recall_changed(workspace, *worktree_id, entries, cx);
            }
        })
        .detach();
        if let Some(history) = language::edit_history(cx) {
            let project = project.read(cx);
            if project.is_local() {
                let roots = project
                    .visible_worktrees(cx)
                    .map(|worktree| worktree.read(cx).abs_path().to_path_buf())
                    .collect::<Vec<_>>();
                let listed = cx.background_spawn(async move {
                    let mut paths = history.paths().log_err().unwrap_or_default();
                    paths.retain(|path| roots.iter().any(|root| path.starts_with(root)));
                    paths
                });
                recall(workspace, listed, cx);
            }
        }
    })
    .detach();
}

struct HistoryFailureToast;

fn report_failure(workspace: &mut Workspace, cx: &mut Context<Workspace>) {
    let Some(failure) = cx.try_global::<language::EditHistoryFailure>() else {
        return;
    };
    let message = format!(
        "The file is saved, but its edit history is not: {}",
        failure.0
    );
    let toast = Toast::new(NotificationId::unique::<HistoryFailureToast>(), message);
    workspace.show_toast(toast, cx);
}

/// A file without a buffer changes unnoticed otherwise.
fn recall_changed(
    workspace: &mut Workspace,
    worktree_id: project::WorktreeId,
    entries: &project::UpdatedEntriesSet,
    cx: &mut Context<Workspace>,
) {
    if language::edit_history(cx).is_none() {
        return;
    }
    let project = workspace.project().read(cx);
    let Some(worktree) = project.worktree_for_id(worktree_id, cx) else {
        return;
    };
    let worktree = worktree.read(cx);
    if !worktree.is_local() {
        return;
    }
    let paths = entries
        .iter()
        .filter(|(path, _, _)| {
            let project_path = project::ProjectPath {
                worktree_id,
                path: path.clone(),
            };
            project.get_open_buffer(&project_path, cx).is_none()
        })
        .map(|(path, _, _)| worktree.absolutize(path))
        .collect::<Vec<_>>();
    if !paths.is_empty() {
        recall(workspace, Task::ready(paths), cx);
    }
}

/// Offers back what the history has of these files and they no longer have.
fn recall(workspace: &Workspace, paths: Task<Vec<PathBuf>>, cx: &mut Context<Workspace>) {
    let Some(history) = language::edit_history(cx) else {
        return;
    };
    let fs = workspace.project().read(cx).fs().clone();
    let workspace = cx.weak_entity();
    cx.spawn(async move |_, cx| {
        let paths = paths.await;
        let lost = cx
            .background_spawn(async move {
                let mut lost = Vec::new();
                for path in paths {
                    let versions = history.versions(&path).log_err().unwrap_or_default();
                    if versions.is_empty() {
                        continue;
                    }
                    // A file that was deleted or renamed has nothing to compare with.
                    let Ok(current) = fs.load(&path).await else {
                        continue;
                    };
                    let texts = versions
                        .iter()
                        .filter_map(|version| version.texts().log_err())
                        .collect::<Vec<_>>();
                    if let Some(replaced) = language::ReplacedEdits::from_versions(&texts, &current)
                    {
                        lost.push((path, replaced));
                    }
                }
                lost
            })
            .await;
        cx.update(|cx| {
            for (path, replaced) in lost {
                let offer = Offer {
                    buffer: WeakEntity::new_invalid(),
                    name: path
                        .file_name()
                        .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
                    path: Some(path),
                    language: None,
                    replaced,
                };
                show_offer(Arc::new(offer), workspace.clone(), cx);
            }
        });
    })
    .detach();
}

pub(crate) fn offer(editor: &Editor, event: &multi_buffer::Event, cx: &mut Context<Editor>) {
    if !matches!(event, multi_buffer::Event::Reloaded) {
        return;
    }
    let multibuffer = editor.buffer();
    let Some(workspace) = editor.workspace() else {
        return;
    };
    for buffer in multibuffer.read(cx).all_buffers() {
        let Some(replaced) = buffer.update(cx, |buffer, _| buffer.take_replaced_edits()) else {
            continue;
        };
        // What a commit already has is not lost.
        let committed = multibuffer
            .read(cx)
            .diff_for(buffer.read(cx).remote_id())
            .and_then(|diff| diff.read(cx).base_text_string(cx));
        let weak_workspace = workspace.downgrade();
        let weak_buffer = buffer.downgrade();
        let lost = cx.background_spawn(async move {
            let is_lost = replaced.are_lost()
                && !committed.is_some_and(|committed| replaced.are_kept_by(&committed));
            is_lost.then_some(replaced)
        });
        let buffer_of_offer = weak_buffer.clone();
        cx.spawn(async move |_, cx| {
            if let Some(replaced) = lost.await {
                // Offered once: a later write doesn't ask again.
                buffer_of_offer
                    .update(cx, |buffer, _| buffer.forget_recent_edits())
                    .ok();
                cx.update(|cx| {
                    let Some(buffer) = weak_buffer.upgrade() else {
                        return;
                    };
                    let offer = Offer::new(&buffer, replaced, cx);
                    show_offer(Arc::new(offer), weak_workspace, cx);
                });
            }
        })
        .detach();
    }
}

/// What a notification holds on to: it outlives the tab, and the buffer, of its file.
pub(crate) struct Offer {
    buffer: WeakEntity<Buffer>,
    name: String,
    /// Set when the history on disk is what knows of the loss.
    path: Option<PathBuf>,
    language: Option<Arc<Language>>,
    replaced: language::ReplacedEdits,
}

impl Offer {
    pub(crate) fn new(
        buffer: &Entity<Buffer>,
        replaced: language::ReplacedEdits,
        cx: &App,
    ) -> Self {
        let read = buffer.read(cx);
        Self {
            buffer: buffer.downgrade(),
            name: read
                .file()
                .map_or_else(String::new, |file| file.file_name(cx).to_string()),
            path: None,
            language: read.language().cloned(),
            replaced,
        }
    }
}

/// Each loss has a notification of its own, so that a later one takes nothing from an earlier.
fn show_offer(offer: Arc<Offer>, workspace: WeakEntity<Workspace>, cx: &mut App) {
    let Some(shown_in) = workspace.upgrade() else {
        return;
    };
    // One for each loss that a buffer noticed, and one for each file that the history knows of.
    let id = match &offer.path {
        Some(path) => NotificationId::named(format!("replaced-edits-{}", path.display()).into()),
        None => {
            let number = OFFERS.fetch_add(1, Ordering::Relaxed);
            NotificationId::composite::<ReplacedEditsToast>(("offer", number))
        }
    };
    let message = format!("Another program removed your edits to {}", offer.name);
    let toast = Toast::new(id, message).on_click("Restore my edits", move |window, cx| {
        if let Some(workspace) = workspace.upgrade() {
            workspace.update(cx, |workspace, cx| {
                restore(workspace, offer.clone(), window, cx)
            });
        }
    });
    shown_in.update(cx, |workspace, cx| workspace.show_toast(toast, cx));
}

/// Puts the edits back into the file while a tab shows it. Elsewhere they would sit unseen or
/// be gone, so then, as where they overlap newer changes, the user's version opens by itself.
fn restore(
    workspace: &mut Workspace,
    offer: Arc<Offer>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let shown = offer.buffer.upgrade().filter(|buffer| {
        workspace.items_of_type::<Editor>(cx).any(|editor| {
            editor
                .read(cx)
                .buffer()
                .read(cx)
                .all_buffers()
                .contains(buffer)
        })
    });
    let (version, message) = match shown {
        Some(buffer) => match offer.replaced.restored_into(&buffer.read(cx).text()) {
            Ok(restored) => return apply(&buffer, restored, cx),
            Err(version) => (
                version,
                format!(
                    "Your edits overlap newer changes in {}, so the file was not changed. Your \
                     version is in a new tab. Copy what you need from it.",
                    offer.name
                ),
            ),
        },
        None => (
            offer.replaced.users_version(),
            format!(
                "{} is no longer open. Your version is in a new tab. Copy what you need from it.",
                offer.name
            ),
        ),
    };
    forget_versions(&offer, cx);
    open_version(workspace, offer, version, message, window, cx);
}

/// The draft holds the version from here on, so a restart doesn't offer it again.
fn forget_versions(offer: &Offer, cx: &mut App) {
    let (Some(history), Some(path)) = (language::edit_history(cx), offer.path.clone()) else {
        return;
    };
    cx.background_spawn(async move {
        for version in history.versions(&path).log_err().unwrap_or_default() {
            version.remove().log_err();
        }
    })
    .detach();
}

fn apply(buffer: &Entity<Buffer>, restored: String, cx: &mut App) {
    let diff = buffer.update(cx, |buffer, cx| buffer.diff(restored, cx));
    let buffer = buffer.downgrade();
    cx.spawn(async move |cx| {
        let diff = diff.await;
        buffer
            .update(cx, |buffer, cx| {
                buffer.finalize_last_transaction();
                buffer.apply_diff(diff, cx);
                buffer.finalize_last_transaction();
            })
            .ok();
    })
    .detach();
}

/// Opens the user's version in a tab without a file, so that neither the file nor its buffer
/// changes and nothing is written by itself.
fn open_version(
    workspace: &mut Workspace,
    offer: Arc<Offer>,
    version: String,
    message: String,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let language = offer.language.clone();
    let draft = workspace
        .project()
        .clone()
        .update(cx, |project, cx| project.create_buffer(language, true, cx));
    cx.spawn_in(window, async move |workspace, cx| {
        let draft = draft.await;
        workspace.update_in(cx, |workspace, window, cx| {
            show_draft(workspace, draft, offer, version, message, window, cx);
        })
    })
    .detach_and_log_err(cx);
}

/// Shows the user's version in `draft`. Without one, the offer is made again, so that nothing
/// is lost.
pub(crate) fn show_draft(
    workspace: &mut Workspace,
    draft: anyhow::Result<Entity<Buffer>>,
    offer: Arc<Offer>,
    version: String,
    message: String,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let draft = match draft {
        Ok(draft) => draft,
        Err(error) => {
            workspace.show_error(error, cx);
            let workspace = cx.weak_entity();
            cx.defer(move |cx| show_offer(offer, workspace, cx));
            return;
        }
    };
    draft.update(cx, |draft, cx| {
        draft.set_line_ending(offer.replaced.line_ending(), cx);
        draft.edit([(0..0, version)], None, cx);
    });
    let project = workspace.project().clone();
    let editor = cx.new(|cx| Editor::for_buffer(draft, Some(project), window, cx));
    workspace.add_item_to_active_pane(Box::new(editor), None, true, window, cx);
    let toast = Toast::new(NotificationId::unique::<OverlapToast>(), message);
    workspace.show_toast(toast, cx);
}
