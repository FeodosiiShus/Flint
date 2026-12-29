use crate::{
    ActionRegistry, DummyKeyboardMapper, KeyBinding, KeyBindingContextPredicate, KeyContext,
    KeybindingKeystroke, Keymap, Keystroke, Modifiers, NoAction, Unbind, is_no_action, is_unbind,
};

actions!(
    extended_pure_gpui_tests,
    [ActionAlpha, ActionBeta, ActionGamma, ActionDelta]
);

fn ks(key: &str, modifiers: Modifiers, key_char: Option<&str>) -> Keystroke {
    Keystroke {
        modifiers,
        key: key.to_string(),
        key_char: key_char.map(str::to_string),
    }
}

fn secondary_modifiers() -> Modifiers {
    if cfg!(target_os = "macos") {
        Modifiers::command()
    } else {
        Modifiers::control()
    }
}

fn secondary_unparse_prefix() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd-"
    } else {
        "ctrl-"
    }
}

fn context(entries: &[(&str, Option<&str>)]) -> KeyContext {
    let mut context = KeyContext::default();
    for (key, value) in entries {
        match value {
            Some(value) => context.set(*key, *value),
            None => context.add(*key),
        }
    }
    context
}

macro_rules! keystroke_parse_tests {
    ($($name:ident: $source:literal => ($mods:expr, $key:literal, $key_char:expr);)*) => {
        $(#[test]
        fn $name() {
            assert_eq!(
                Keystroke::parse($source).unwrap(),
                ks($key, $mods, $key_char),
            );
        })*
    };
}

macro_rules! keystroke_parse_err_tests {
    ($($name:ident: $source:literal;)*) => {
        $(#[test]
        fn $name() {
            let error = Keystroke::parse($source).unwrap_err();
            assert_eq!(error.keystroke, $source);
            assert!(error.to_string().contains($source));
        })*
    };
}

macro_rules! unparse_tests {
    ($($name:ident: $source:literal => $expected:literal;)*) => {
        $(#[test]
        fn $name() {
            assert_eq!(Keystroke::parse($source).unwrap().unparse(), $expected);
        })*
    };
}

macro_rules! simulated_ime_tests {
    ($($name:ident: $source:literal => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            let actual = Keystroke::parse($source).unwrap().with_simulated_ime();
            assert_eq!(actual.key_char.as_deref(), $expected);
        })*
    };
}

macro_rules! ime_in_progress_tests {
    ($($name:ident: $source:literal => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            let keystroke = Keystroke::parse($source).unwrap();
            assert_eq!(keystroke.is_ime_in_progress(), $expected);
        })*
    };
}

macro_rules! modifier_count_tests {
    ($($name:ident: ($control:expr, $alt:expr, $shift:expr, $platform:expr, $function:expr) => $count:expr;)*) => {
        $(#[test]
        fn $name() {
            let modifiers = Modifiers {
                control: $control,
                alt: $alt,
                shift: $shift,
                platform: $platform,
                function: $function,
            };
            assert_eq!(modifiers.number_of_modifiers(), $count);
            assert_eq!(modifiers.modified(), $count > 0);
        })*
    };
}

macro_rules! modifier_bits_tests {
    ($($name:ident: $a:expr, $b:expr, $op:tt => ($control:expr, $alt:expr, $shift:expr, $platform:expr, $function:expr);)*) => {
        $(#[test]
        fn $name() {
            let actual = $a $op $b;
            assert_eq!(actual, Modifiers {
                control: $control,
                alt: $alt,
                shift: $shift,
                platform: $platform,
                function: $function,
            });
        })*
    };
}

macro_rules! context_parse_tests {
    ($($name:ident: $source:literal => [$(($key:literal, $value:expr)),* $(,)?];)*) => {
        $(#[test]
        fn $name() {
            let entries: &[(&str, Option<&str>)] = &[$(($key, $value)),*];
            assert_eq!(KeyContext::parse($source).unwrap(), context(entries));
        })*
    };
}

macro_rules! predicate_parse_err_tests {
    ($($name:ident: $source:literal;)*) => {
        $(#[test]
        fn $name() {
            assert!(KeyBindingContextPredicate::parse($source).is_err());
        })*
    };
}

macro_rules! predicate_parse_ok_tests {
    ($($name:ident: $source:literal => $expected:expr;)*) => {
        $(#[test]
        fn $name() {
            assert_eq!(KeyBindingContextPredicate::parse($source).unwrap(), $expected);
        })*
    };
}

