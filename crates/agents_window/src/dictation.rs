//! Voice input in the two prompt fields: the microphone button, its keys and what it shows. The
//! recording and the recognition are `voice_input`'s.

use std::time::{Duration, Instant};

use editor::hover_links::InlayHighlight;
use editor::{
    Bias, Editor, HighlightKey, Inlay, MultiBufferOffset, SelectionEffects, ToOffset as _,
};
use gpui::{
    AnyElement, App, Div, Entity, EntityId, Focusable as _, Global, HighlightStyle, KeyUpEvent,
    Modifiers, ModifiersChangedEvent, PromptLevel, WeakEntity, Window, actions,
};
use multi_buffer::Anchor;
use project::InlayId;
use ui::{
    CloseButton, CloseButtonSize, ContextMenu, ContextMenuEntry, Indicator, RoundButton, Tooltip,
    prelude::*, right_click_menu,
};
use voice_input::{Status, VoiceInput};

use crate::thread_view::composer::{CONTROL_GAP, TEXT_INSET};
use crate::thread_view::named;
use crate::typing::DismissPrediction;
use crate::{SendMessage, StartSession, StopTurn, composer_card};

#[cfg(test)]
mod tests;

actions!(
    agents_window,
    [
        /// Starts or stops voice input in the prompt field. Held down, it records until released.
        ToggleDictation,
    ]
);

/// A shortcut held longer than this ends the recording when it is let go.
const HOLD: Duration = Duration::from_millis(500);
const WATCH: Duration = Duration::from_millis(200);
const LEVEL_WIDTH: Pixels = px(48.);

/// The shortcut that started the recording and is still down.
struct HeldShortcut {
    field: EntityId,
    modifiers: Modifiers,
    since: Instant,
}

#[derive(Default)]
struct Held(Option<HeldShortcut>);

impl Global for Held {}

/// Whether the field that records was drawn since the last look.
#[derive(Default)]
struct Drawn(std::cell::Cell<Option<EntityId>>);

impl Global for Drawn {}

const PROVISIONAL_INLAY_ID: usize = 1_000_000_007;

struct LiveDictation {
    field: EntityId,
    editor: WeakEntity<Editor>,
    anchor: Anchor,
    replace_start: Anchor,
    replace_end: Anchor,
    session: u64,
    shown: String,
}

#[derive(Default)]
struct LiveState {
    dictation: Option<LiveDictation>,
    next_session: u64,
}

impl Global for LiveState {}

fn inlay_id() -> InlayId {
    InlayId::Color(PROVISIONAL_INLAY_ID)
}

fn joined(fixed: &str, provisional: &str) -> String {
    if fixed.is_empty() {
        provisional.to_string()
    } else if provisional.is_empty() {
        fixed.to_string()
    } else {
        format!("{fixed} {provisional}")
    }
}

pub(crate) fn finish_for_send(editor: &Entity<Editor>, window: &mut Window, cx: &mut App) -> bool {
    if !is_dictating(editor.entity_id(), cx) {
        return false;
    }
    finish(&editor.downgrade(), window, cx);
    true
}

pub(crate) fn is_dictating(field: EntityId, cx: &App) -> bool {
    matches!(
        status(field, cx),
        Status::Recording { .. } | Status::Transcribing
    )
}

fn begin_live(editor: &WeakEntity<Editor>, cx: &mut App) {
    let previous = cx
        .try_global::<LiveState>()
        .and_then(|live| live.dictation.as_ref().map(|dictation| dictation.field));
    if let Some(previous) = previous {
        clear_live(previous, cx);
    }
    let Some(entity) = editor.upgrade() else {
        return;
    };
    let (anchor, replace_start, replace_end) = entity.update(cx, |editor, cx| {
        let snapshot = editor.buffer().read(cx).snapshot(cx);
        let display = editor.display_snapshot(cx);
        let selection = editor.selections.newest::<MultiBufferOffset>(&display);
        let after_start = snapshot
            .clip_offset(selection.start + MultiBufferOffset(1), Bias::Right)
            .min(snapshot.len());
        let fold_at_start = display
            .folds_in_range(selection.start..after_start)
            .any(|fold| fold.range.start.to_offset(&snapshot) == selection.start);
        let anchor = if fold_at_start {
            snapshot.anchor_before(selection.start)
        } else {
            snapshot.anchor_after(selection.start)
        };
        let replace_end = if selection.start == selection.end {
            snapshot.anchor_after(selection.end)
        } else {
            snapshot.anchor_before(selection.end)
        };
        (anchor, snapshot.anchor_after(selection.start), replace_end)
    });
    let live = cx.default_global::<LiveState>();
    live.next_session += 1;
    live.dictation = Some(LiveDictation {
        field: editor.entity_id(),
        editor: editor.clone(),
        anchor,
        replace_start,
        replace_end,
        session: live.next_session,
        shown: String::new(),
    });
    crate::typing::silence(&entity, cx);
}

