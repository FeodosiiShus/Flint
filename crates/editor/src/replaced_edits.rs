//! Offers back what the user typed when another program's write of the file took it away.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use gpui::{App, AppContext as _, Context, Entity, TaskExt as _, WeakEntity, Window};
use language::Buffer;
use workspace::{Toast, Workspace, notifications::NotificationId};

use crate::Editor;

struct ReplacedEditsToast;
static OFFERS: AtomicU64 = AtomicU64::new(1);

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
                cx.update(|cx| show_offer(weak_buffer, weak_workspace, Arc::new(replaced), cx));
            }
        })
        .detach();
    }
}

/// Each loss has a notification of its own, so that a later one takes nothing from an earlier.
fn show_offer(
    weak_buffer: WeakEntity<Buffer>,
    weak_workspace: WeakEntity<Workspace>,
    replaced: Arc<language::ReplacedEdits>,
    cx: &mut App,
) {
    let (Some(buffer), Some(workspace)) = (weak_buffer.upgrade(), weak_workspace.upgrade()) else {
        return;
    };
    let offer = OFFERS.fetch_add(1, Ordering::Relaxed);
    let id = NotificationId::composite::<ReplacedEditsToast>(("offer", offer));
    let name = file_name(buffer.read(cx), cx);
    let toast = Toast::new(id, format!("Another program removed your edits to {name}")).on_click(
        "Restore my edits",
        move |window, cx| {
            restore(&weak_buffer, &replaced, &weak_workspace, window, cx);
        },
    );
    workspace.update(cx, |workspace, cx| workspace.show_toast(toast, cx));
}

fn file_name(buffer: &Buffer, cx: &App) -> String {
    buffer
        .file()
        .map_or_else(String::new, |file| file.file_name(cx).to_string())
}

fn restore(
    weak_buffer: &WeakEntity<Buffer>,
    replaced: &Arc<language::ReplacedEdits>,
    workspace: &WeakEntity<Workspace>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(buffer) = weak_buffer.upgrade() else {
        return;
    };
    match replaced.restored_into(&buffer.read(cx).text()) {
        Ok(restored) => apply(&buffer, restored, cx),
        Err(version) => open_version(&buffer, version, replaced.clone(), workspace, window, cx),
    }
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
    buffer: &Entity<Buffer>,
    version: String,
    replaced: Arc<language::ReplacedEdits>,
    workspace: &WeakEntity<Workspace>,
    window: &mut Window,
    cx: &mut App,
) {
    let name = file_name(buffer.read(cx), cx);
    let language = buffer.read(cx).language().cloned();
    let weak_buffer = buffer.downgrade();
    let Some(workspace) = workspace.upgrade() else {
        return;
    };
    workspace.update(cx, |workspace, cx| {
        let project = workspace.project().clone();
        let draft = project.update(cx, |project, cx| project.create_buffer(language, true, cx));
        cx.spawn_in(window, async move |workspace, cx| {
            let draft = draft.await;
            workspace.update_in(cx, |workspace, window, cx| {
                show_draft(
                    workspace,
                    draft,
                    version,
                    weak_buffer,
                    replaced,
                    name,
                    window,
                    cx,
                );
            })
        })
        .detach_and_log_err(cx);
    });
}

struct OverlapToast;

/// Shows the user's version in `draft`. Without one, the offer is made again, so that nothing
/// is lost.
pub(crate) fn show_draft(
    workspace: &mut Workspace,
    draft: anyhow::Result<Entity<Buffer>>,
    version: String,
    weak_buffer: WeakEntity<Buffer>,
    replaced: Arc<language::ReplacedEdits>,
    name: String,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let draft = match draft {
        Ok(draft) => draft,
        Err(error) => {
            workspace.show_error(error, cx);
            let workspace = cx.weak_entity();
            cx.defer(move |cx| show_offer(weak_buffer, workspace, replaced, cx));
            return;
        }
    };
    draft.update(cx, |draft, cx| {
        draft.set_line_ending(replaced.line_ending(), cx);
        draft.edit([(0..0, version)], None, cx);
    });
    let project = workspace.project().clone();
    let editor = cx.new(|cx| Editor::for_buffer(draft, Some(project), window, cx));
    workspace.add_item_to_active_pane(Box::new(editor), None, true, window, cx);
    let toast = Toast::new(
        NotificationId::unique::<OverlapToast>(),
        format!(
            "Your edits overlap newer changes in {name}, so the file was not changed. Your \
             version is in a new tab. Copy what you need from it."
        ),
    );
    workspace.show_toast(toast, cx);
}