keystroke_parse_tests! {
    keystroke_parse_plain_letter: "a" => (Modifiers::none(), "a", None);
    keystroke_parse_capital_letter: "A" => (Modifiers::shift(), "a", None);
    keystroke_parse_named_key: "tab" => (Modifiers::none(), "tab", None);
    keystroke_parse_named_key_uppercase: "TAB" => (Modifiers::none(), "tab", None);
    keystroke_parse_ctrl_uppercase: "CTRL-A" => (Modifiers::control() | Modifiers::shift(), "a", None);
    keystroke_parse_super: "super-a" => (Modifiers::command(), "a", None);
    keystroke_parse_win: "win-a" => (Modifiers::command(), "a", None);
    keystroke_parse_secondary: "secondary-a" => (secondary_modifiers(), "a", None);
    keystroke_parse_all_modifiers: "ctrl-alt-shift-cmd-fn-a" => (
        Modifiers::control()
            | Modifiers::alt()
            | Modifiers::shift()
            | Modifiers::command()
            | Modifiers::function(),
        "a",
        None
    );
    keystroke_parse_duplicate_modifier: "ctrl-ctrl-a" => (Modifiers::control(), "a", None);
    keystroke_parse_named_key_with_char: "alt-s->ß" => (Modifiers::alt(), "s", Some("ß"));
    keystroke_parse_char_same_as_key: "a->a" => (Modifiers::none(), "a", Some("a"));
}

keystroke_parse_err_tests! {
    keystroke_parse_err_two_plain_keys: "a-b";
    keystroke_parse_err_three_components: "ctrl-a-b";
    keystroke_parse_err_empty_char_arrow: "a->";
    keystroke_parse_err_missing_char: "ctrl-a-cc";
}

unparse_tests! {
    unparse_function: "fn-f1" => "fn-f1";
    unparse_ctrl_alt: "alt-ctrl-a" => "ctrl-alt-a";
    unparse_all_without_platform: "shift-fn-alt-ctrl-a" => "fn-ctrl-alt-shift-a";
    unparse_named_key: "shift-tab" => "shift-tab";
}

#[test]
fn unparse_platform_modifier_uses_platform_name() {
    let keystroke = Keystroke::parse("secondary-a").unwrap();
    assert_eq!(
        keystroke.unparse(),
        format!("{}a", secondary_unparse_prefix())
    );
}

#[test]
fn parse_single_modifier_names_as_keys() {
    assert_eq!(
        Keystroke::parse("shift").unwrap(),
        ks("shift", Modifiers::none(), None)
    );
    assert_eq!(
        Keystroke::parse("ctrl").unwrap(),
        ks("control", Modifiers::none(), None)
    );
    assert_eq!(
        Keystroke::parse("alt").unwrap(),
        ks("alt", Modifiers::none(), None)
    );
    assert_eq!(
        Keystroke::parse("cmd").unwrap(),
        ks("platform", Modifiers::none(), None)
    );
    assert_eq!(
        Keystroke::parse("fn").unwrap(),
        ks("function", Modifiers::none(), None)
    );
}

#[test]
fn parse_ctrl_shift_uses_shift_as_key() {
    assert_eq!(
        Keystroke::parse("ctrl-shift").unwrap(),
        ks("shift", Modifiers::control(), None)
    );
}

#[test]
fn parse_cmd_shift_uses_shift_as_key_and_keeps_platform() {
    assert_eq!(
        Keystroke::parse("cmd-shift").unwrap(),
        ks("shift", Modifiers::command(), None)
    );
}

#[test]
fn parse_hyphen_key_with_modifier() {
    assert_eq!(
        Keystroke::parse("ctrl--").unwrap(),
        ks("-", Modifiers::control(), None)
    );
}

#[test]
fn parse_hyphen_alone() {
    assert_eq!(
        Keystroke::parse("-").unwrap(),
        ks("-", Modifiers::none(), None)
    );
}

#[test]
fn parse_shift_hyphen_keeps_shift() {
    assert_eq!(
        Keystroke::parse("shift--").unwrap(),
        ks("-", Modifiers::shift(), None)
    );
}

#[test]
fn keystroke_display_uppercases_single_character_key() {
    assert_eq!(format!("{}", Keystroke::parse("a").unwrap()), "A");
    if cfg!(target_os = "macos") {
        assert_eq!(format!("{}", Keystroke::parse("shift-a").unwrap()), "⇧A");
    } else {
        assert_eq!(
            format!("{}", Keystroke::parse("shift-a").unwrap()),
            "shift-A"
        );
    }
}

#[test]
fn keystroke_display_formats_named_keys() {
    let tab = format!("{}", Keystroke::parse("tab").unwrap());
    let escape = format!("{}", Keystroke::parse("escape").unwrap());
    let backspace = format!("{}", Keystroke::parse("backspace").unwrap());
    let up = format!("{}", Keystroke::parse("up").unwrap());
    if cfg!(target_os = "macos") {
        assert_eq!(tab, "⇥");
        assert_eq!(escape, "⎋");
        assert_eq!(backspace, "⌫");
        assert_eq!(up, "↑");
    } else {
        assert_eq!(tab, "tab");
        assert_eq!(escape, "escape");
        assert_eq!(backspace, "backspace");
        assert_eq!(up, "up");
    }
}

