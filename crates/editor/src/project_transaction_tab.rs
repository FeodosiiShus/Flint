use std::ops::Range;

use gpui::{AppContext as _, AsyncWindowContext, Context, Entity, WeakEntity, Window};
use language::{Capability, OffsetRangeExt, Point};
use multi_buffer::{Anchor, MultiBuffer, PathKey};
use project::ProjectTransaction;
use workspace::{Toast, Workspace, notifications::NotificationId};

use crate::{Editor, HighlightKey, multibuffer_context_lines};

struct ChangedPlacesToast;

pub(crate) async fn open_project_transaction(
    editor: &WeakEntity<Editor>,
    workspace: WeakEntity<Workspace>,
    transaction: ProjectTransaction,
    title: String,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    cx.update(|_, cx| {
        let Some(workspace) = workspace.upgrade() else {
            return;
        };
        let project = workspace.read(cx).project().clone();
        let source_buffer = editor
            .upgrade()
            .map(|editor| editor.read(cx).buffer().clone());
        crate::project_transaction_undo::register(
            &transaction,
            &project,
            source_buffer.as_ref(),
            cx,
        );
    })?;
    let mut entries = transaction.0.into_iter().collect::<Vec<_>>();
    cx.update(|_, cx| {
        entries
            .sort_unstable_by_key(|(buffer, _)| buffer.read(cx).file().map(|f| f.path().clone()));
    })?;
    if entries.is_empty() {
        return Ok(());
    }

    if let [(buffer, transaction)] = &*entries {
        let cursor_excerpt = editor.update(cx, |editor, cx| {
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            let head = editor.selections.newest_anchor().head();
            let (buffer_snapshot, excerpt_range) = snapshot.excerpt_containing(head..head)?;
            if buffer_snapshot.remote_id() != buffer.read(cx).remote_id() {
                return None;
            }
            Some(excerpt_range)
        })?;

        if let Some(excerpt_range) = cursor_excerpt {
            let all_edits_within_excerpt = buffer.read_with(cx, |buffer, _| {
                let excerpt_range = excerpt_range.context.to_offset(buffer);
                buffer
                    .edited_ranges_for_transaction::<usize>(transaction)
                    .all(|range| {
                        excerpt_range.start <= range.start && excerpt_range.end >= range.end
                    })
            });

            if all_edits_within_excerpt {
                return Ok(());
            }
        }
    }

    let hidden_buffers = entries
        .iter()
        .map(|(buffer, _)| buffer.clone())
        .collect::<Vec<_>>();
    let notification_id = NotificationId::composite::<ChangedPlacesToast>(title.clone());
    let message = changed_places_message(&title, entries.len());
    let mut ranges_to_highlight = Vec::new();
    let excerpt_buffer = cx.new(|cx| {
        let mut multibuffer = MultiBuffer::new(Capability::ReadWrite).with_title(title);
        for (buffer_handle, transaction) in &entries {
            let edited_ranges = buffer_handle
                .read(cx)
                .edited_ranges_for_transaction::<Point>(transaction)
                .collect::<Vec<_>>();
            multibuffer.set_excerpts_for_path(
                PathKey::for_buffer(buffer_handle, cx),
                buffer_handle.clone(),
                edited_ranges.clone(),
                multibuffer_context_lines(cx),
                cx,
            );
            let snapshot = multibuffer.snapshot(cx);
            let buffer_snapshot = buffer_handle.read(cx).snapshot();
            ranges_to_highlight.extend(edited_ranges.into_iter().filter_map(|range| {
                let text_range = buffer_snapshot.anchor_range_inside(range);
                let start = snapshot.anchor_in_buffer(text_range.start)?;
                let end = snapshot.anchor_in_buffer(text_range.end)?;
                Some(start..end)
            }));
        }
        multibuffer.push_transaction(entries.iter().map(|(b, t)| (b, t)), cx);
        multibuffer
    });

    let toast_workspace = workspace.clone();
    workspace.update_in(cx, move |workspace, _window, cx| {
        workspace.show_toast(
            Toast::new(notification_id, message).on_click("Show Changes", move |window, cx| {
                let Some(workspace) = toast_workspace.upgrade() else {
                    return;
                };
                let excerpt_buffer = excerpt_buffer.clone();
                let ranges_to_highlight = ranges_to_highlight.clone();
                workspace.update(cx, move |workspace, cx| {
                    open_changed_places_tab(
                        workspace,
                        excerpt_buffer,
                        ranges_to_highlight,
                        window,
                        cx,
                    );
                });
            }),
            cx,
        );
    })?;

    crate::project_transaction_save::save_hidden_buffers(hidden_buffers, workspace, cx).await;
    Ok(())
}

fn open_changed_places_tab(
    workspace: &mut Workspace,
    excerpt_buffer: Entity<MultiBuffer>,
    ranges_to_highlight: Vec<Range<Anchor>>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let existing = workspace
        .items_of_type::<Editor>(cx)
        .find(|editor| editor.read(cx).buffer().entity_id() == excerpt_buffer.entity_id());
    if let Some(existing) = existing {
        workspace.activate_item(&existing, true, true, window, cx);
        return;
    }

    let project = workspace.project().clone();
    let editor = cx.new(|cx| Editor::for_multibuffer(excerpt_buffer, Some(project), window, cx));
    workspace.add_item_to_active_pane(Box::new(editor.clone()), None, true, window, cx);
    editor.update(cx, |editor, cx| {
        editor.highlight_background(
            HighlightKey::Editor,
            &ranges_to_highlight,
            |_, theme| theme.colors().editor_highlighted_line_background,
            cx,
        );
    });
}

fn changed_places_message(title: &str, file_count: usize) -> String {
    let files = if file_count == 1 { "file" } else { "files" };
    if title == "Rename" || title.starts_with("Rename:") {
        format!("Renamed in {file_count} {files}")
    } else if title == "LSP Edit" {
        format!("Edited in {file_count} {files}")
    } else {
        format!("{title} in {file_count} {files}")
    }
}