fn session_is_current(cx: &App, session: u64) -> bool {
    cx.try_global::<LiveState>().is_some_and(|state| {
        state
            .dictation
            .as_ref()
            .is_some_and(|dictation| dictation.session == session)
    })
}

fn live_editor(
    field: EntityId,
    cx: &App,
) -> Option<(u64, WeakEntity<Editor>, Anchor, Anchor, Anchor)> {
    let live = cx.try_global::<LiveState>()?;
    let dictation = live.dictation.as_ref().filter(|d| d.field == field)?;
    Some((
        dictation.session,
        dictation.editor.clone(),
        dictation.anchor,
        dictation.replace_start,
        dictation.replace_end,
    ))
}

fn remove_live_inlay(editor: &mut Editor, cx: &mut Context<Editor>) {
    editor.splice_inlays(&[inlay_id()], Vec::new(), cx);
    editor.highlight_inlays(
        HighlightKey::Editor,
        Vec::new(),
        HighlightStyle::default(),
        cx,
    );
}

fn clear_live(field: EntityId, cx: &mut App) {
    let Some((_, weak, _, _, _)) = live_editor(field, cx) else {
        return;
    };
    if let Some(editor) = weak.upgrade() {
        editor.update(cx, |editor, cx| remove_live_inlay(editor, cx));
    }
    let live = cx.default_global::<LiveState>();
    if live
        .dictation
        .as_ref()
        .is_some_and(|dictation| dictation.field == field)
    {
        live.dictation = None;
    }
}

fn spaced(
    editor: &Editor,
    before_at: MultiBufferOffset,
    after_at: MultiBufferOffset,
    text: &str,
    cx: &App,
) -> String {
    let buffer = editor.buffer().read(cx).snapshot(cx);
    let joins = |next: Option<char>| next.is_some_and(char::is_alphanumeric);
    let before = buffer.reversed_chars_at(before_at).next();
    let after = buffer.chars_at(after_at).next();
    let mut spaced = String::new();
    if before.is_some_and(|before| !before.is_whitespace() && !"([{\"'`/@".contains(before)) {
        spaced.push(' ');
    }
    spaced.push_str(text);
    if joins(after) {
        spaced.push(' ');
    }
    spaced
}

