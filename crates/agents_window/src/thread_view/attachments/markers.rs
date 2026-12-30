use std::any::{Any, TypeId};

use editor::{Addon, Editor, EditorEvent, MultiBufferOffset, display_map::FoldPlaceholder};
use gpui::{App, AppContext as _, Context, Entity, Subscription, WeakEntity, Window};
use util::ResultExt as _;

use super::{ImageMarkerPlaceholder, PastedImage, image_marker, without_marker_numbers};

pub(crate) fn is_image_placeholder(placeholder: &FoldPlaceholder) -> bool {
    placeholder.type_tag == Some(TypeId::of::<ImageMarkerPlaceholder>())
}

struct MarkerGuard {
    numbers: Vec<usize>,
    text: String,
    selections: Vec<(usize, usize)>,
    dirty: bool,
    saw_user_edit: bool,
    _subscription: Subscription,
    _action_subscriptions: Vec<Subscription>,
}

struct MarkerGuardAddon(Entity<MarkerGuard>);

impl Addon for MarkerGuardAddon {
    fn to_any(&self) -> &dyn Any {
        self
    }
}

pub(crate) fn attach(
    editor: &Entity<Editor>,
    images: &[PastedImage],
    window: &mut Window,
    cx: &mut App,
) {
    let numbers = images.iter().map(|image| image.number).collect::<Vec<_>>();
    let existing = editor
        .read(cx)
        .addon::<MarkerGuardAddon>()
        .map(|addon| addon.0.clone());
    if let Some(guard) = existing {
        guard.update(cx, |guard, cx| {
            guard.numbers = numbers;
            guard.resync(editor, cx);
        });
        return;
    }
    let (text, selections) = editor.update(cx, |editor, cx| {
        let snapshot = editor.display_snapshot(cx);
        let selections = editor
            .selections
            .all::<MultiBufferOffset>(&snapshot)
            .iter()
            .map(|selection| (selection.start.0, selection.end.0))
            .collect::<Vec<_>>();
        (editor.text(cx), selections)
    });
    let guard = cx.new(|cx| {
        let weak_guard = cx.entity().downgrade();
        MarkerGuard {
            numbers,
            text,
            selections,
            dirty: false,
            saw_user_edit: false,
            _action_subscriptions: Vec::new(),
            _subscription: cx.subscribe_in(
                editor,
                window,
                move |this: &mut MarkerGuard, editor, event, window, cx| match event {
                    EditorEvent::BufferEdited => this.dirty = true,
                    EditorEvent::InputHandled { .. } => this.saw_user_edit = true,
                    EditorEvent::SelectionsChanged { .. } => this.record_selections(editor, cx),
                    EditorEvent::Edited { transaction_id } => {
                        if let Some((editor, at, restored, handled)) = this.plan_restore(editor, cx)
                        {
                            let transaction_id = transaction_id.clone();
                            let weak_guard = weak_guard.clone();
                            window.defer(cx, move |_, cx| {
                                let now = weak_guard
                                    .update(cx, |guard, _| std::mem::take(&mut guard.saw_user_edit))
                                    .unwrap_or(false);
                                if handled || now {
                                    editor.update(cx, |editor, cx| {
                                        editor.edit(
                                            vec![(
                                                MultiBufferOffset(at)..MultiBufferOffset(at),
                                                restored.as_str(),
                                            )],
                                            cx,
                                        );
                                        editor.group_until_transaction(transaction_id, cx);
                                    });
                                }
                            });
                        }
                    }
                    _ => {}
                },
            ),
        }
    });
    editor.update(cx, |editor, _| {
        editor.register_addon(MarkerGuardAddon(guard.clone()));
    });
    let weak_guard = guard.downgrade();
    let mut subscriptions = Vec::new();
    clean_clipboard_on::<editor::actions::Copy>(&editor, &weak_guard, cx, &mut subscriptions);
    clean_clipboard_on::<editor::actions::Cut>(&editor, &weak_guard, cx, &mut subscriptions);
    flag_action::<editor::actions::Backspace>(&editor, &weak_guard, cx, &mut subscriptions);
    flag_action::<editor::actions::Delete>(&editor, &weak_guard, cx, &mut subscriptions);
    flag_action::<editor::actions::Cut>(&editor, &weak_guard, cx, &mut subscriptions);
    flag_action::<editor::actions::Paste>(&editor, &weak_guard, cx, &mut subscriptions);
    flag_action::<editor::actions::DeleteLine>(&editor, &weak_guard, cx, &mut subscriptions);
    flag_action::<editor::actions::DeleteToBeginningOfLine>(
        &editor,
        &weak_guard,
        cx,
        &mut subscriptions,
    );
    flag_action::<editor::actions::DeleteToEndOfLine>(&editor, &weak_guard, cx, &mut subscriptions);
    flag_action::<editor::actions::DeleteToPreviousWordStart>(
        &editor,
        &weak_guard,
        cx,
        &mut subscriptions,
    );
    flag_action::<editor::actions::DeleteToNextWordEnd>(
        &editor,
        &weak_guard,
        cx,
        &mut subscriptions,
    );
    flag_action::<editor::actions::DeleteToPreviousSubwordStart>(
        &editor,
        &weak_guard,
        cx,
        &mut subscriptions,
    );
    flag_action::<editor::actions::DeleteToNextSubwordEnd>(
        &editor,
        &weak_guard,
        cx,
        &mut subscriptions,
    );
    flag_action::<editor::actions::KillRingCut>(&editor, &weak_guard, cx, &mut subscriptions);
    flag_action::<editor::actions::Undo>(&editor, &weak_guard, cx, &mut subscriptions);
    flag_action::<editor::actions::Redo>(&editor, &weak_guard, cx, &mut subscriptions);
    flag_action::<editor::actions::Newline>(&editor, &weak_guard, cx, &mut subscriptions);
    flag_action::<editor::actions::NewlineBelow>(&editor, &weak_guard, cx, &mut subscriptions);
    flag_action::<editor::actions::NewlineAbove>(&editor, &weak_guard, cx, &mut subscriptions);
    guard.update(cx, |guard, _| {
        guard._action_subscriptions.append(&mut subscriptions);
    });
}

