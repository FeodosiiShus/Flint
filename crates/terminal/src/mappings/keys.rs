use std::borrow::Cow;

/// The mappings defined in this file where created from reading the alacritty source
use gpui::Keystroke;

use crate::Modes;

#[derive(Debug, PartialEq, Eq)]
enum TerminalModifiers {
    None,
    Alt,
    Ctrl,
    Shift,
    CtrlShift,
    Other,
}

impl TerminalModifiers {
    fn new(ks: &Keystroke) -> Self {
        match (
            ks.modifiers.alt,
            ks.modifiers.control,
            ks.modifiers.shift,
            ks.modifiers.platform,
        ) {
            (false, false, false, false) => TerminalModifiers::None,
            (true, false, false, false) => TerminalModifiers::Alt,
            (false, true, false, false) => TerminalModifiers::Ctrl,
            (false, false, true, false) => TerminalModifiers::Shift,
            (false, true, true, false) => TerminalModifiers::CtrlShift,
            _ => TerminalModifiers::Other,
        }
    }

    fn any(&self) -> bool {
        match &self {
            TerminalModifiers::None => false,
            TerminalModifiers::Alt => true,
            TerminalModifiers::Ctrl => true,
            TerminalModifiers::Shift => true,
            TerminalModifiers::CtrlShift => true,
            TerminalModifiers::Other => true,
        }
    }
}

pub(crate) fn to_esc_str(
    keystroke: &Keystroke,
    mode: Modes,
    option_as_meta: bool,
) -> Option<Cow<'static, str>> {
    let modifiers = TerminalModifiers::new(keystroke);

    if let Some(esc_str) = manual_esc_str(keystroke.key.as_ref(), mode, &modifiers) {
        return Some(Cow::Borrowed(esc_str));
    }

    if modifiers.any() {
        if let Some(esc_str) = modified_esc_str(keystroke.key.as_ref(), modifier_code(keystroke)) {
            return Some(Cow::Owned(esc_str));
        }
    }

    alt_esc_str(keystroke, modifiers, option_as_meta)
}

fn manual_esc_str(key: &str, mode: Modes, modifiers: &TerminalModifiers) -> Option<&'static str> {
    if matches!(modifiers, TerminalModifiers::None) {
        return manual_unmodified_esc_str(key, mode);
    }
    MANUAL_MODIFIED_KEYS
        .iter()
        .find(|entry| {
            let (candidate, required, _) = **entry;
            candidate == key && required.contains(modifiers)
        })
        .map(|entry| {
            let (_, _, sequence) = *entry;
            sequence
        })
}

fn manual_unmodified_esc_str(key: &str, mode: Modes) -> Option<&'static str> {
    if let Some(entry) = UNMODIFIED_KEYS.iter().find(|entry| {
        let (candidate, _) = **entry;
        candidate == key
    }) {
        let (_, sequence) = *entry;
        return Some(sequence);
    }
    let app_cursor = mode.contains(Modes::APP_CURSOR);
    CURSOR_KEYS
        .iter()
        .find(|entry| {
            let (candidate, _, _) = **entry;
            candidate == key
        })
        .map(|entry| {
            let (_, app, normal) = *entry;
            if app_cursor { app } else { normal }
        })
}

fn modified_esc_str(key: &str, modifier_code: u32) -> Option<String> {
    let entry = MODIFIED_KEYS.iter().find(|entry| {
        let (candidate, _, _) = **entry;
        candidate == key
    })?;
    let (_, prefix, final_char) = *entry;
    Some(format!("\x1b[{prefix};{modifier_code}{final_char}"))
}

fn alt_esc_str(
    keystroke: &Keystroke,
    modifiers: TerminalModifiers,
    option_as_meta: bool,
) -> Option<Cow<'static, str>> {
    if cfg!(target_os = "macos") && !option_as_meta {
        return None;
    }
    if !keystroke.modifiers.alt {
        return None;
    }
    let key = single_ascii_char(&keystroke.key)?;
    if modifiers == TerminalModifiers::Alt {
        return Some(Cow::Owned(format!("\x1b{key}")));
    }
    alt_shift_or_ctrl(key, keystroke)
}

fn alt_shift_or_ctrl(key: char, keystroke: &Keystroke) -> Option<Cow<'static, str>> {
    if keystroke.modifiers.shift {
        return Some(Cow::Owned(format!("\x1b{}", key.to_ascii_uppercase())));
    }
    if keystroke.modifiers.control && key.is_ascii_lowercase() {
        return Some(Cow::Owned(format!(
            "\x1b{}",
            (key as u8 - b'a' + 1) as char
        )));
    }
    None
}

