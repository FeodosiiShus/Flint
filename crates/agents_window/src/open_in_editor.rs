//! The one way from the agents window to the editor windows, so that every control picks the
//! same window, raises it the same way and reports what went wrong.

use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use gpui::{App, Task, Window, WindowHandle};
use workspace::{
    AppState, MultiWorkspace, OpenOptions, OpenResult, invalid_item_view::InvalidItemView,
    notifications::DetachAndPromptErr as _,
};

use crate::agents_window_handle;

/// Brings `window` in front of the app's other windows and the app in front of other apps. In
/// this order, as the platform brings the window that is in front when the app activates along.
pub(crate) fn raise_window(window: &Window, cx: &App) {
    window.activate_window();
    cx.activate(true);
}

/// Opens `path` in the editor window that has its project open, or else in the one the user came
/// from, and brings that window to the front. `window` is the agents window, which reports a
/// failure.
pub(crate) fn show_in_editor(path: PathBuf, window: &Window, cx: &mut App) {
    let message = format!("Could not open {} in the editor", path.display());
    open_paths(vec![path], true, cx).detach_and_prompt_err(&message, window, cx, |_, _, _| None);
}

/// Opens `paths` like [`show_in_editor`], but leaves the windows in the order they are: for files
/// an agent opens while the user may be typing. Fails if one of the files does not open, as the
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