fn sync_live(field: EntityId, window: &mut Window, cx: &mut App) {
    let (fixed, provisional) = match status(field, cx) {
        Status::Recording {
            fixed, provisional, ..
        } => (fixed, provisional),
        _ => return,
    };
    let words = joined(&fixed, &provisional);
    let Some((session, weak, anchor, _, _)) = live_editor(field, cx) else {
        return;
    };
    let Some(editor) = weak.upgrade() else {
        return;
    };
    editor.update(cx, |editor, cx| {
        let shown_so_far = cx.try_global::<LiveState>().and_then(|live| {
            live.dictation
                .as_ref()
                .filter(|dictation| dictation.session == session)
                .map(|dictation| dictation.shown.clone())
        });
        let Some(shown_so_far) = shown_so_far else {
            return;
        };
        let at = anchor.to_offset(&editor.buffer().read(cx).snapshot(cx));
        let shown = if words.is_empty() {
            String::new()
        } else {
            spaced(editor, at, at, &words, cx)
        };
        if shown == shown_so_far {
            return;
        }
        if shown.is_empty() {
            remove_live_inlay(editor, cx);
        } else {
            editor.splice_inlays(
                &[inlay_id()],
                vec![Inlay::plain_text(inlay_id(), anchor, shown.clone())],
                cx,
            );
            editor.highlight_inlays(
                HighlightKey::Editor,
                vec![InlayHighlight {
                    inlay: inlay_id(),
                    inlay_position: anchor,
                    range: 0..shown.len(),
                }],
                HighlightStyle {
                    color: Some(cx.theme().colors().text_placeholder),
                    ..HighlightStyle::default()
                },
                cx,
            );
            let display = editor.display_snapshot(cx);
            let selection = editor.selections.newest::<MultiBufferOffset>(&display);
            if selection.start == selection.end && selection.head() == at {
                let start = display.anchor_to_inlay_offset(anchor);
                let row_at = |len: usize| {
                    let inlay_point =
                        display
                            .inlay_snapshot()
                            .to_point(editor::display_map::InlayOffset(
                                start.0 + MultiBufferOffset(len),
                            ));
                    let fold_point = display
                        .fold_snapshot()
                        .to_fold_point(inlay_point, Bias::Right);
                    display.fold_point_to_display_point(fold_point)
                };
                let end_row = row_at(shown.len()).row();
                let previous_end_row = row_at(shown_so_far.len()).row();
                let scroll = editor.scroll_position(cx);
                let visible = editor.visible_line_count().unwrap_or_default();
                if visible > 0.
                    && end_row > previous_end_row
                    && end_row.0 as f64 >= scroll.y + visible
                {
                    editor.set_scroll_position(
                        gpui::Point::new(scroll.x, end_row.0 as f64 + 1. - visible),
                        window,
                        cx,
                    );
                }
            }
        }
        let live = cx.default_global::<LiveState>();
        if let Some(dictation) = live
            .dictation
            .as_mut()
            .filter(|dictation| dictation.session == session)
        {
            dictation.shown = shown;
        }
    });
}

fn status(field: EntityId, cx: &App) -> Status {
    VoiceInput::try_global(cx).map_or(Status::Idle, |voice| voice.read(cx).status(field, cx))
}

fn finish(editor: &WeakEntity<Editor>, window: &mut Window, cx: &mut App) {
    cx.default_global::<Held>().0 = None;
    let voice = VoiceInput::global(cx);
    let field = editor.entity_id();
    let Some(text) = voice.update(cx, |voice, cx| voice.finish(field, cx)) else {
        return;
    };
    let live = live_editor(field, cx).map(|(session, _, anchor, replace_start, replace_end)| {
        (session, anchor, replace_start, replace_end)
    });
    let editor = editor.clone();
    window
        .spawn(cx, async move |cx| {
            // A cancelled dictation sends nothing.
            let text = match text.await {
                Ok(text) => text,
                Err(_) => {
                    if let Some((session, ..)) = live {
                        editor
                            .update_in(cx, |editor, _, cx| {
                                remove_live_inlay(editor, cx);
                                let state = cx.default_global::<LiveState>();
                                if state
                                    .dictation
                                    .as_ref()
                                    .is_some_and(|dictation| dictation.session == session)
                                {
                                    state.dictation = None;
                                }
                            })
                            .ok();
                    }
                    return;
                }
            };
            editor
                .update_in(cx, |editor, window, cx| {
                    let placed = match live {
                        Some((session, anchor, replace_start, replace_end))
                            if session_is_current(cx, session) =>
                        {
                            remove_live_inlay(editor, cx);
                            insert_at_range(
                                editor,
                                &anchor,
                                &replace_start,
                                &replace_end,
                                &text,
                                window,
                                cx,
                            );
                            let state = cx.default_global::<LiveState>();
                            if state
                                .dictation
                                .as_ref()
                                .is_some_and(|dictation| dictation.session == session)
                            {
                                state.dictation = None;
                            }
                            true
                        }
                        _ => false,
                    };
                    if !placed {
                        insert(editor, &text, window, cx);
                    }
                })
                .ok();
        })
        .detach();
}

/// Puts `text` at the cursor, apart from the words around it.
fn insert(editor: &mut Editor, text: &str, window: &mut Window, cx: &mut Context<Editor>) {
    let display = editor.display_snapshot(cx);
    let selection = editor.selections.newest::<MultiBufferOffset>(&display);
    let inserted = spaced(editor, selection.start, selection.end, text, cx);
    editor.finalize_last_transaction(cx);
    editor.insert(&inserted, window, cx);
}

