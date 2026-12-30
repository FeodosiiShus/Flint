use std::{
    any::{Any, TypeId},
    cell::{Cell, RefCell},
};

use editor::{
    Addon, Editor, EditorEvent, MultiBufferOffset, MultiBufferSnapshot, ToOffset as _,
    display_map::FoldPlaceholder,
};
use gpui::{App, Entity};

use super::{ImageMarkerPlaceholder, PastedImage, image_marker};

pub(crate) fn is_image_placeholder(placeholder: &FoldPlaceholder) -> bool {
    placeholder.type_tag == Some(TypeId::of::<ImageMarkerPlaceholder>())
}

struct LastText {
    text: RefCell<String>,
    numbers: RefCell<Vec<usize>>,
    begun: Cell<bool>,
    selection_restores: Cell<bool>,
    restored_last: Cell<bool>,
    marked: Cell<bool>,
    snapshot: RefCell<Option<MultiBufferSnapshot>>,
}

impl Addon for LastText {
    fn to_any(&self) -> &dyn Any {
        self
    }
}

pub(crate) fn numbers_of(editor: &Entity<Editor>, cx: &App) -> Option<Vec<usize>> {
    editor
        .read(cx)
        .addon::<LastText>()
        .map(|addon| addon.numbers.borrow().clone())
}

pub(crate) fn note_begun(editor: &Entity<Editor>, event: &EditorEvent, cx: &mut App) {
    let EditorEvent::TransactionBegun { transaction_id } = event else {
        return;
    };
    let transaction_id = *transaction_id;
    {
        if let Some(addon) = editor.read(cx).addon::<LastText>() {
            addon.begun.set(true);
            addon.selection_restores.set(false);
        }
    }
    let Some(numbers) = numbers_of(editor, cx) else {
        return;
    };
    if numbers.is_empty() {
        return;
    }
    let (stored_snapshot, last_text) = match editor.read(cx).addon::<LastText>() {
        Some(addon) => (addon.snapshot.borrow().clone(), addon.text.borrow().clone()),
        None => (None, String::new()),
    };
    let restores = editor.update(cx, |editor, cx| {
        let marked = editor
            .text_highlights(editor::display_map::HighlightKey::InputComposition, cx)
            .is_some();
        let mut before = None;
        editor.modify_transaction_selection_history(transaction_id, |selections| {
            before = Some(selections.undo.clone());
        });
        let Some(selections) = before else {
            return (false, marked);
        };
        let has_stored = stored_snapshot.is_some();
        let buffer_snapshot = stored_snapshot
            .unwrap_or_else(|| editor.display_snapshot(cx).buffer_snapshot().clone());
        let text = if has_stored {
            last_text
        } else {
            editor.text(cx)
        };
        (
            selections.iter().any(|selection| {
                let start = selection.start.to_offset(&buffer_snapshot).0;
                let end = selection.end.to_offset(&buffer_snapshot).0;
                let Some(selected) = text.get(start..end) else {
                    return false;
                };
                numbers
                    .iter()
                    .any(|number| selected.contains(&image_marker(*number)))
                    && {
                        let mut cleaned = selected.to_owned();
                        for number in &numbers {
                            cleaned = cleaned.replace(&image_marker(*number), "");
                        }
                        cleaned.chars().any(|character| !character.is_whitespace())
                    }
            }),
            marked,
        )
    });
    if let Some(addon) = editor.read(cx).addon::<LastText>() {
        addon.selection_restores.set(restores.0);
        if restores.1 {
            addon.marked.set(true);
        }
    }
}

pub(crate) fn restore_missing_markers(
    editor: &Entity<Editor>,
    images: &[PastedImage],
    cx: &mut App,
) {
    let current = editor.update(cx, |editor, cx| editor.text(cx));
    let user_edit = take_begun(editor, cx);
    let selection_restores = take_selection_restores(editor, cx);
    let last = tracked_text(editor, cx, &current, images);
    if last == current {
        set_tracked(editor, cx, &current, images);
        return;
    }
    let (missing, only_markers) = missing_markers(&last, &current, images);
    set_tracked(editor, cx, &current, images);
    let restored_last = take_restored_last(editor, cx);
    let marked_before = marked_of(editor, cx);
    let marked_now = marked_now(editor, cx);
    let should_restore = !images.is_empty()
        && user_edit
        && !missing.is_empty()
        && (!only_markers || selection_restores || (restored_last && marked_before));
    if should_restore {
        let restored: String = missing.concat();
        editor.update(cx, |editor, cx| {
            editor.edit(
                vec![(
                    MultiBufferOffset(0)..MultiBufferOffset(0),
                    restored.as_str(),
                )],
                cx,
            );
        });
        let after = editor.update(cx, |editor, cx| editor.text(cx));
        set_tracked(editor, cx, &after, images);
        if marked_now {
            set_restored_last(editor, cx);
        }
        super::fold_image_markers(editor, images, cx);
    }
    set_marked(editor, cx, marked_now);
}

