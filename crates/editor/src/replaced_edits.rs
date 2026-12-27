//! Offers back what the user typed when another program's write of the file took it away.

use gpui::{App, Context, Entity};
use language::Buffer;
use multi_buffer::MultiBuffer;
use workspace::{Toast, notifications::NotificationId};

use crate::Editor;

struct ReplacedEditsToast;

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
        let toast = Toast::new(id, format!("Another program removed your edits to {name}"))
            .on_click("Restore my edits", move |_, cx| {
                let Some(buffer) = weak_buffer.upgrade() else {
                    return;
                };
                restore(&buffer, &replaced, cx);
            });
        workspace.update(cx, |workspace, cx| workspace.show_toast(toast, cx));
    }
}

fn restore(buffer: &Entity<Buffer>, replaced: &language::ReplacedEdits, cx: &mut App) {
    let restored = replaced.restored_into(&buffer.read(cx).text());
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
