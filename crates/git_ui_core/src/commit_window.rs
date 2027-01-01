use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use futures::channel::oneshot;

/// What a caller is told once a commit window opened for its folder has closed:
/// that it closed, and whether the folder's changes may have changed, so the
/// caller can give the focus back and read them again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommitWindowOutcome {
    pub closed: bool,
    pub may_have_changed: bool,
}

/// Asks for a commit window over the current window for `folder`, in the
/// repository and worktree of that folder. Implemented by `git_ui`, which
/// registers it with [`set_commit_window_opener`]; crates that may not depend
/// on `git_ui` (such as `agents_window`) only ever see this function and the
/// outcome channel.
pub struct CommitWindowRequest {
    pub folder: PathBuf,
    pub closed: oneshot::Sender<CommitWindowOutcome>,
}

type CommitWindowOpener = dyn Fn(CommitWindowRequest, &mut gpui::Window, &mut gpui::App);

struct CommitWindowOpenerGlobal(Rc<CommitWindowOpener>);

impl gpui::Global for CommitWindowOpenerGlobal {}

/// Registers the opener [`open_commit_window`] calls. `git_ui` installs it
/// from its `init`, next to the file-history opener.
pub fn set_commit_window_opener(
    opener: impl Fn(CommitWindowRequest, &mut gpui::Window, &mut gpui::App) + 'static,
    cx: &mut gpui::App,
) {
    cx.set_global(CommitWindowOpenerGlobal(Rc::new(opener)));
}

/// The window open for a folder, if any, and everyone waiting to hear that
/// it closed. A second call for a folder that already has a window focuses
/// that window instead of building another project and scan of the same
/// folder, and its caller is answered with the same outcome.
struct OpenCommitWindow {
    handle: gpui::AnyWindowHandle,
    waiters: Vec<oneshot::Sender<CommitWindowOutcome>>,
}

#[derive(Default)]
struct OpenCommitWindows {
    by_folder: HashMap<PathBuf, OpenCommitWindow>,
}

impl gpui::Global for OpenCommitWindows {}

fn open_windows(cx: &mut gpui::App) -> &mut OpenCommitWindows {
    if !cx.has_global::<OpenCommitWindows>() {
        cx.set_global(OpenCommitWindows::default());
    }
    cx.global_mut::<OpenCommitWindows>()
}

fn send_outcome(closed: oneshot::Sender<CommitWindowOutcome>, outcome: CommitWindowOutcome) {
    if closed.send(outcome).is_err() {
        log::warn!("the commit window closed but its caller is no longer listening");
    }
}

/// Opens the commit window over `window` for `folder`, if an opener was
/// installed via [`set_commit_window_opener`]. The returned receiver resolves
/// with the outcome when the window closes; calling this with no opener
/// installed resolves it immediately as closed without changes. A folder
/// that already has a window focuses it and answers this caller with the
/// same outcome.
pub fn open_commit_window(
    folder: PathBuf,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) -> oneshot::Receiver<CommitWindowOutcome> {
    let (closed, receiver) = oneshot::channel();
    if let Some(open) = open_windows(cx).by_folder.get_mut(&folder) {
        open.waiters.push(closed);
        let handle = open.handle;
        handle
            .update(cx, |_, window, _| window.activate_window())
            .ok();
        return receiver;
    }
    let opener = cx
        .try_global::<CommitWindowOpenerGlobal>()
        .map(|opener| opener.0.clone());
    match opener {
        Some(opener) => opener(CommitWindowRequest { folder, closed }, window, cx),
        None => {
            // No opener: the caller must not wait forever for a window that
            // will never open.
            send_outcome(
                closed,
                CommitWindowOutcome {
                    closed: true,
                    may_have_changed: false,
                },
            );
        }
    }
    receiver
}

/// Records that the window for `folder` is open. Called by the opener once
/// the window exists; the first caller's sender is carried in `closed`.
pub fn register_open_commit_window(
    folder: &Path,
    handle: gpui::AnyWindowHandle,
    closed: oneshot::Sender<CommitWindowOutcome>,
    cx: &mut gpui::App,
) {
    let windows = open_windows(cx);
    match windows.by_folder.get_mut(folder) {
        Some(open) => {
            open.handle = handle;
            open.waiters.push(closed);
        }
        None => {
            windows.by_folder.insert(
                folder.to_path_buf(),
                OpenCommitWindow {
                    handle,
                    waiters: vec![closed],
                },
            );
        }
    }
}

/// Answers every waiter for `folder` and forgets its window. Called by the
/// opener when the window closes.
pub fn close_commit_window(folder: &Path, outcome: CommitWindowOutcome, cx: &mut gpui::App) {
    let waiters = open_windows(cx)
        .by_folder
        .remove(folder)
        .map(|open| open.waiters)
        .unwrap_or_default();
    for waiter in waiters {
        send_outcome(waiter, outcome);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    async fn an_uninstalled_opener_resolves_closed(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, _| gpui::Empty);
        let mut receiver = window
            .update(cx, |_, window, cx| {
                open_commit_window(PathBuf::from("/nowhere"), window, cx)
            })
            .expect("the window is open");
        let outcome = receiver
            .try_recv()
            .expect("the channel is not cancelled")
            .expect("the receiver answers at once");
        assert_eq!(
            outcome,
            CommitWindowOutcome {
                closed: true,
                may_have_changed: false
            },
            "without an opener the caller is told the window closed without changes"
        );
    }
}