fn marked_of(editor: &Entity<Editor>, cx: &mut App) -> bool {
    editor
        .read(cx)
        .addon::<LastText>()
        .is_some_and(|addon| addon.marked.get())
}

fn marked_now(editor: &Entity<Editor>, cx: &mut App) -> bool {
    editor.update(cx, |editor, cx| {
        editor
            .text_highlights(editor::display_map::HighlightKey::InputComposition, cx)
            .is_some()
    })
}

fn set_marked(editor: &Entity<Editor>, cx: &mut App, marked: bool) {
    if let Some(addon) = editor.read(cx).addon::<LastText>() {
        addon.marked.set(marked);
    }
}

fn take_restored_last(editor: &Entity<Editor>, cx: &mut App) -> bool {
    editor
        .read(cx)
        .addon::<LastText>()
        .is_some_and(|addon| addon.restored_last.take())
}

fn set_restored_last(editor: &Entity<Editor>, cx: &mut App) {
    if let Some(addon) = editor.read(cx).addon::<LastText>() {
        addon.restored_last.set(true);
    }
}

fn take_begun(editor: &Entity<Editor>, cx: &mut App) -> bool {
    editor
        .read(cx)
        .addon::<LastText>()
        .is_some_and(|addon| addon.begun.take())
}

fn take_selection_restores(editor: &Entity<Editor>, cx: &mut App) -> bool {
    editor
        .read(cx)
        .addon::<LastText>()
        .is_some_and(|addon| addon.selection_restores.take())
}

fn tracked_text(
    editor: &Entity<Editor>,
    cx: &mut App,
    current: &str,
    images: &[PastedImage],
) -> String {
    if let Some(addon) = editor.read(cx).addon::<LastText>() {
        *addon.numbers.borrow_mut() = images.iter().map(|image| image.number).collect();
        return addon.text.borrow().clone();
    }
    editor.update(cx, |editor, cx| {
        let snapshot = Some(editor.display_snapshot(cx).buffer_snapshot().clone());
        editor.register_addon(LastText {
            text: RefCell::new(current.to_owned()),
            numbers: RefCell::new(images.iter().map(|image| image.number).collect()),
            begun: Cell::new(false),
            selection_restores: Cell::new(false),
            restored_last: Cell::new(false),
            marked: Cell::new(false),
            snapshot: RefCell::new(snapshot),
        });
    });
    current.to_owned()
}

fn set_tracked(editor: &Entity<Editor>, cx: &mut App, text: &str, images: &[PastedImage]) {
    let snapshot = editor.update(cx, |editor, cx| {
        Some(editor.display_snapshot(cx).buffer_snapshot().clone())
    });
    if let Some(addon) = editor.read(cx).addon::<LastText>() {
        *addon.text.borrow_mut() = text.to_owned();
        *addon.numbers.borrow_mut() = images.iter().map(|image| image.number).collect();
        *addon.snapshot.borrow_mut() = snapshot;
    }
}

fn missing_markers(last: &str, current: &str, images: &[PastedImage]) -> (Vec<String>, bool) {
    let mut missing: Vec<(usize, usize, String)> = Vec::new();
    for image in images {
        let marker = image_marker(image.number);
        let kept = occurrences(current, &marker).len();
        for (start, end) in occurrences(last, &marker).into_iter().skip(kept) {
            missing.push((start, end, last[start..end].to_owned()));
        }
    }
    missing.sort_by_key(|(start, _, _)| *start);
    let mut without_missing = String::with_capacity(last.len());
    let mut cursor = 0;
    for (start, end, _) in &missing {
        without_missing.push_str(&last[cursor..*start]);
        cursor = *end;
    }
    without_missing.push_str(&last[cursor..]);
    let (prefix, suffix) = common_affixes(&without_missing, current);
    let removed_other = &without_missing[prefix..without_missing.len() - suffix];
    let only_markers = removed_other.chars().all(char::is_whitespace);
    (
        missing.into_iter().map(|(_, _, text)| text).collect(),
        only_markers,
    )
}

fn occurrences(text: &str, marker: &str) -> Vec<(usize, usize)> {
    text.match_indices(marker)
        .map(|(start, found)| {
            let end = start + found.len();
            let end = end + usize::from(text[end..].starts_with(' '));
            (start, end)
        })
        .collect()
}

fn common_affixes(first: &str, second: &str) -> (usize, usize) {
    let mut prefix = 0;
    for (left, right) in first.chars().zip(second.chars()) {
        if left != right {
            break;
        }
        prefix += left.len_utf8();
    }
    let mut suffix = 0;
    let limit = first.len().min(second.len());
    for (left, right) in first.chars().rev().zip(second.chars().rev()) {
        if left != right || prefix + suffix + left.len_utf8() > limit {
            break;
        }
        suffix += left.len_utf8();
    }
    (prefix, suffix)
}
