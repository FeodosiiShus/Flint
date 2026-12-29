//! The one way from the agents window to the editor windows, so that every control picks the
//! same window, switches to it the same way and reports what went wrong.
//!
//! The agents window and the editor the user came from share one place on screen: showing one
//! hides the other.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use fs::Fs;
use futures::{StreamExt as _, channel::mpsc, stream};
use gpui::{
    AnyWindowHandle, App, AsyncApp, AsyncWindowContext, Entity, PromptLevel, Task, TaskExt as _,
    Window, WindowHandle,
};
use project::{
    ProjectPath,
    git_store::{GitStore, GitStoreEvent},
};
use workspace::{
    AppState, MultiWorkspace, OpenOptions, OpenResult, invalid_item_view::InvalidItemView,
    notifications::DetachAndPromptErr as _,
};

use crate::{agents_window_handle, thread_view::ThreadView};

pub(crate) const FILE_IS_MISSING: &str = "This file does not exist.";
pub(crate) const FOLDER_IS_MISSING: &str = "This folder does not exist.";

/// Shows `editor_window` instead of the agents window.
pub(crate) fn show_editor_window(editor_window: &Window, agents_window: AnyWindowHandle, cx: &App) {
    editor_window.take_over_from(agents_window);
    cx.activate(true);
}

#[cfg(test)]
pub(crate) fn show_in_editor(path: PathBuf, window: &Window, cx: &mut App) {
    show_path_in_editor(path, None, None, window, cx);
}

pub(crate) fn show_path_in_editor(
    path: PathBuf,
    project: Option<PathBuf>,
    row: Option<u32>,
    window: &Window,
    cx: &mut App,
) {
    let message = format!("Could not open {} in the editor", path.display());
    let open = open_paths_in(vec![path.clone()], project.as_deref(), true, cx);
    if let Some(row) = row {
        cx.spawn(async move |cx| -> Result<()> {
            let OpenResult {
                window: editor_window,
                workspace,
                opened_items,
            } = open.await?;
            let item = cx.update(|cx| opened_item_for_path(opened_items, &workspace, &path, cx))?;
            let point = language::Point::new(row.saturating_sub(1), 0);
            editor_window.update(cx, |_, window, cx| {
                if let Some(editor) = item.downcast::<editor::Editor>() {
                    editor.update(cx, |editor, cx| {
                        editor.go_to_singleton_buffer_point(point, window, cx)
                    });
                }
            })?;
            anyhow::Ok(())
        })
        .detach_and_prompt_err(&message, window, cx, |_, _, _| None);
    } else {
        open.detach_and_prompt_err(&message, window, cx, |_, _, _| None);
    }
}

pub(crate) fn opened_item_for_path(
    opened_items: Vec<Option<Result<Box<dyn workspace::ItemHandle>>>>,
    workspace: &Entity<workspace::Workspace>,
    path: &Path,
    cx: &App,
) -> Result<Box<dyn workspace::ItemHandle>> {
    let workspace = workspace.read(cx);
    let project = workspace.project().read(cx);
    let mut failure = None;
    for result in opened_items.into_iter().flatten() {
        match result {
            Ok(item) => {
                let is_target = item
                    .project_path(cx)
                    .and_then(|project_path| project.absolute_path(&project_path, cx))
                    .is_some_and(|absolute| absolute.as_path() == path);
                if is_target {
                    return Ok(item);
                }
            }
            Err(error) => {
                if failure.is_none() {
                    failure = Some(error);
                }
            }
        }
    }
    Err(failure.unwrap_or_else(|| anyhow::anyhow!("the file did not open")))
}

/// Like [`show_in_editor`], for a file that may be gone.
pub(crate) fn show_file_in_editor(
    path: PathBuf,
    project: Option<PathBuf>,
    row: Option<u32>,
    window: &Window,
    cx: &mut App,
) {
    show_existing_in_editor(path, project, row, FILE_IS_MISSING, window, cx);
}

/// Like [`show_in_editor`], for a folder that may be gone.
pub(crate) fn show_folder_in_editor(
    path: PathBuf,
    project: Option<PathBuf>,
    window: &Window,
    cx: &mut App,
) {
    show_existing_in_editor(path, project, None, FOLDER_IS_MISSING, window, cx);
}

pub(crate) fn show_file_in_thread(
    path: PathBuf,
    view: &ThreadView,
    row: Option<u32>,
    window: &Window,
    cx: &mut App,
) {
    let project = view.open_project(cx);
    show_file_in_editor(path, Some(project), row, window, cx);
}

pub(crate) fn show_uncommitted_changes(path: PathBuf, window: &Window, cx: &mut App) {
    let message = format!("Could not open uncommitted changes in {}", path.display());
    let agents_window = window.window_handle();
    let open = open_paths(vec![path.clone()], false, cx);
    cx.spawn(async move |cx| -> Result<()> {
        let OpenResult {
            window: editor_window,
            workspace,
            ..
        } = open.await?;
        let project = cx.update(|cx| workspace.read(cx).project().clone());
        let project_path = cx
            .update(|cx| project.read(cx).find_project_path(&path, cx))
            .with_context(|| format!("Flint could not find {} in the editor", path.display()))?;
        let git_store = cx.update(|cx| project.read(cx).git_store().clone());
        let scan_complete = cx
            .update(|cx| {
                let (worktree, _) = project.read(cx).find_worktree(&path, cx)?;
                Some(worktree.read(cx).as_local()?.scan_complete())
            })
            .with_context(|| format!("{} is not a local folder", path.display()))?;
        if !wait_for_repository(&git_store, &path, &project_path, scan_complete, cx).await {
            bail!("{} is not in a Git repository", path.display());
        }
        cx.update(|cx| -> Result<()> {
            git_store.update(cx, |git_store, cx| {
                git_store.set_active_repo_for_path(&project_path, cx);
            });
            editor_window.update(cx, |_, window, cx| {
                show_editor_window(window, agents_window, cx);
                window.refresh();
                window.on_next_frame(|window, _| {
                    window.on_next_frame(|window, cx| {
                        window.dispatch_action(
                            Box::new(zed_actions::git::ViewUncommittedChanges),
                            cx,
                        );
                    });
                });
            })?;
            Ok(())
        })?;
        anyhow::Ok(())
    })
    .detach_and_prompt_err(&message, window, cx, |_, _, _| None);
}