#[test]
fn keystroke_display_formats_modifier_symbols() {
    let ctrl = format!("{}", Keystroke::parse("ctrl-a").unwrap());
    let alt = format!("{}", Keystroke::parse("alt-a").unwrap());
    let shift = format!("{}", Keystroke::parse("shift-a").unwrap());
    let cmd = format!("{}", Keystroke::parse("cmd-a").unwrap());
    if cfg!(target_os = "macos") {
        assert_eq!(ctrl, "^A");
        assert_eq!(alt, "⌥A");
        assert_eq!(shift, "⇧A");
        assert_eq!(cmd, "⌘A");
    } else if cfg!(target_os = "windows") {
        assert_eq!(ctrl, "ctrl-A");
        assert_eq!(alt, "alt-A");
        assert_eq!(shift, "shift-A");
        assert_eq!(cmd, "⊞A");
    } else {
        assert_eq!(ctrl, "ctrl-A");
        assert_eq!(alt, "alt-A");
        assert_eq!(shift, "shift-A");
        assert_eq!(cmd, "❖A");
    }
}

#[test]
fn keystroke_display_ignores_function_modifier() {
    assert_eq!(format!("{}", Keystroke::parse("fn-a").unwrap()), "A");
}

simulated_ime_tests! {
    simulated_ime_plain_letter: "a" => Some("a");
    simulated_ime_shifted_letter: "shift-a" => Some("A");
    simulated_ime_space: "space" => Some(" ");
    simulated_ime_tab: "tab" => Some("\t");
    simulated_ime_enter: "enter" => Some("\n");
    simulated_ime_named_key: "up" => None;
    simulated_ime_ctrl_letter: "ctrl-a" => None;
    simulated_ime_cmd_letter: "cmd-a" => None;
    simulated_ime_existing_char_is_preserved: "alt-s->ß" => Some("ß");
}

ime_in_progress_tests! {
    ime_in_progress_plain: "a" => true;
    ime_in_progress_space: "space" => true;
    ime_in_progress_named_key: "up" => false;
    ime_in_progress_function_key: "f12" => false;
    ime_in_progress_with_char: "a->a" => false;
    ime_in_progress_ctrl: "ctrl-a" => false;
}

#[test]
fn should_match_exact_keystroke() {
    let typed = Keystroke::parse("ctrl-a").unwrap();
    let target = KeybindingKeystroke::from_keystroke(Keystroke::parse("ctrl-a").unwrap());
    assert!(typed.should_match(&target));
}

#[test]
fn should_match_rejects_different_key() {
    let typed = Keystroke::parse("a").unwrap();
    let target = KeybindingKeystroke::from_keystroke(Keystroke::parse("b").unwrap());
    assert!(!typed.should_match(&target));
}

#[test]
fn should_match_rejects_different_modifiers() {
    let typed = Keystroke::parse("shift-a").unwrap();
    let target = KeybindingKeystroke::from_keystroke(Keystroke::parse("a").unwrap());
    assert!(!typed.should_match(&target));
}

#[test]
fn should_match_rejects_extra_target_modifier() {
    let typed = Keystroke::parse("a").unwrap();
    let target = KeybindingKeystroke::from_keystroke(Keystroke::parse("ctrl-a").unwrap());
    assert!(!typed.should_match(&target));
}

#[test]
fn should_match_via_ime_key_char() {
    let typed = Keystroke::parse("alt-s->ß").unwrap();
    let target = KeybindingKeystroke::from_keystroke(Keystroke::parse("ß").unwrap());
    assert!(typed.should_match(&target));
}

#[test]
fn should_match_ignores_key_char_when_same_as_key() {
    let typed = ks("a", Modifiers::none(), Some("a"));
    let target = KeybindingKeystroke::from_keystroke(ks("b", Modifiers::none(), None));
    assert!(!typed.should_match(&target));
}

#[test]
fn should_match_ime_key_char_rejects_shift_target() {
    let typed = ks("s", Modifiers::none(), Some("S"));
    let target = KeybindingKeystroke::from_keystroke(ks("S", Modifiers::shift(), None));
    assert!(!typed.should_match(&target));
}

modifier_count_tests! {
    modifier_count_none: (false, false, false, false, false) => 0;
    modifier_count_control: (true, false, false, false, false) => 1;
    modifier_count_ctrl_shift: (true, false, true, false, false) => 2;
    modifier_count_all: (true, true, true, true, true) => 5;
}

