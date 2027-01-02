use gpui::{KeybindingKeystroke, Keystroke};

pub(super) const KEY_CONTEXT_VALUE: &str = "KeystrokeInput";

pub(super) const CLOSE_KEYSTROKE_CAPTURE_END_TIMEOUT: std::time::Duration =
    std::time::Duration::from_millis(300);

pub(super) enum CloseKeystrokeResult {
    Partial,
    Close,
    None,
}

impl PartialEq for CloseKeystrokeResult {
    fn eq(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (CloseKeystrokeResult::Partial, CloseKeystrokeResult::Partial)
                | (CloseKeystrokeResult::Close, CloseKeystrokeResult::Close)
                | (CloseKeystrokeResult::None, CloseKeystrokeResult::None)
        )
    }
}

pub(super) fn extend_close_keystrokes(
    close_keystrokes: &mut Vec<Keystroke>,
    action_keystrokes: &[KeybindingKeystroke],
    keystroke: &Keystroke,
) -> CloseKeystrokeResult {
    let matched_count = close_keystrokes
        .iter()
        .zip(action_keystrokes)
        .take_while(|(close, action)| close.should_match(action))
        .count();
    if matched_count != close_keystrokes.len() {
        return CloseKeystrokeResult::None;
    }
    let Some(next_action_keystroke) = action_keystrokes.get(matched_count) else {
        return CloseKeystrokeResult::None;
    };
    if !keystroke.should_match(next_action_keystroke) {
        return CloseKeystrokeResult::None;
    }
    close_keystrokes.push(keystroke.clone());
    if close_keystrokes.len() == action_keystrokes.len() {
        CloseKeystrokeResult::Close
    } else {
        CloseKeystrokeResult::Partial
    }
}