fn single_ascii_char(text: &str) -> Option<char> {
    let [byte] = text.as_bytes() else {
        return None;
    };
    byte.is_ascii().then(|| char::from(*byte))
}

const UNMODIFIED_KEYS: &[(&str, &str)] = &[
    ("tab", "\x09"),
    ("escape", "\x1b"),
    ("enter", "\x0d"),
    ("backspace", "\x7f"),
    ("back", "\x7f"),
    ("insert", "\x1b[2~"),
    ("delete", "\x1b[3~"),
    ("pageup", "\x1b[5~"),
    ("pagedown", "\x1b[6~"),
    ("f1", "\x1bOP"),
    ("f2", "\x1bOQ"),
    ("f3", "\x1bOR"),
    ("f4", "\x1bOS"),
    ("f5", "\x1b[15~"),
    ("f6", "\x1b[17~"),
    ("f7", "\x1b[18~"),
    ("f8", "\x1b[19~"),
    ("f9", "\x1b[20~"),
    ("f10", "\x1b[21~"),
    ("f11", "\x1b[23~"),
    ("f12", "\x1b[24~"),
    ("f13", "\x1b[25~"),
    ("f14", "\x1b[26~"),
    ("f15", "\x1b[28~"),
    ("f16", "\x1b[29~"),
    ("f17", "\x1b[31~"),
    ("f18", "\x1b[32~"),
    ("f19", "\x1b[33~"),
    ("f20", "\x1b[34~"),
];

const CURSOR_KEYS: &[(&str, &str, &str)] = &[
    ("home", "\x1bOH", "\x1b[H"),
    ("end", "\x1bOF", "\x1b[F"),
    ("up", "\x1bOA", "\x1b[A"),
    ("down", "\x1bOB", "\x1b[B"),
    ("right", "\x1bOC", "\x1b[C"),
    ("left", "\x1bOD", "\x1b[D"),
];

const MANUAL_MODIFIED_KEYS: &[(&str, &[TerminalModifiers], &str)] = &[
    ("tab", &[TerminalModifiers::Shift], "\x1b[Z"),
    ("enter", &[TerminalModifiers::Shift], "\x0a"),
    ("enter", &[TerminalModifiers::Alt], "\x1b\x0d"),
    ("backspace", &[TerminalModifiers::Ctrl], "\x08"),
    ("backspace", &[TerminalModifiers::Alt], "\x1b\x7f"),
    ("backspace", &[TerminalModifiers::Shift], "\x7f"),
    ("space", &[TerminalModifiers::Ctrl], "\x00"),
    (
        "a",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x01",
    ),
    (
        "b",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x02",
    ),
    (
        "c",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x03",
    ),
    (
        "d",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x04",
    ),
    (
        "e",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x05",
    ),
    (
        "f",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x06",
    ),
    (
        "g",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x07",
    ),
    (
        "h",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x08",
    ),
    (
        "i",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x09",
    ),
    (
        "j",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x0a",
    ),
    (
        "k",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x0b",
    ),
    (
        "l",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x0c",
    ),
    (
        "m",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x0d",
    ),
    (
        "n",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x0e",
    ),
    (
        "o",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x0f",
    ),
    (
        "p",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x10",
    ),
    (
        "q",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x11",
    ),
    (
        "r",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x12",
    ),
    (
        "s",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x13",
    ),
    (
        "t",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x14",
    ),
    (
        "u",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x15",
    ),
    (
        "v",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x16",
    ),
    (
        "w",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x17",
    ),
    (
        "x",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x18",
    ),
    (
        "y",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x19",
    ),
    (
        "z",
        &[TerminalModifiers::Ctrl, TerminalModifiers::CtrlShift],
        "\x1a",
    ),
    ("@", &[TerminalModifiers::Ctrl], "\x00"),
    ("[", &[TerminalModifiers::Ctrl], "\x1b"),
    ("\\", &[TerminalModifiers::Ctrl], "\x1c"),
    ("]", &[TerminalModifiers::Ctrl], "\x1d"),
    ("^", &[TerminalModifiers::Ctrl], "\x1e"),
    ("_", &[TerminalModifiers::Ctrl], "\x1f"),
    ("?", &[TerminalModifiers::Ctrl], "\x7f"),
    ("/", &[TerminalModifiers::Ctrl], "\x1f"),
];

