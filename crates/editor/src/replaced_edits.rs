//! Offers back what the user typed when another program's write of the file took it away.

use gpui::{App, Context, Entity, WeakEntity};
use language::Buffer;
use multi_buffer::MultiBuffer;
use workspace::{Toast, Workspace, notifications::NotificationId};

use crate::Editor;

struct ReplacedEditsToast;
struct RestoreConflictToast;

pub(crate) fn init(cx: &mut App) {
    cx.observe_new(|editor: &mut Editor, window, cx| {
        let Some(window) = window else {
            return;
        };
        let multibuffer = editor.buffer().clone();
        cx.subscribe_in(&multibuffer, window, |editor, multibuffer, event, _, cx| {
            if matches!(event, multi_buffer::Event::Reloaded) {
                offer(editor, multibuffer, cx);
            }
        })
        .detach();
    })
    .detach();
}

fn offer(editor: &Editor, multibuffer: &Entity<MultiBuffer>, cx: &mut Context<Editor>) {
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
        if committed.is_some_and(|committed| replaced.are_kept_by(&committed)) {
            continue;
        }
        let name = buffer
            .read(cx)
            .file()
            .map_or_else(String::new, |file| file.file_name(cx).to_string());
        let id = NotificationId::composite::<ReplacedEditsToast>((
            "buffer",
            buffer.entity_id().as_u64(),
        ));
        let weak_buffer = buffer.downgrade();
        let weak_workspace = workspace.downgrade();
        let toast = Toast::new(id, format!("Another program removed your edits to {name}"))
            .on_click("Restore my edits", move |_, cx| {
                let Some(buffer) = weak_buffer.upgrade() else {
                    return;
                };
                restore(&buffer, &replaced, weak_workspace.clone(), cx);
            });
        workspace.update(cx, |workspace, cx| workspace.show_toast(toast, cx));
    }
}

fn restore(
    buffer: &Entity<Buffer>,
    replaced: &language::ReplacedEdits,
    workspace: WeakEntity<Workspace>,
    cx: &mut App,
) {
    let (restored, is_conflicted) = match replaced.restored_into(&buffer.read(cx).text()) {
        Ok(restored) => (restored, false),
        Err(conflicted) => (conflicted, true),
    };
    let diff = buffer.update(cx, |buffer, cx| buffer.diff(restored, cx));
    let buffer = buffer.downgrade();
    cx.spawn(async move |cx| {
        let diff = diff.await;
        buffer
            .update(cx, |buffer, cx| {
                buffer.finalize_last_transaction();
                buffer.apply_diff(diff, cx);
                buffer.finalize_last_transaction();
                if is_conflicted {
                    // Autosave leaves a conflicting buffer alone, so that no agent or build
                    // reads the markers from the disk.
                    buffer.conflict_found(cx);
                    report_conflict(buffer, &workspace, cx);
                }
            })
            .ok();
    })
    .detach();
}

fn report_conflict(buffer: &Buffer, workspace: &WeakEntity<Workspace>, cx: &mut Context<Buffer>) {
    let name = buffer
        .file()
        .map_or_else(String::new, |file| file.file_name(cx).to_string());
    let toast = Toast::new(
        NotificationId::unique::<RestoreConflictToast>(),
        format!("Restored with conflicts — resolve them in {name}"),
    );
    workspace
        .update(cx, |workspace, cx| workspace.show_toast(toast, cx))
        .ok();
}
