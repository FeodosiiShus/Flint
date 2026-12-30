//! Writing a fenced code block in a prompt field: what Enter, Down and Paste do there, and the
//! languages offered after its opening fence.

mod colors;
mod fences;
mod languages;

use std::{cell::Cell, ops::Range};

use editor::{Addon, Editor, EditorEvent, MultiBufferOffset};
use gpui::{App, AppContext as _, Context, Entity, KeyContext, Subscription, Window};
use util::ResultExt as _;

use colors::Colors;
use fences::{Change, Place};
pub(crate) use languages::{
    FenceLanguage, matching as matching_languages, remember as remember_language,
};

gpui::actions!(
    agents_window,
    [
        /// Enter in a code block: opens the block after its fence, makes a new line, or leaves
        /// the block from its empty last line.
        EnterInCodeBlock,
        /// Goes below a code block from its last line.
        LeaveCodeBlock,
    ]
);

/// What the keys of one field do at its cursor, for its key context.
#[derive(Clone, Copy, Default)]
struct Keys {
    enter: bool,
    down: bool,
    /// An open list takes Enter before the block does.
    list_takes_enter: bool,
}

struct CodeBlocks {
    keys: Cell<Keys>,
    colors: Colors,
    _subscription: Subscription,
}

struct CodeBlocksAddon(Entity<CodeBlocks>);

impl Addon for CodeBlocksAddon {
    fn extend_key_context(&self, key_context: &mut KeyContext, cx: &App) {
        let keys = self.0.read(cx).keys.get();
        if keys.enter && !keys.list_takes_enter {
            key_context.add("code_enter");
        }
        if keys.down {
            key_context.add("code_exit_down");
        }
    }

    fn to_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// Makes `editor` a field code blocks are written in.
pub(super) fn attach(editor: &Entity<Editor>, window: &mut Window, cx: &mut App) {
    if editor.read(cx).addon::<CodeBlocksAddon>().is_some() {
        return;
    }
    let blocks = cx.new(|cx| CodeBlocks {
        keys: Cell::default(),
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
        }),
    });
    blocks.update(cx, |blocks, cx: &mut Context<CodeBlocks>| {
        blocks.look(editor, cx);
        blocks.paint(editor, cx);
    });
    let weak = editor.downgrade();
    editor.update(cx, |editor, _| {
        editor.register_addon(CodeBlocksAddon(blocks));
        let enter = weak.clone();
        editor
            .register_action(move |_: &EnterInCodeBlock, window, cx| {
                enter
                    .update(cx, |editor, cx| press_enter(editor, window, cx))
                    .log_err();
            })
            .detach();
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
        let mut keys = self.keys.get();
        keys.enter = fences::enter(&text, selection.clone()).is_some();
        keys.down = selection.is_empty() && fences::leave_downwards(&text, selection.end).is_some();
        self.keys.set(keys);
    }

    fn paint(&mut self, editor: &Entity<Editor>, cx: &mut Context<Self>) {
        let text = editor.read(cx).text(cx);
        self.colors
            .paint(text, editor.downgrade(), |blocks| &mut blocks.colors, cx);
    }
}

/// The words of the code in `editor` that are coloured.
#[cfg(test)]
pub(crate) fn colored(editor: &Entity<Editor>, cx: &App) -> Vec<String> {
    editor
        .read(cx)
        .addon::<CodeBlocksAddon>()
        .map(|addon| colors::colored(editor.read(cx), &addon.0.read(cx).colors, cx))
        .unwrap_or_default()
}

/// Says whether the open list of `editor` takes Enter.
pub(crate) fn set_list_takes_enter(editor: &Entity<Editor>, takes: bool, cx: &mut App) {
    let Some(blocks) = editor
        .read(cx)
        .addon::<CodeBlocksAddon>()
        .map(|addon| addon.0.clone())
    else {
        return;
    };
    let mut keys = blocks.read(cx).keys.get();
    if keys.list_takes_enter != takes {
        keys.list_takes_enter = takes;
        blocks.read(cx).keys.set(keys);
        editor.update(cx, |_, cx| cx.notify());
    }
}

/// Whether the cursor is in a block's code or on its opening fence, and the language being
/// written there when the cursor is at the end of that fence.
pub(crate) fn at_cursor(text: &str, cursor: usize) -> Option<Option<(Range<usize>, &str)>> {
    match fences::place(text, cursor) {
        Place::Outside | Place::ClosingFence => None,
        Place::Code => Some(None),
        Place::OpeningFence(language) => Some(language),
    }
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

pub(crate) fn press_enter(editor: &mut Editor, window: &mut Window, cx: &mut Context<Editor>) {
    let (text, selection) = text_and_selection(editor, cx);
    match fences::enter(&text, selection) {
        Some(Some(change)) => apply(editor, change, window, cx),
        Some(None) => editor.newline(&editor::actions::Newline, window, cx),
        None => {}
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
pub(crate) fn paste(editor: &Entity<Editor>, window: &mut Window, cx: &mut App) -> bool {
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