fn clean_clipboard_on<A: gpui::Action>(
    editor: &Entity<Editor>,
    guard: &WeakEntity<MarkerGuard>,
    cx: &mut App,
    subscriptions: &mut Vec<Subscription>,
) {
    let guard = guard.clone();
    subscriptions.push(editor.update(cx, |editor, _| {
        editor.register_action(move |_: &A, _window, cx| {
            guard
                .update(cx, |guard, cx| guard.clean_clipboard(cx))
                .log_err();
        })
    }));
}

fn flag_action<A: gpui::Action>(
    editor: &Entity<Editor>,
    guard: &WeakEntity<MarkerGuard>,
    cx: &mut App,
    subscriptions: &mut Vec<Subscription>,
) {
    let guard = guard.clone();
    subscriptions.push(editor.update(cx, |editor, _| {
        editor.register_action(move |_: &A, _window, cx| {
            guard
                .update(cx, |guard, _| guard.saw_user_edit = true)
                .log_err();
        })
    }));
}

impl MarkerGuard {
    fn clean_clipboard(&self, cx: &mut App) {
        if self.numbers.is_empty() {
            return;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let cleaned = without_marker_numbers(&text, self.numbers.iter().copied());
        if cleaned != text {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(cleaned));
        }
    }

    fn resync(&mut self, editor: &Entity<Editor>, cx: &mut Context<Self>) {
        let (text, selections) = editor.update(cx, |editor, cx| {
            let snapshot = editor.display_snapshot(cx);
            let selections = editor
                .selections
                .all::<MultiBufferOffset>(&snapshot)
                .iter()
                .map(|selection| (selection.start.0, selection.end.0))
                .collect::<Vec<_>>();
            (editor.text(cx), selections)
        });
        self.text = text;
        self.selections = selections;
        self.dirty = false;
    }

    fn record_selections(&mut self, editor: &Entity<Editor>, cx: &mut Context<Self>) {
        self.selections = editor.update(cx, |editor, cx| {
            let snapshot = editor.display_snapshot(cx);
            editor
                .selections
                .all::<MultiBufferOffset>(&snapshot)
                .iter()
                .map(|selection| (selection.start.0, selection.end.0))
                .collect::<Vec<_>>()
        });
    }

    fn plan_restore(
        &mut self,
        editor: &Entity<Editor>,
        cx: &mut Context<Self>,
    ) -> Option<(Entity<Editor>, usize, String, bool)> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        let handled = std::mem::take(&mut self.saw_user_edit);
        let current = editor.update(cx, |editor, cx| editor.text(cx));
        let plan = self.restore_plan(&current);
        self.text = current;
        plan.map(|(at, restored)| (editor.clone(), at, restored, handled))
    }

    fn restore_plan(&self, current: &str) -> Option<(usize, String)> {
        let (prefix, suffix) = common_affixes(&self.text, current);
        let deleted_end = self.text.len() - suffix;
        let inserted_len = current.len() - suffix - prefix;
        let caret_inside = self
            .selections
            .iter()
            .any(|(start, end)| start == end && *start >= prefix && *start <= deleted_end);
        let mut restored = String::new();
        for number in &self.numbers {
            let marker = image_marker(*number);
            let kept = occurrences(current, &marker).len();
            for (start, end) in occurrences(&self.text, &marker).into_iter().skip(kept) {
                let sole = prefix == start && deleted_end == end && inserted_len == 0;
                if sole && caret_inside {
                    continue;
                }
                let covered = self
                    .selections
                    .iter()
                    .any(|(sel_start, sel_end)| *sel_start < end && start < *sel_end);
                if covered || (inserted_len == 0 && caret_inside) {
                    restored.push_str(&self.text[start..end]);
                }
            }
        }
        (!restored.is_empty()).then_some((prefix + inserted_len, restored))
    }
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
