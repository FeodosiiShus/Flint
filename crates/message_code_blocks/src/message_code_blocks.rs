//! Writing a fenced code block in a prompt field: what Shift+Enter, Down and Paste do there, and
//! the languages offered after its opening fence. Enter always sends.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]

mod colors;
mod fences;
mod languages;

use std::{cell::Cell, ops::Range};

use editor::{Addon, Editor, EditorEvent, MultiBufferOffset};
use gpui::{App, AppContext as _, Context, Entity, KeyContext, Subscription, Window};
use util::ResultExt as _;

use colors::Colors;
use fences::{Change, Place};
pub use languages::{FenceLanguage, matching as matching_languages, remember as remember_language};

gpui::actions!(
    agents_window,
    [
        /// Goes below a code block from its last line.
        LeaveCodeBlock,
    ]
);

struct CodeBlocks {
    /// Down leaves the block here.
    leaves_down: Cell<bool>,
    in_code: Cell<bool>,
    colors: Colors,
    _subscription: Subscription,
}

struct CodeBlocksAddon(Entity<CodeBlocks>);

impl Addon for CodeBlocksAddon {
    fn extend_key_context(&self, key_context: &mut KeyContext, cx: &App) {
        let blocks = self.0.read(cx);
        if blocks.leaves_down.get() {
            key_context.add("code_exit_down");
        }
        if blocks.in_code.get() {
            key_context.add("in_code");
        }
    }

    fn to_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// Makes `editor` a field code blocks are written in.
pub fn attach(editor: &Entity<Editor>, window: &mut Window, cx: &mut App) {
    if editor.read(cx).addon::<CodeBlocksAddon>().is_some() {
        return;
    }
    let blocks = cx.new(|cx| CodeBlocks {
        leaves_down: Cell::default(),
        in_code: Cell::default(),
        colors: Colors::default(),
        _subscription: cx.subscribe(editor, |this: &mut CodeBlocks, editor, event, cx| {
            if matches!(
                event,
                EditorEvent::BufferEdited | EditorEvent::SelectionsChanged { .. }
            ) {
                this.look(&editor, cx);
            }
            if matches!(event, EditorEvent::BufferEdited) {
                this.paint(&editor, cx);
            }
            // Only for typing: an undo must not take the fence away again.
            if let EditorEvent::InputHandled { text, .. } = event
                && text.ends_with(['`', '~'])
            {
                editor.update(cx, type_over_closing_fence);
            }
        }),
    });
    blocks.update(cx, |blocks, cx: &mut Context<CodeBlocks>| {
        blocks.look(editor, cx);
        blocks.paint(editor, cx);
    });
    let weak = editor.downgrade();
    editor.update(cx, |editor, _| {
        editor.register_addon(CodeBlocksAddon(blocks));
        editor
            .register_action(move |_: &LeaveCodeBlock, window, cx| {
                weak.update(cx, |editor, cx| leave_downwards(editor, window, cx))
                    .log_err();
            })
            .detach();
    });
    window.refresh();
}

impl CodeBlocks {
    fn look(&mut self, editor: &Entity<Editor>, cx: &mut Context<Self>) {
        let (text, selection) = editor.update(cx, |editor, cx| text_and_selection(editor, cx));
        let leaves =
            selection.is_empty() && fences::leave_downwards(&text, selection.end).is_some();
        self.leaves_down.set(leaves);
        self.in_code.set(at_cursor(&text, selection.end).is_some());
    }