fn insert_at_range(
    editor: &mut Editor,
    anchor: &Anchor,
    replace_start: &Anchor,
    replace_end: &Anchor,
    text: &str,
    window: &mut Window,
    cx: &mut Context<Editor>,
) {
    let snapshot = editor.buffer().read(cx).snapshot(cx);
    let start = replace_start.to_offset(&snapshot);
    let end = replace_end.to_offset(&snapshot).max(start);
    let at = anchor.to_offset(&snapshot);
    let display = editor.display_snapshot(cx);
    let selection = editor.selections.newest::<MultiBufferOffset>(&display);
    let at_cursor = selection.start == selection.end && selection.head() == at;
    let saved = editor.selections.disjoint_anchors().to_vec();
    let inserted = spaced(editor, start, end, text, cx);
    editor.finalize_last_transaction(cx);
    editor.transact(window, cx, |editor, window, cx| {
        editor.change_selections(SelectionEffects::default(), window, cx, |selections| {
            selections.select_ranges([start..end])
        });
        editor.insert(&inserted, window, cx);
        if !at_cursor {
            editor.change_selections(SelectionEffects::default(), window, cx, |selections| {
                selections.select_anchors(saved)
            });
        }
    });
}

fn cancel(field: EntityId, cx: &mut App) {
    cx.default_global::<Held>().0 = None;
    clear_live(field, cx);
    if let Some(voice) = VoiceInput::try_global(cx) {
        voice.update(cx, |voice, cx| voice.cancel(field, cx));
    }
}

fn toggle(editor: &WeakEntity<Editor>, window: &mut Window, cx: &mut App) {
    let voice = VoiceInput::global(cx);
    let field = editor.entity_id();
    match status(field, cx) {
        Status::Recording { .. } => finish(editor, window, cx),
        Status::Transcribing | Status::Downloading { .. } => {}
        Status::Idle | Status::Downloaded | Status::Failed(_) => {
            let asks = !voice.read(cx).is_downloaded() && voice.read(cx).check().is_ok();
            if asks {
                ask_to_download(field, window, cx);
            } else {
                voice.update(cx, |voice, cx| voice.start(field, cx));
                watch(field, window, cx);
                if matches!(status(field, cx), Status::Recording { .. }) {
                    begin_live(editor, cx);
                }
            }
        }
    }
}

fn ask_to_download(field: EntityId, window: &mut Window, cx: &mut App) {
    let voice = VoiceInput::global(cx);
    let detail = format!(
        "Voice input recognizes speech on this computer with Parakeet TDT 0.6B v3 by NVIDIA \
         (CC-BY-4.0). The model is downloaded once from huggingface.co: {}. Your audio never \
         leaves this computer.",
        megabytes(voice.read(cx).model().size),
    );
    let answer = window.prompt(
        PromptLevel::Info,
        "Download the speech model?",
        Some(&detail),
        &["Download", "Cancel"],
        cx,
    );
    cx.spawn(async move |cx| {
        if answer.await == Ok(0) {
            voice.update(cx, |voice, cx| voice.download(field, cx));
        }
    })
    .detach();
}

fn megabytes(bytes: u64) -> String {
    format!("{} MB", (bytes + 500_000) / 1_000_000)
}