modifier_bits_tests! {
    modifier_bitor_combines: Modifiers::control(), Modifiers::shift(), | => (true, false, true, false, false);
    modifier_bitxor_toggles: Modifiers::control() | Modifiers::shift(), Modifiers::shift(), ^ => (true, false, false, false, false);
    modifier_bitand_intersects: Modifiers::control() | Modifiers::alt(), Modifiers::control(), & => (true, false, false, false, false);
}

#[test]
fn modifiers_secondary_tracks_platform_convention() {
    let platform = Modifiers::command();
    let control = Modifiers::control();
    if cfg!(target_os = "macos") {
        assert!(platform.secondary());
        assert!(!control.secondary());
    } else {
        assert!(!platform.secondary());
        assert!(control.secondary());
    }
}

#[test]
fn modifiers_is_subset_of_empty_is_true() {
    assert!(Modifiers::none().is_subset_of(&Modifiers::control()));
}

#[test]
fn modifiers_is_subset_of_rejects_extra_bit() {
    assert!(!(Modifiers::control() | Modifiers::shift()).is_subset_of(&Modifiers::control()));
}

#[test]
fn modifiers_bit_assign_operators() {
    let mut modifiers = Modifiers::control();
    modifiers |= Modifiers::shift();
    assert_eq!(modifiers, Modifiers::control() | Modifiers::shift());
    modifiers &= Modifiers::control();
    assert_eq!(modifiers, Modifiers::control());
    modifiers ^= Modifiers::control();
    assert_eq!(modifiers, Modifiers::none());
}

#[test]
fn keybinding_keystroke_set_modifiers_and_key() {
    let mut keybinding = KeybindingKeystroke::from_keystroke(Keystroke::parse("a").unwrap());
    keybinding.set_modifiers(Modifiers::alt());
    keybinding.set_key("b".to_string());
    assert_eq!(keybinding.modifiers(), &Modifiers::alt());
    assert_eq!(keybinding.key(), "b");
    assert_eq!(keybinding.inner().key, "b");
    assert_eq!(keybinding.unparse(), "alt-b");
}

#[test]
fn keybinding_keystroke_unparse_uses_parseable_form() {
    let keystroke = Keystroke::parse("ctrl-alt-shift-a").unwrap();
    let unparsed = KeybindingKeystroke::from_keystroke(keystroke).unparse();
    assert_eq!(unparsed, "ctrl-alt-shift-a");
    assert_eq!(Keystroke::parse(&unparsed).unwrap().unparse(), unparsed);
}

context_parse_tests! {
    context_parse_empty: "" => [];
    context_parse_identifier: "editor" => [("editor", None)];
    context_parse_pair: "mode=full" => [("mode", Some("full"))];
    context_parse_two_entries: "editor mode=full" => [("editor", None), ("mode", Some("full"))];
    context_parse_whitespace_padded: "  editor   mode = full  " => [("editor", None), ("mode", Some("full"))];
    context_parse_hyphenated: "vim-mode=normal" => [("vim-mode", Some("normal"))];
    context_parse_duplicate_identifier: "editor editor" => [("editor", None)];
    context_parse_duplicate_pair_keeps_first: "mode=full mode=partial" => [("mode", Some("full"))];
}

#[test]
fn context_clear_removes_all_entries() {
    let mut ctx = context(&[("editor", None), ("mode", Some("full"))]);
    assert!(!ctx.is_empty());
    ctx.clear();
    assert!(ctx.is_empty());
    assert_eq!(ctx.get("mode"), None);
}

#[test]
fn context_add_and_contains() {
    let mut ctx = KeyContext::default();
    ctx.add("editor");
    assert!(ctx.contains("editor"));
    assert!(!ctx.contains("pane"));
    assert_eq!(ctx.get("editor"), None);
}

#[test]
fn context_add_ignores_duplicates() {
    let mut ctx = KeyContext::default();
    ctx.add("editor");
    ctx.add("editor");
    assert_eq!(ctx.secondary().count(), 0);
}

#[test]
fn context_set_and_get_value() {
    let mut ctx = KeyContext::default();
    ctx.set("mode", "full");
    assert_eq!(ctx.get("mode").map(|s| s.as_ref()), Some("full"));
    assert_eq!(ctx.get("missing"), None);
}

#[test]
fn context_set_does_not_overwrite_existing_value() {
    let mut ctx = KeyContext::default();
    ctx.set("mode", "full");
    ctx.set("mode", "partial");
    assert_eq!(ctx.get("mode").map(|s| s.as_ref()), Some("full"));
}