const MODIFIED_KEYS: &[(&str, u32, char)] = &[
    ("up", 1, 'A'),
    ("down", 1, 'B'),
    ("right", 1, 'C'),
    ("left", 1, 'D'),
    ("f1", 1, 'P'),
    ("f2", 1, 'Q'),
    ("f3", 1, 'R'),
    ("f4", 1, 'S'),
    ("f5", 15, '~'),
    ("f6", 17, '~'),
    ("f7", 18, '~'),
    ("f8", 19, '~'),
    ("f9", 20, '~'),
    ("f10", 21, '~'),
    ("f11", 23, '~'),
    ("f12", 24, '~'),
    ("f13", 25, '~'),
    ("f14", 26, '~'),
    ("f15", 28, '~'),
    ("f16", 29, '~'),
    ("f17", 31, '~'),
    ("f18", 32, '~'),
    ("f19", 33, '~'),
    ("f20", 34, '~'),
    ("insert", 2, '~'),
    ("delete", 3, '~'),
    ("pageup", 5, '~'),
    ("pagedown", 6, '~'),
    ("end", 1, 'F'),
    ("home", 1, 'H'),
];

///   Code     Modifiers
/// ---------+---------------------------
///    2     | Shift
///    3     | Alt
///    4     | Shift + Alt
///    5     | Control
///    6     | Shift + Control
///    7     | Alt + Control
///    8     | Shift + Alt + Control
/// ---------+---------------------------
/// from: https://invisible-island.net/xterm/ctlseqs/ctlseqs.html#h2-PC-Style-Function-Keys
fn modifier_code(keystroke: &Keystroke) -> u32 {
    let mut modifier_code = 0;
    if keystroke.modifiers.shift {
        modifier_code |= 1;
    }
    if keystroke.modifiers.alt {
        modifier_code |= 1 << 1;
    }
    if keystroke.modifiers.control {
        modifier_code |= 1 << 2;
    }
    modifier_code + 1
}

#[cfg(test)]
mod test {
    use gpui::Modifiers;

    use super::*;

    #[test]
    fn test_plain_inputs() {
        let ks = Keystroke {
            modifiers: Modifiers {
                control: false,
                alt: false,
                shift: false,
                platform: false,
                function: false,
            },
            key: "🖖🏻".to_string(), //2 char string
            key_char: None,
        };
        assert_eq!(to_esc_str(&ks, Modes::NONE, false), None);
    }

    #[test]
    fn test_application_mode() {
        let app_cursor = Modes::APP_CURSOR;
        let none = Modes::NONE;

        let up = Keystroke::parse("up").unwrap();
        let down = Keystroke::parse("down").unwrap();
        let left = Keystroke::parse("left").unwrap();
        let right = Keystroke::parse("right").unwrap();

        assert_eq!(to_esc_str(&up, none, false), Some("\x1b[A".into()));
        assert_eq!(to_esc_str(&down, none, false), Some("\x1b[B".into()));
        assert_eq!(to_esc_str(&right, none, false), Some("\x1b[C".into()));
        assert_eq!(to_esc_str(&left, none, false), Some("\x1b[D".into()));

        assert_eq!(to_esc_str(&up, app_cursor, false), Some("\x1bOA".into()));
        assert_eq!(to_esc_str(&down, app_cursor, false), Some("\x1bOB".into()));
        assert_eq!(to_esc_str(&right, app_cursor, false), Some("\x1bOC".into()));
        assert_eq!(to_esc_str(&left, app_cursor, false), Some("\x1bOD".into()));

        let home = Keystroke::parse("home").unwrap();
        let end = Keystroke::parse("end").unwrap();
        assert_eq!(to_esc_str(&home, none, false), Some("\x1b[H".into()));
        assert_eq!(to_esc_str(&end, none, false), Some("\x1b[F".into()));
        assert_eq!(to_esc_str(&home, app_cursor, false), Some("\x1bOH".into()));
        assert_eq!(to_esc_str(&end, app_cursor, false), Some("\x1bOF".into()));

        let shift_up = Keystroke::parse("shift-up").unwrap();
        let shift_down = Keystroke::parse("shift-down").unwrap();
        let shift_home = Keystroke::parse("shift-home").unwrap();
        let shift_end = Keystroke::parse("shift-end").unwrap();
        assert_eq!(to_esc_str(&shift_up, none, false), Some("\x1b[1;2A".into()));
        assert_eq!(
            to_esc_str(&shift_down, none, false),
            Some("\x1b[1;2B".into())
        );
        assert_eq!(
            to_esc_str(&shift_home, none, false),
            Some("\x1b[1;2H".into())
        );
        assert_eq!(
            to_esc_str(&shift_end, none, false),
            Some("\x1b[1;2F".into())
        );
    }