/// The microphone must not stay on once its field is out of sight.
fn watch(field: EntityId, window: &mut Window, cx: &mut App) {
    cx.default_global::<Drawn>().0.set(Some(field));
    window
        .spawn(cx, async move |cx| {
            let mut missed = 0;
            loop {
                cx.background_executor().timer(WATCH).await;
                let watching = cx.update(|window, cx| {
                    match status(field, cx) {
                        Status::Recording { .. } => {}
                        Status::Transcribing => return false,
                        _ => {
                            clear_live(field, cx);
                            return false;
                        }
                    }
                    sync_live(field, window, cx);
                    // A window in the back may not be drawn at all.
                    if !window.is_window_active() {
                        return true;
                    }
                    let drawn = cx.default_global::<Drawn>().0.take() == Some(field);
                    missed = if drawn { 0 } else { missed + 1 };
                    if missed > 2 {
                        cancel(field, cx);
                        return false;
                    }
                    window.refresh();
                    true
                });
                if !watching.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
}

fn press_shortcut(editor: &WeakEntity<Editor>, window: &mut Window, cx: &mut App) {
    let field = editor.entity_id();
    let modifiers = window.modifiers();
    // A key that stays down repeats.
    let repeats = cx
        .default_global::<Held>()
        .0
        .as_ref()
        .is_some_and(|held| held.field == field && modifiers == held.modifiers);
    if repeats {
        return;
    }
    toggle(editor, window, cx);
    if matches!(status(field, cx), Status::Recording { .. }) {
        let since = cx.background_executor().now();
        cx.default_global::<Held>().0 = Some(HeldShortcut {
            field,
            modifiers,
            since,
        });
    }
}

fn release_shortcut(editor: &WeakEntity<Editor>, window: &mut Window, cx: &mut App) {
    let now = cx.background_executor().now();
    let Some(held) = cx.default_global::<Held>().0.take() else {
        return;
    };
    if held.field == editor.entity_id() && now.saturating_duration_since(held.since) >= HOLD {
        finish(editor, window, cx);
    }
}

fn modifiers_released(held: &Modifiers, now: &Modifiers) -> bool {
    (held.control && !now.control)
        || (held.alt && !now.alt)
        || (held.shift && !now.shift)
        || (held.platform && !now.platform)
        || (held.function && !now.function)
}

/// The card of a prompt field with what voice input needs from it: the shortcut, the keys that end
/// a dictation, and the line that says what it does.
pub(crate) fn card(editor: &Entity<Editor>, cx: &App) -> Div {
    let field = editor.entity_id();
    let weak = editor.downgrade();
    let is_busy = move |cx: &App| {
        matches!(
            status(field, cx),
            Status::Recording { .. } | Status::Transcribing
        )
    };
    let drop_on = move |cx: &mut App| {
        if is_busy(cx) {
            cancel(field, cx);
            cx.stop_propagation();
        }
    };
    // Sending or starting while dictating would leave the spoken words out.
    let finish_instead = {
        let weak = weak.clone();
        move |window: &mut Window, cx: &mut App| {
            if is_busy(cx) {
                finish(&weak, window, cx);
                cx.stop_propagation();
            }
        }
    };
    composer_card(cx)
        .on_action({
            let weak = weak.clone();
            move |_: &ToggleDictation, window, cx| press_shortcut(&weak, window, cx)
        })
        .on_key_up({
            let weak = weak.clone();
            move |_: &KeyUpEvent, window, cx| release_shortcut(&weak, window, cx)
        })
        .on_modifiers_changed({
            move |event: &ModifiersChangedEvent, window, cx| {
                let released = cx.try_global::<Held>().is_some_and(|held| {
                    held.0
                        .as_ref()
                        .is_some_and(|held| modifiers_released(&held.modifiers, &event.modifiers))
                });
                if released {
                    release_shortcut(&weak, window, cx);
                }
            }
        })
        .capture_action(move |_: &StopTurn, _, cx| drop_on(cx))
        // `Esc` belongs to the microphone before it hides what predictive typing offers.
        .capture_action(move |_: &DismissPrediction, _, cx| drop_on(cx))
        .capture_action(move |_: &editor::actions::Cancel, _, cx| drop_on(cx))
        .capture_action(move |_: &menu::Cancel, _, cx| drop_on(cx))
        .capture_action({
            let finish_instead = finish_instead.clone();
            move |_: &SendMessage, window, cx| finish_instead(window, cx)
        })
        .capture_action(move |_: &StartSession, window, cx| finish_instead(window, cx))
        .children(status_line(field, cx))
}

fn status_line(field: EntityId, cx: &App) -> Option<AnyElement> {
    let status = status(field, cx);
    let (name, content) = match status {
        Status::Idle => return None,
        Status::Recording { live: false, .. } => {
            ("starting", h_flex().child(note("Starting the microphone…")))
        }
        Status::Recording { level, seconds, .. } => {
            ("recording", recording_line(level, seconds, cx))
        }
        Status::Transcribing => ("transcribing", h_flex().child(note("Transcribing…"))),
        Status::Downloading { received, total } => ("downloading", download_line(received, total)),
        Status::Downloaded => (
            "downloaded",
            dismissible(
                field,
                SharedString::new_static("Speech model downloaded. Press the microphone to speak."),
                Color::Muted,
            ),
        ),
        Status::Failed(error) => (
            "failed",
            dismissible(field, error.to_string().into(), Color::Error),
        ),
    };
    Some(
        content
            .debug_selector(move || format!("voice-status-{name}"))
            .px(TEXT_INSET)
            .pt(px(8.))
            .into_any_element(),
    )
}

fn note(text: impl Into<SharedString>) -> Label {
    Label::new(text).size(LabelSize::Small).color(Color::Muted)
}

fn recording_line(level: f32, seconds: u64, cx: &App) -> Div {
    // Speech stays in the lowest tenth of the scale, so its root is drawn.
    let filled = LEVEL_WIDTH * (level.sqrt() * 2.).clamp(0., 1.);
    h_flex()
        .gap(CONTROL_GAP)
        .child(Indicator::dot().color(Color::Error))
        .child(note(format!(
            "Listening {}:{:02} · Esc to cancel",
            seconds / 60,
            seconds % 60
        )))
        .child(
            div()
                .debug_selector(|| "voice-level".into())
                .flex_none()
                .w(LEVEL_WIDTH)
                .h(px(4.))
                .rounded_full()
                .bg(cx.theme().colors().element_selected)
                .child(
                    div()
                        .h_full()
                        .w(filled)
                        .rounded_full()
                        .bg(cx.theme().colors().text_accent),
                ),
        )
}

fn download_line(received: u64, total: u64) -> Div {
    let percent = received.saturating_mul(100) / total.max(1);
    h_flex()
        .gap(CONTROL_GAP)
        .child(note(format!(
            "Downloading the speech model… {percent} % of {}",
            megabytes(total)
        )))
        .child(named(
            "voice-cancel-download",
            Button::new("voice-cancel-download", "Cancel")
                .label_size(LabelSize::Small)
                .on_click(|_, _, cx| {
                    VoiceInput::global(cx).update(cx, |voice, cx| voice.cancel_download(cx))
                }),
        ))
}

fn dismissible(field: EntityId, message: SharedString, color: Color) -> Div {
    h_flex()
        .gap(CONTROL_GAP)
        .items_start()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .debug_selector({
                    let message = message.clone();
                    move || format!("voice-message: {message}")
                })
                .child(Label::new(message).size(LabelSize::Small).color(color)),
        )
        .child(named(
            "voice-dismiss",
            CloseButton::new("voice-dismiss", CloseButtonSize::Inline)
                .aria_label("Dismiss")
                .on_click(move |_, _, cx| cancel(field, cx)),
        ))
}

/// The microphone button of the field that `editor` is.
pub(crate) fn button(editor: &Entity<Editor>, cx: &App) -> AnyElement {
    let field = editor.entity_id();
    let weak = editor.downgrade();
    if let Some(drawn) = cx.try_global::<Drawn>() {
        drawn.0.set(Some(field));
    }
    let (icon, title, style) = match status(field, cx) {
        Status::Recording { .. } => (IconName::Stop, "Stop Voice Input", ButtonStyle::Secondary),
        _ => (IconName::Mic, "Voice Input", ButtonStyle::Field),
    };
    let focus = editor.clone();
    let button = RoundButton::new("voice-input", icon, title)
        .style(style)
        .tooltip(Tooltip::for_action_title(title, &ToggleDictation))
        .on_click(move |_, window, cx| {
            window.focus(&focus.focus_handle(cx), cx);
            cx.default_global::<Held>().0 = None;
            toggle(&weak, window, cx);
        });
    // The menu is built only when it is asked for, also before anything was dictated.
    named(
        "voice-input",
        right_click_menu("voice-input-menu")
            .trigger(move |_, _, _| button)
            .menu(move |window, cx| {
                let voice = VoiceInput::global(cx);
                let downloaded = voice.read(cx).is_downloaded();
                let delete = format!(
                    "Delete Speech Model ({})",
                    megabytes(voice.read(cx).model().size)
                );
                ContextMenu::build(window, cx, move |menu, _, _| {
                    if !downloaded {
                        return menu.item(
                            ContextMenuEntry::new("Speech Model Not Downloaded").disabled(true),
                        );
                    }
                    menu.entry(delete, None, move |_, cx| {
                        VoiceInput::global(cx).update(cx, |voice, cx| voice.delete_model(field, cx))
                    })
                })
            }),
    )
    .into_any_element()
}

/// The send and stop buttons with the microphone before them.
pub(crate) fn with_button(editor: &Entity<Editor>, actions: AnyElement, cx: &App) -> AnyElement {
    h_flex()
        .flex_none()
        .items_center()
        .gap(CONTROL_GAP)
        .child(button(editor, cx))
        .child(actions)
        .into_any_element()
}