    fn paint(&mut self, editor: &Entity<Editor>, cx: &mut Context<Self>) {
        let text = editor.read(cx).text(cx);
        self.colors
            .paint(text, editor.downgrade(), |blocks| &mut blocks.colors, cx);
    }
}

/// The words of the code in `editor` that are coloured.
pub fn colored(editor: &Entity<Editor>, cx: &App) -> Vec<String> {
    editor
        .read(cx)
        .addon::<CodeBlocksAddon>()
        .map(|addon| colors::colored(editor.read(cx), &addon.0.read(cx).colors, cx))
        .unwrap_or_default()
}

/// Where the code of the blocks of `text` is.
pub fn code_ranges(text: &str) -> Vec<Range<usize>> {
    fences::blocks(text)
        .into_iter()
        .map(|(_, code)| code)
        .collect()
}

/// Whether the cursor is in a block's code or on its opening fence, and the language being
/// written there when the cursor is at the end of that fence.
pub fn at_cursor(text: &str, cursor: usize) -> Option<Option<(Range<usize>, &str)>> {
    match fences::place(text, cursor) {
        Place::Outside | Place::ClosingFence => None,
        Place::Code => Some(None),
        Place::OpeningFence(language) => Some(language),
    }
}

pub fn cursor_in_code(editor: &Entity<Editor>, cx: &mut App) -> bool {
    let (text, selection) = editor.update(cx, |editor, cx| text_and_selection(editor, cx));
    at_cursor(&text, selection.end).is_some()
}

fn text_and_selection(editor: &mut Editor, cx: &mut Context<Editor>) -> (String, Range<usize>) {
    let snapshot = editor.display_snapshot(cx);
    let selection = editor.selections.newest::<MultiBufferOffset>(&snapshot);
    (editor.text(cx), selection.start.0..selection.end.0)
}

/// Applies `change` as one step of its own in the undo history.
fn apply(editor: &mut Editor, change: Change, window: &mut Window, cx: &mut Context<Editor>) {
    finish_undo_step(editor, cx);
    editor.transact(window, cx, |editor, window, cx| {
        edit(editor, change, window, cx)
    });
    finish_undo_step(editor, cx);
}

fn edit(editor: &mut Editor, change: Change, window: &mut Window, cx: &mut Context<Editor>) {
    editor.transact(window, cx, |editor, window, cx| {
        let edits = change.edits.into_iter().map(|(range, text)| {
            (
                MultiBufferOffset(range.start)..MultiBufferOffset(range.end),
                text,
            )
        });
        editor.edit(edits, cx);
        let cursor = MultiBufferOffset(change.cursor);
        editor.change_selections(Default::default(), window, cx, |selections| {
            selections.select_ranges([cursor..cursor])
        });
    });
}

fn finish_undo_step(editor: &mut Editor, cx: &mut Context<Editor>) {
    editor
        .buffer()
        .update(cx, |buffer, cx| buffer.finalize_last_transaction(cx));
}

fn type_over_closing_fence(editor: &mut Editor, cx: &mut Context<Editor>) {
    let (text, selection) = text_and_selection(editor, cx);
    if let Some(range) = fences::typed_over(&text, selection.end) {
        let range = MultiBufferOffset(range.start)..MultiBufferOffset(range.end);
        editor.edit([(range, String::new())], cx);
    }
}

/// A new line, which after an opening fence opens its block.
pub fn new_line(editor: &mut Editor, window: &mut Window, cx: &mut Context<Editor>) {
    let (text, selection) = text_and_selection(editor, cx);
    match fences::open_at(&text, selection).filter(|_| editor.selections.count() == 1) {
        Some(change) => apply(editor, change, window, cx),
        None => {
            editor.newline(&editor::actions::Newline, window, cx);
            editor.clear_indent_after_closing_fence(window, cx);
        }
    }
}

fn leave_downwards(editor: &mut Editor, window: &mut Window, cx: &mut Context<Editor>) {
    let (text, selection) = text_and_selection(editor, cx);
    // A wrapped last line is walked through first.
    let snapshot = editor.display_snapshot(cx);
    let cursor = editor.selections.newest_display(&snapshot).head();
    let mut below = cursor;
    *below.row_mut() += 1;
    let wraps = below.row() <= snapshot.max_point().row()
        && snapshot
            .display_point_to_point(below, language::Bias::Left)
            .row
            == snapshot
                .display_point_to_point(cursor, language::Bias::Left)
                .row;
    if wraps {
        editor.move_down(&zed_actions::editor::MoveDown, window, cx);
    } else if let Some(change) = fences::leave_downwards(&text, selection.end) {
        apply(editor, change, window, cx);
    }
}

/// Pastes text into the block at the cursor as it is; false when the cursor is in no block or
/// the clipboard holds no text.
pub fn paste(editor: &Entity<Editor>, window: &mut Window, cx: &mut App) -> bool {
    let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) else {
        return false;
    };
    editor.update(cx, |editor, cx| {
        let (text, selection) = text_and_selection(editor, cx);
        let replaced = text.get(selection.clone()).unwrap_or_default();
        let replaced_lines = replaced.matches('\n').count();
        let Some(fences) = fences::paste(&text, selection, &pasted) else {
            return false;
        };
        finish_undo_step(editor, cx);
        editor.transact(window, cx, |editor, window, cx| {
            editor.insert(&pasted, window, cx);
            let (text, selection) = text_and_selection(editor, cx);
            let added = pasted.matches('\n').count().saturating_sub(replaced_lines);
            if let Some(change) = fences.lengthen(&text, added, selection.end) {
                edit(editor, change, window, cx);
            }
        });
        finish_undo_step(editor, cx);
        true
    })
}
