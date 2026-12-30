use std::{
    any::{Any, TypeId},
    cell::{Cell, RefCell},
};

use editor::{Addon, Editor, MultiBufferOffset, display_map::FoldPlaceholder};
use gpui::{App, Entity};

use super::{ImageMarkerPlaceholder, PastedImage, image_marker};

pub(crate) fn is_image_placeholder(placeholder: &FoldPlaceholder) -> bool {
    placeholder.type_tag == Some(TypeId::of::<ImageMarkerPlaceholder>())
}

struct LastText {
    text: RefCell<String>,
    numbers: RefCell<Vec<usize>>,
    begun: Cell<bool>,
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

pub(crate) fn note_begun(editor: &Entity<Editor>, cx: &mut App) {
    if let Some(addon) = editor.read(cx).addon::<LastText>() {
        addon.begun.set(true);
    }
}

pub(crate) fn restore_missing_markers(
    editor: &Entity<Editor>,
    images: &[PastedImage],
    cx: &mut App,
) {
    if images.is_empty() {
        return;
    }
    let current = editor.update(cx, |editor, cx| editor.text(cx));
    let user_edit = take_begun(editor, cx);
    let last = tracked_text(editor, cx, &current, images);
    if last == current {
        return;
    }
    let (missing, only_markers) = missing_markers(&last, &current, images);
    set_tracked(editor, cx, &current, images);
    if !user_edit || missing.is_empty() || only_markers {
        return;
    }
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
    super::fold_image_markers(editor, images, cx);
}

fn take_begun(editor: &Entity<Editor>, cx: &mut App) -> bool {
    editor
        .read(cx)
        .addon::<LastText>()
        .is_some_and(|addon| addon.begun.take())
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
    editor.update(cx, |editor, _| {
        editor.register_addon(LastText {
            text: RefCell::new(current.to_owned()),
            numbers: RefCell::new(images.iter().map(|image| image.number).collect()),
            begun: Cell::new(false),
        });
    });
    current.to_owned()
}

fn set_tracked(editor: &Entity<Editor>, cx: &mut App, text: &str, images: &[PastedImage]) {
    if let Some(addon) = editor.read(cx).addon::<LastText>() {
        *addon.text.borrow_mut() = text.to_owned();
        *addon.numbers.borrow_mut() = images.iter().map(|image| image.number).collect();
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