#[test]
fn context_primary_returns_first_valueless_entry() {
    let ctx = context(&[("mode", Some("full")), ("editor", None), ("pane", None)]);
    assert_eq!(
        ctx.primary().map(|entry| entry.key.as_ref()),
        Some("editor")
    );
}

#[test]
fn context_secondary_skips_primary_entry() {
    let ctx = context(&[("editor", None), ("mode", Some("full")), ("pane", None)]);
    let secondary: Vec<&str> = ctx.secondary().map(|entry| entry.key.as_ref()).collect();
    assert_eq!(secondary, vec!["mode", "pane"]);
}

#[test]
fn context_extend_adds_missing_entries_only() {
    let mut ctx = context(&[("editor", None), ("mode", Some("full"))]);
    let other = context(&[("mode", Some("partial")), ("pane", None)]);
    ctx.extend(&other);
    assert_eq!(ctx.get("mode").map(|s| s.as_ref()), Some("full"));
    assert!(ctx.contains("pane"));
    assert_eq!(ctx.secondary().count(), 2);
}

#[test]
fn context_debug_formats_identifiers_and_pairs() {
    let ctx = context(&[("editor", None), ("mode", Some("full"))]);
    assert_eq!(format!("{ctx:?}"), "editor mode=full");
}

predicate_parse_err_tests! {
    predicate_err_empty: "";
    predicate_err_open_paren: "(a";
    predicate_err_close_paren_extra: "a)";
    predicate_err_dangling_and: "a &&";
    predicate_err_dangling_or: "a ||";
    predicate_err_dangling_child: "a >";
    predicate_err_single_equals: "a = b";
    predicate_err_double_eq_chain: "a == b == c";
    predicate_err_not_equals_chain: "a != b != c";
    predicate_err_unbalanced_inner: "a && (b == c";
    predicate_err_operand_not_identifier: "a == !b";
    predicate_err_unknown_character: "@a";
}

predicate_parse_ok_tests! {
    predicate_parse_identifier: "Editor" => KeyBindingContextPredicate::Identifier("Editor".into());
    predicate_parse_equal: "mode == full" => KeyBindingContextPredicate::Equal("mode".into(), "full".into());
    predicate_parse_not_equal: "mode != full" => KeyBindingContextPredicate::NotEqual("mode".into(), "full".into());
    predicate_parse_not: "!editor" => KeyBindingContextPredicate::Not(Box::new(
        KeyBindingContextPredicate::Identifier("editor".into())
    ));
    predicate_parse_and: "a && b" => KeyBindingContextPredicate::And(
        Box::new(KeyBindingContextPredicate::Identifier("a".into())),
        Box::new(KeyBindingContextPredicate::Identifier("b".into())),
    );
    predicate_parse_or: "a || b" => KeyBindingContextPredicate::Or(
        Box::new(KeyBindingContextPredicate::Identifier("a".into())),
        Box::new(KeyBindingContextPredicate::Identifier("b".into())),
    );
    predicate_parse_descendant: "parent > child" => KeyBindingContextPredicate::Descendant(
        Box::new(KeyBindingContextPredicate::Identifier("parent".into())),
        Box::new(KeyBindingContextPredicate::Identifier("child".into())),
    );
    predicate_parse_parenthesized: "(a || b) && c" => KeyBindingContextPredicate::And(
        Box::new(KeyBindingContextPredicate::Or(
            Box::new(KeyBindingContextPredicate::Identifier("a".into())),
            Box::new(KeyBindingContextPredicate::Identifier("b".into())),
        )),
        Box::new(KeyBindingContextPredicate::Identifier("c".into())),
    );
    predicate_parse_vim_operator_identifier: ">" => KeyBindingContextPredicate::Identifier(">".into());
}

#[test]
fn predicate_eval_equal_and_not_equal_with_contexts() {
    let equal = KeyBindingContextPredicate::parse("mode == full").unwrap();
    let not_equal = KeyBindingContextPredicate::parse("mode != full").unwrap();
    let full = context(&[("mode", Some("full"))]);
    let partial = context(&[("mode", Some("partial"))]);
    assert!(equal.eval(std::slice::from_ref(&full)));
    assert!(!equal.eval(std::slice::from_ref(&partial)));
    assert!(!not_equal.eval(&[full]));
    assert!(not_equal.eval(&[partial]));
}

#[test]
fn predicate_eval_not_equal_true_when_key_missing() {
    let not_equal = KeyBindingContextPredicate::parse("mode != full").unwrap();
    assert!(not_equal.eval(&[context(&[("editor", None)])]));
}

#[test]
fn predicate_eval_equal_false_when_key_missing() {
    let equal = KeyBindingContextPredicate::parse("mode == full").unwrap();
    assert!(!equal.eval(&[context(&[("editor", None)])]));
}