async fn wait_for_repository(
    git_store: &Entity<GitStore>,
    path: &Path,
    project_path: &ProjectPath,
    scan_complete: impl Future<Output = ()>,
    cx: &mut AsyncApp,
) -> bool {
    let (changes_tx, changes) = mpsc::unbounded();
    let _subscription = cx.subscribe(git_store, move |_, event: &GitStoreEvent, _| {
        if matches!(
            event,
            GitStoreEvent::RepositoryAdded | GitStoreEvent::RepositoryUpdated(..)
        ) {
            changes_tx.unbounded_send(()).ok();
        }
    });
    let mut changes = stream::iter([()])
        .chain(changes)
        .take_until(Box::pin(scan_complete));
    loop {
        let is_scanning = changes.next().await.is_some();
        let is_known = git_store.update(cx, |git_store, cx| {
            git_store.activate_parked_repositories_for_path(path, cx);
            git_store
                .repository_and_path_for_project_path(project_path, cx)
                .is_some()
        });
        if is_known || !is_scanning {
            return is_known;
        }
    }
}

/// The editor opens an empty document in the place of what is missing, and saving that would
/// bring the file back.
fn show_existing_in_editor(
    path: PathBuf,
    project: Option<PathBuf>,
    row: Option<u32>,
    missing: &'static str,
    window: &Window,
    cx: &mut App,
) {
    let Some(app_state) = AppState::try_global(cx) else {
        return show_path_in_editor(path, project, row, window, cx);
    };
    window
        .spawn(cx, async move |cx| {
            if !is_on_disk(app_state.fs.as_ref(), &path, missing, cx).await {
                return anyhow::Ok(());
            }
            cx.update(|window, cx| show_path_in_editor(path, project, row, window, cx))
        })
        .detach_and_log_err(cx);
}

/// Whether `path` is on disk. If it isn't, the window says `missing`.
pub(crate) async fn is_on_disk(
    fs: &dyn Fs,
    path: &Path,
    missing: &str,
    cx: &mut AsyncWindowContext,
) -> bool {
    // What can't be looked at is left to whoever opens it, who can say why.
    if !matches!(fs.metadata(path).await, Ok(None)) {
        return true;
    }
    let detail = path.to_string_lossy().into_owned();
    cx.prompt(PromptLevel::Warning, missing, Some(&detail), &["OK"])
        .await
        .ok();
    false
}

/// Opens `paths` like [`show_in_editor`], but changes nothing on screen: for files an agent opens
/// while the user may be typing. Fails if one of the files does not open, as the
/// user does not see the editor that reports it.
pub(crate) fn open_behind(paths: Vec<PathBuf>, cx: &mut App) -> Task<Result<()>> {
    let open = open_paths(paths, false, cx);
    cx.spawn(async move |cx| {
        for item in open.await?.opened_items.into_iter().flatten() {
            if let Some(invalid_item) = item?.downcast::<InvalidItemView>() {
                let error =
                    invalid_item.read_with(cx, |invalid_item, _| invalid_item.error.clone());
                bail!("{error}");
            }
        }
        Ok(())
    })
}

pub(crate) fn open_paths_in(
    paths: Vec<PathBuf>,
    project: Option<&Path>,
    raise_window: bool,
    cx: &mut App,
) -> Task<Result<OpenResult>> {
    let mut paths_to_open = paths;
    if let Some(project) = project
        && !paths_to_open.is_empty()
        && paths_to_open
            .iter()
            .all(|path| path.as_path() != project && path.starts_with(project))
    {
        paths_to_open.insert(0, project.to_path_buf());
    }
    open_paths(paths_to_open, raise_window, cx)
}

/// Opens `paths` in the editor, bringing its window to the front if `raise_window`.
pub(crate) fn open_paths(
    paths: Vec<PathBuf>,
    raise_window: bool,
    cx: &mut App,
) -> Task<Result<OpenResult>> {
    // Spawned because the agents window, which knows where the user came from, is taken out while
    // it handles the click that leads here.
    cx.spawn(async move |cx| {
        cx.update(|cx| {
            let app_state =
                AppState::try_global(cx).context("Flint has not finished starting yet")?;
            let options = OpenOptions {
                preferred_window: window_the_user_came_from(cx),
                raise_window,
                replace_window: agents_window_handle(cx).map(Into::into),
                ..OpenOptions::default()
            };
            anyhow::Ok(workspace::open_paths(&paths, app_state, options, cx))
        })?
        .await
    })
}

fn window_the_user_came_from(cx: &App) -> Option<WindowHandle<MultiWorkspace>> {
    agents_window_handle(cx)?
        .read(cx)
        .ok()?
        .code_window?
        .downcast::<MultiWorkspace>()
}
