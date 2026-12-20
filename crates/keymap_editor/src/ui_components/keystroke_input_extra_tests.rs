fn shifted_key(key: &str, modifiers: Modifiers) -> Keystroke {
    let keystroke = Keystroke {
        modifiers,
        key: key.to_string(),
        key_char: None,
    };
    to_gpui_keystroke(keystroke)
}

macro_rules! shift_symbol_case {
    ($name:ident, $key:expr, $mapped:expr) => {
        #[test]
        fn $name() {
            let result = shifted_key($key, Modifiers::shift());
            assert_eq!(result.key, $mapped);
            assert!(!result.modifiers.shift);
            assert!(!result.modifiers.control);
        }
    };
}

shift_symbol_case!(
    shift_backtick_to_tilde,
    "`",
    "~"
);
shift_symbol_case!(shift_one_to_bang, "1", "!");
shift_symbol_case!(shift_two_to_at, "2", "@");
shift_symbol_case!(shift_three_to_hash, "3", "#");
shift_symbol_case!(shift_four_to_dollar, "4", "$");
shift_symbol_case!(shift_five_to_percent, "5", "%");
shift_symbol_case!(shift_six_to_caret, "6", "^");
shift_symbol_case!(shift_seven_to_ampersand, "7", "&");
shift_symbol_case!(shift_eight_to_star, "8", "*");
shift_symbol_case!(shift_nine_to_paren, "9", "(");
shift_symbol_case!(shift_zero_to_close_paren, "0", ")");
shift_symbol_case!(shift_minus_to_underscore, "-", "_");
shift_symbol_case!(shift_equals_to_plus, "=", "+");
shift_symbol_case!(shift_left_bracket_to_brace, "[", "{");
shift_symbol_case!(shift_right_bracket_to_brace, "]", "}");
shift_symbol_case!(shift_backslash_to_pipe, "\\", "|");
shift_symbol_case!(shift_semicolon_to_colon, ";", ":");
shift_symbol_case!(shift_quote_to_double_quote, "'", "\"");
shift_symbol_case!(shift_comma_to_less, ",", "<");
shift_symbol_case!(shift_period_to_greater, ".", ">");
shift_symbol_case!(shift_slash_to_question, "/", "?");

#[test]
fn shift_mapping_preserves_control_modifier() {
    let result = shifted_key(
        "2",
        Modifiers {
            control: true,
            alt: false,
            shift: true,
            platform: false,
            function: false,
        },
    );
    assert_eq!(result.key, "@");
    assert!(result.modifiers.control);
    assert!(!result.modifiers.shift);
}

#[test]
fn shift_mapping_preserves_alt_modifier() {
    let result = shifted_key(
        "-",
        Modifiers {
            control: false,
            alt: true,
            shift: true,
            platform: false,
            function: false,
        },
    );
    assert_eq!(result.key, "_");
    assert!(result.modifiers.alt);
    assert!(!result.modifiers.shift);
}

#[test]
fn shift_mapping_preserves_platform_modifier() {
    let result = shifted_key(
        "=",
        Modifiers {
            control: false,
            alt: false,
            shift: true,
            platform: true,
            function: false,
        },
    );
    assert_eq!(result.key, "+");
    assert!(result.modifiers.platform);
    assert!(!result.modifiers.shift);
}

#[test]
fn shift_mapping_preserves_function_modifier() {
    let result = shifted_key(
        "[",
        Modifiers {
            control: false,
            alt: false,
            shift: true,
            platform: false,
            function: true,
        },
    );
    assert_eq!(result.key, "{");
    assert!(result.modifiers.function);
    assert!(!result.modifiers.shift);
}

#[test]
fn shift_mapping_preserves_key_char() {
    let result = to_gpui_keystroke(Keystroke {
        modifiers: Modifiers::shift(),
        key: "2".to_string(),
        key_char: Some("@".to_string()),
    });
    assert_eq!(result.key, "@");
    assert_eq!(result.key_char.as_deref(), Some("@"));
}

#[test]
fn shift_mapping_leaves_letters_unchanged() {
    let result = shifted_key("a", Modifiers::shift());
    assert_eq!(result.key, "a");
    assert!(result.modifiers.shift);
}

#[test]
fn shift_mapping_leaves_function_keys_unchanged() {
    let result = shifted_key("f1", Modifiers::shift());
    assert_eq!(result.key, "f1");
    assert!(result.modifiers.shift);
}

#[test]
fn shift_mapping_leaves_named_keys_unchanged() {
    let result = shifted_key("left", Modifiers::shift());
    assert_eq!(result.key, "left");
    assert!(result.modifiers.shift);
}

#[test]
fn shift_mapping_leaves_multi_char_key_unchanged() {
    let result = shifted_key("enter", Modifiers::shift());
    assert_eq!(result.key, "enter");
    assert!(result.modifiers.shift);
}

#[test]
fn unshifted_symbols_are_unchanged() {
    for key in ["`", "1", "2", "-", "=", "[", "]", "\\", ";", "'", ",", ".", "/"] {
        let result = shifted_key(key, Modifiers::none());
        assert_eq!(result.key, key);
        assert!(!result.modifiers.shift);
    }
}

#[test]
fn unshifted_control_keystroke_is_unchanged() {
    let result = shifted_key("a", Modifiers::control());
    assert_eq!(result.key, "a");
    assert!(result.modifiers.control);
    assert!(!result.modifiers.shift);
}

#[test]
fn unshifted_symbol_with_control_is_unchanged() {
    let result = shifted_key("2", Modifiers::control());
    assert_eq!(result.key, "2");
    assert!(result.modifiers.control);
}

#[test]
fn empty_key_with_shift_is_unchanged() {
    let result = shifted_key("", Modifiers::shift());
    assert_eq!(result.key, "");
    assert!(result.modifiers.shift);
}

#[test]
fn shift_unicode_key_is_unchanged() {
    let result = shifted_key("é", Modifiers::shift());
    assert_eq!(result.key, "é");
    assert!(result.modifiers.shift);
}

#[test]
fn shift_mapping_does_not_clear_other_modifiers() {
    let result = shifted_key(
        "4",
        Modifiers {
            control: true,
            alt: true,
            shift: true,
            platform: true,
            function: true,
        },
    );
    assert_eq!(result.key, "$");
    assert!(result.modifiers.control);
    assert!(result.modifiers.alt);
    assert!(result.modifiers.platform);
    assert!(result.modifiers.function);
    assert!(!result.modifiers.shift);
}