#[test]
fn predicate_eval_and_or_combinations() {
    let predicate = KeyBindingContextPredicate::parse("editor && mode == full || pane").unwrap();
    assert!(predicate.eval(&[context(&[("editor", None), ("mode", Some("full"))])]));
    assert!(predicate.eval(&[context(&[("pane", None)])]));
    assert!(!predicate.eval(&[context(&[("editor", None), ("mode", Some("partial"))])]));
    assert!(!predicate.eval(&[context(&[("terminal", None)])]));
}

#[test]
fn predicate_eval_descendant_with_multiple_matches() {
    let predicate = KeyBindingContextPredicate::parse("workspace > editor").unwrap();
    let stack = [
        context(&[("workspace", None)]),
        context(&[("pane", None)]),
        context(&[("editor", None)]),
    ];
    assert!(predicate.eval(&stack));
}

#[test]
fn predicate_eval_descendant_requires_parent_before_child() {
    let predicate = KeyBindingContextPredicate::parse("workspace > editor").unwrap();
    let stack = [
        context(&[("editor", None)]),
        context(&[("workspace", None)]),
    ];
    assert!(!predicate.eval(&stack));
}

#[test]
fn predicate_depth_of_finds_deepest_matching_prefix() {
    let predicate = KeyBindingContextPredicate::parse("editor").unwrap();
    let stack = [
        context(&[("workspace", None)]),
        context(&[("pane", None)]),
        context(&[("editor", None)]),
    ];
    assert_eq!(predicate.depth_of(&stack), Some(3));
}

#[test]
fn predicate_depth_of_returns_first_matching_from_top() {
    let predicate = KeyBindingContextPredicate::parse("editor").unwrap();
    let stack = [context(&[("editor", None)]), context(&[("pane", None)])];
    assert_eq!(predicate.depth_of(&stack), Some(1));
}

#[test]
fn predicate_depth_of_returns_none_when_not_matching() {
    let predicate = KeyBindingContextPredicate::parse("editor").unwrap();
    let stack = [context(&[("workspace", None)]), context(&[("pane", None)])];
    assert_eq!(predicate.depth_of(&stack), None);
    assert_eq!(predicate.depth_of(&[]), None);
}

#[test]
fn predicate_depth_of_value_predicate() {
    let predicate = KeyBindingContextPredicate::parse("mode == full").unwrap();
    let stack = [
        context(&[("editor", None)]),
        context(&[("mode", Some("full"))]),
    ];
    assert_eq!(predicate.depth_of(&stack), Some(2));
}

#[test]
fn predicate_is_superset_handles_or_and_descendant() {
    let a = KeyBindingContextPredicate::parse("a || b").unwrap();
    let b = KeyBindingContextPredicate::parse("b").unwrap();
    assert!(a.is_superset(&b));
    let parent = KeyBindingContextPredicate::parse("parent").unwrap();
    let child = KeyBindingContextPredicate::parse("parent > parent").unwrap();
    assert!(parent.is_superset(&child));
    let distinct_child = KeyBindingContextPredicate::parse("parent > child").unwrap();
    assert!(!parent.is_superset(&distinct_child));
}

#[test]
fn predicate_is_superset_is_false_for_distinct_identifiers() {
    let a = KeyBindingContextPredicate::parse("a").unwrap();
    let b = KeyBindingContextPredicate::parse("b").unwrap();
    assert!(!a.is_superset(&b));
    assert!(!b.is_superset(&a));
}

#[test]
fn predicate_display_roundtrips_compound_expression() {
    let source = "editor && (mode == full || mode == partial) && !read_only";
    let predicate = KeyBindingContextPredicate::parse(source).unwrap();
    let displayed = predicate.to_string();
    assert_eq!(
        KeyBindingContextPredicate::parse(&displayed).unwrap(),
        predicate
    );
}

#[test]
fn key_binding_match_keystrokes_exact_and_prefix() {
    let binding = KeyBinding::new("ctrl-k ctrl-c", ActionAlpha, None);
    let ctrl_k = Keystroke::parse("ctrl-k").unwrap();
    let ctrl_c = Keystroke::parse("ctrl-c").unwrap();
    assert_eq!(
        binding.match_keystrokes(std::slice::from_ref(&ctrl_k)),
        Some(true)
    );
    assert_eq!(
        binding.match_keystrokes(&[ctrl_k.clone(), ctrl_c.clone()]),
        Some(false)
    );
    assert_eq!(
        binding.match_keystrokes(&[ctrl_k, ctrl_c, Keystroke::parse("a").unwrap()]),
        None
    );
}

#[test]
fn key_binding_match_keystrokes_rejects_mismatch() {
    let binding = KeyBinding::new("ctrl-a", ActionAlpha, None);
    let typed = [Keystroke::parse("ctrl-b").unwrap()];
    assert_eq!(binding.match_keystrokes(&typed), None);
}

