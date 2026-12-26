//! The one way from the agents window to the editor windows, so that every control picks the
//! same window, switches to it the same way and reports what went wrong.
//!
//! The agents window and the editor the user came from share one place on screen: showing one
//! hides the other.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use fs::Fs;
use gpui::{
    AnyWindowHandle, App, AsyncWindowContext, PromptLevel, Task, TaskExt as _, Window, WindowHandle,
};
use workspace::{
    AppState, MultiWorkspace, OpenOptions, OpenResult, invalid_item_view::InvalidItemView,
    notifications::DetachAndPromptErr as _,
};

use crate::agents_window_handle;

pub(crate) const FILE_IS_MISSING: &str = "This file does not exist.";
pub(crate) const FOLDER_IS_MISSING: &str = "This folder does not exist.";

/// Shows `editor_window` instead of the agents window.
pub(crate) fn show_editor_window(editor_window: &Window, agents_window: AnyWindowHandle, cx: &App) {
    editor_window.take_over_from(agents_window);
    cx.activate(true);
}

/// Opens `path` in the editor window that has its project open, or else in the one the user came
/// from, and shows that window instead of the agents window. `window` is the agents window, which
/// reports a failure.
pub(crate) fn show_in_editor(path: PathBuf, window: &Window, cx: &mut App) {
    let message = format!("Could not open {} in the editor", path.display());
    open_paths(vec![path], true, cx).detach_and_prompt_err(&message, window, cx, |_, _, _| None);
}

/// Like [`show_in_editor`], for a file that may be gone.
pub(crate) fn show_file_in_editor(path: PathBuf, window: &Window, cx: &mut App) {
    show_existing_in_editor(path, FILE_IS_MISSING, window, cx);
}

/// Like [`show_in_editor`], for a folder that may be gone.
pub(crate) fn show_folder_in_editor(path: PathBuf, window: &Window, cx: &mut App) {
    show_existing_in_editor(path, FOLDER_IS_MISSING, window, cx);
}

/// The editor opens an empty document in the place of what is missing, and saving that would
/// bring the file back.
fn show_existing_in_editor(path: PathBuf, missing: &'static str, window: &Window, cx: &mut App) {
    let Some(app_state) = AppState::try_global(cx) else {
        return show_in_editor(path, window, cx);
    };
    window
        .spawn(cx, async move |cx| {
            if !is_on_disk(app_state.fs.as_ref(), &path, missing, cx).await {
                return anyhow::Ok(());
            }
            cx.update(|window, cx| show_in_editor(path, window, cx))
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