    #[test]
    fn test_ctrl_codes() {
        for (index, letter) in ('a'..='z').enumerate() {
            let code = char::from(index as u8 + 1).to_string();
            for modifiers in ["ctrl", "ctrl-shift"] {
                let keystroke = Keystroke::parse(&format!("{modifiers}-{letter}")).unwrap();
                assert_eq!(
                    to_esc_str(&keystroke, Modes::APP_CURSOR, false).as_deref(),
                    Some(code.as_str()),
                    "{modifiers}-{letter}"
                );
            }
        }
    }

    #[test]
    fn alt_is_meta() {
        let ascii_printable = ' '..='~';
        for character in ascii_printable {
            assert_eq!(
                to_esc_str(
                    &Keystroke::parse(&format!("alt-{}", character)).unwrap(),
                    Modes::NONE,
                    true
                )
                .unwrap(),
                format!("\x1b{}", character)
            );
        }

        let gpui_keys = [
            "up", "down", "right", "left", "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9",
            "f10", "f11", "f12", "f13", "f14", "f15", "f16", "f17", "f18", "f19", "f20", "insert",
            "pageup", "pagedown", "end", "home",
        ];

        for key in gpui_keys {
            assert_ne!(
                to_esc_str(
                    &Keystroke::parse(&format!("alt-{}", key)).unwrap(),
                    Modes::NONE,
                    true
                )
                .unwrap(),
                format!("\x1b{}", key)
            );
        }
    }

    #[test]
    fn test_ctrl_alt_codes() {
        let letters_lower = 'a'..='z';
        let esc_codes = '\x01'..='\x1a';
        for (character, esc_code) in letters_lower.zip(esc_codes) {
            assert_eq!(
                to_esc_str(
                    &Keystroke::parse(&format!("ctrl-alt-{}", character)).unwrap(),
                    Modes::NONE,
                    true
                )
                .unwrap(),
                format!("\x1b{}", esc_code)
            );
        }
    }

    #[test]
    fn test_modified_delete_sends_xterm_sequence() {
        for (keystroke, sequence) in [
            ("shift-delete", "\x1b[3;2~"),
            ("ctrl-shift-delete", "\x1b[3;6~"),
            ("ctrl-alt-delete", "\x1b[3;7~"),
        ] {
            assert_eq!(
                to_esc_str(&Keystroke::parse(keystroke).unwrap(), Modes::NONE, false),
                Some(sequence.into()),
                "{keystroke}"
            );
        }
    }

    #[test]
    fn test_ctrl_slash_sends_unit_separator() {
        let ctrl_slash = Keystroke::parse("ctrl-/").unwrap();
        assert_eq!(
            to_esc_str(&ctrl_slash, Modes::NONE, false),
            Some("\x1f".into())
        );
    }

    #[test]
    fn test_shift_enter_newline() {
        let shift_enter = Keystroke::parse("shift-enter").unwrap();
        let regular_enter = Keystroke::parse("enter").unwrap();
        let mode = Modes::NONE;

        // Shift-enter should send line feed (newline)
        assert_eq!(to_esc_str(&shift_enter, mode, false), Some("\x0a".into()));

        // Regular enter should still send carriage return
        assert_eq!(to_esc_str(&regular_enter, mode, false), Some("\x0d".into()));
    }

    #[test]
    fn test_modifier_code_calc() {
        //   Code     Modifiers
        // ---------+---------------------------
        //    2     | Shift
        //    3     | Alt
        //    4     | Shift + Alt
        //    5     | Control
        //    6     | Shift + Control
        //    7     | Alt + Control
        //    8     | Shift + Alt + Control
        // ---------+---------------------------
        // from: https://invisible-island.net/xterm/ctlseqs/ctlseqs.html#h2-PC-Style-Function-Keys
        assert_eq!(2, modifier_code(&Keystroke::parse("shift-a").unwrap()));
        assert_eq!(3, modifier_code(&Keystroke::parse("alt-a").unwrap()));
        assert_eq!(4, modifier_code(&Keystroke::parse("shift-alt-a").unwrap()));
        assert_eq!(5, modifier_code(&Keystroke::parse("ctrl-a").unwrap()));
        assert_eq!(6, modifier_code(&Keystroke::parse("shift-ctrl-a").unwrap()));
        assert_eq!(7, modifier_code(&Keystroke::parse("alt-ctrl-a").unwrap()));
        assert_eq!(
            8,
            modifier_code(&Keystroke::parse("shift-ctrl-alt-a").unwrap())
        );
    }
}