#[test]
fn key_binding_load_returns_invalid_keystroke_error() {
    let error = KeyBinding::load(
        "ctrl-a a-b",
        Box::new(ActionAlpha),
        None,
        false,
        None,
        &DummyKeyboardMapper,
    )
    .unwrap_err();
    assert_eq!(error.keystroke, "a-b");
    assert!(error.to_string().contains("a-b"));
}

#[test]
fn keymap_default_is_empty_and_version_defaults() {
    let mut keymap = Keymap::default();
    assert_eq!(keymap.bindings().len(), 0);
    let initial = keymap.version();
    assert!(initial == keymap.version());
    keymap.add_bindings([] as [KeyBinding; 0]);
    assert!(keymap.version() != initial);
}

#[test]
fn keymap_add_bindings_increments_version_once_per_call() {
    let mut keymap = Keymap::default();
    let before = keymap.version();
    keymap.add_bindings([
        KeyBinding::new("ctrl-a", ActionAlpha, None),
        KeyBinding::new("ctrl-b", ActionBeta, None),
    ]);
    let after = keymap.version();
    assert!(after != before);
    keymap.add_bindings([KeyBinding::new("ctrl-c", ActionGamma, None)]);
    assert!(keymap.version() != after);
    assert_eq!(keymap.bindings().len(), 3);
}

#[test]
fn keymap_clear_removes_bindings_and_bumps_version() {
    let mut keymap = Keymap::new(vec![KeyBinding::new("ctrl-a", ActionAlpha, None)]);
    let before = keymap.version();
    keymap.clear();
    assert_eq!(keymap.bindings().len(), 0);
    assert!(keymap.bindings_for_action(&ActionAlpha).next().is_none());
    assert!(
        keymap
            .all_bindings_for_input(&[Keystroke::parse("ctrl-a").unwrap()])
            .is_empty()
    );
    assert!(keymap.version() != before);
}

#[test]
fn keymap_bindings_iterates_in_insertion_order() {
    let keymap = Keymap::new(vec![
        KeyBinding::new("ctrl-a", ActionAlpha, None),
        KeyBinding::new("ctrl-b", ActionBeta, None),
        KeyBinding::new("ctrl-c", ActionGamma, None),
    ]);
    let shortcuts: Vec<String> = keymap
        .bindings()
        .map(|binding| binding.keystrokes()[0].unparse())
        .collect();
    assert_eq!(shortcuts, vec!["ctrl-a", "ctrl-b", "ctrl-c"]);
    assert_eq!(keymap.bindings().len(), 3);
}

#[test]
fn keymap_bindings_for_action_returns_only_matching_action() {
    let keymap = Keymap::new(vec![
        KeyBinding::new("ctrl-a", ActionAlpha, None),
        KeyBinding::new("ctrl-b", ActionBeta, None),
        KeyBinding::new("ctrl-c", ActionAlpha, None),
    ]);
    let shortcuts: Vec<String> = keymap
        .bindings_for_action(&ActionAlpha)
        .map(|binding| binding.keystrokes()[0].unparse())
        .collect();
    assert_eq!(shortcuts, vec!["ctrl-a", "ctrl-c"]);
    assert!(keymap.bindings_for_action(&ActionDelta).next().is_none());
}

#[test]
fn keymap_all_bindings_for_input_returns_reverse_precedence_order() {
    let keymap = Keymap::new(vec![
        KeyBinding::new("ctrl-a", ActionAlpha, None),
        KeyBinding::new("ctrl-a", ActionBeta, None),
        KeyBinding::new("ctrl-b", ActionGamma, None),
    ]);
    let bindings = keymap.all_bindings_for_input(&[Keystroke::parse("ctrl-a").unwrap()]);
    assert_eq!(bindings.len(), 2);
    assert_eq!(
        bindings[0].action().name(),
        "extended_pure_gpui_tests::ActionBeta"
    );
    assert_eq!(
        bindings[1].action().name(),
        "extended_pure_gpui_tests::ActionAlpha"
    );
}

#[test]
fn keymap_all_bindings_for_input_skips_partial_matches() {
    let keymap = Keymap::new(vec![KeyBinding::new("ctrl-k ctrl-c", ActionAlpha, None)]);
    assert!(
        keymap
            .all_bindings_for_input(&[Keystroke::parse("ctrl-k").unwrap()])
            .is_empty()
    );
    assert_eq!(
        keymap
            .all_bindings_for_input(&[
                Keystroke::parse("ctrl-k").unwrap(),
                Keystroke::parse("ctrl-c").unwrap(),
            ])
            .len(),
        1
    );
}

#[test]
fn keymap_bindings_for_input_reports_pending_multi_key_binding() {
    let keymap = Keymap::new(vec![KeyBinding::new("ctrl-k ctrl-c", ActionAlpha, None)]);
    let (bindings, pending) =
        keymap.bindings_for_input(&[Keystroke::parse("ctrl-k").unwrap()], &[]);
    assert!(bindings.is_empty());
    assert!(pending);
}

#[test]
fn keymap_bindings_for_input_returns_all_matching_context_depths() {
    let keymap = Keymap::new(vec![
        KeyBinding::new("ctrl-a", ActionAlpha, Some("workspace")),
        KeyBinding::new("ctrl-a", ActionBeta, Some("editor")),
    ]);
    let (bindings, pending) = keymap.bindings_for_input(
        &[Keystroke::parse("ctrl-a").unwrap()],
        &[
            KeyContext::parse("workspace").unwrap(),
            KeyContext::parse("editor").unwrap(),
        ],
    );
    assert!(!pending);
    assert_eq!(bindings.len(), 2);
    assert!(bindings[0].action().partial_eq(&ActionBeta));
    assert!(bindings[1].action().partial_eq(&ActionAlpha));
}

#[test]
fn keymap_possible_next_bindings_for_input_lists_extensions() {
    let keymap = Keymap::new(vec![
        KeyBinding::new("ctrl-k a", ActionAlpha, None),
        KeyBinding::new("ctrl-k b", ActionBeta, None),
        KeyBinding::new("ctrl-k", ActionGamma, None),
    ]);
    let next = keymap.possible_next_bindings_for_input(&[Keystroke::parse("ctrl-k").unwrap()], &[]);
    let shortcuts: Vec<String> = next
        .iter()
        .map(|binding| {
            binding
                .keystrokes()
                .iter()
                .map(|keystroke| keystroke.unparse())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    assert!(shortcuts.contains(&"ctrl-k a".to_string()));
    assert!(shortcuts.contains(&"ctrl-k b".to_string()));
}

#[test]
fn keymap_possible_next_bindings_respects_context() {
    let keymap = Keymap::new(vec![
        KeyBinding::new("ctrl-k a", ActionAlpha, Some("editor")),
        KeyBinding::new("ctrl-k b", ActionBeta, Some("pane")),
    ]);
    let next = keymap.possible_next_bindings_for_input(
        &[Keystroke::parse("ctrl-k").unwrap()],
        &[KeyContext::parse("editor").unwrap()],
    );
    assert_eq!(next.len(), 1);
    assert_eq!(
        next[0].action().name(),
        "extended_pure_gpui_tests::ActionAlpha"
    );
}

#[test]
fn action_registry_builds_registered_action_and_reports_missing() {
    let registry = ActionRegistry::default();
    let built = registry
        .build_action("extended_pure_gpui_tests::ActionGamma", None)
        .unwrap();
    assert!(built.partial_eq(&ActionGamma));
    let missing = registry
        .build_action("extended_pure_gpui_tests::DoesNotExist", None)
        .unwrap_err();
    assert_eq!(
        missing.to_string(),
        "Didn't find an action named \"extended_pure_gpui_tests::DoesNotExist\""
    );
}

#[test]
fn action_registry_lists_all_action_names() {
    let registry = ActionRegistry::default();
    let names = registry.all_action_names();
    assert!(names.contains(&"extended_pure_gpui_tests::ActionAlpha"));
    assert!(names.contains(&"extended_pure_gpui_tests::ActionBeta"));
    assert!(names.contains(&"extended_pure_gpui_tests::ActionGamma"));
    assert!(names.contains(&"extended_pure_gpui_tests::ActionDelta"));
}

#[test]
fn action_registry_schema_lookup_for_registered_action() {
    let registry = ActionRegistry::default();
    let mut generator = schemars::generate::SchemaSettings::draft2019_09().into_generator();
    assert!(
        registry
            .action_schema_by_name("extended_pure_gpui_tests::ActionAlpha", &mut generator)
            .is_some()
    );
    assert!(
        registry
            .action_schema_by_name("extended_pure_gpui_tests::Missing", &mut generator)
            .is_none()
    );
}

#[test]
fn no_action_and_unbind_are_detected_by_helpers() {
    assert!(is_no_action(&NoAction));
    assert!(!is_no_action(&Unbind(
        "extended_pure_gpui_tests::ActionAlpha".into()
    )));
    assert!(is_unbind(&Unbind(
        "extended_pure_gpui_tests::ActionAlpha".into()
    )));
    assert!(!is_unbind(&NoAction));
    assert!(!is_unbind(&ActionAlpha));
    assert!(!is_no_action(&ActionAlpha));
}
