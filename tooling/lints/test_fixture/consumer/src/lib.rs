use gpui_shared_string::SharedString;

// Should fire: `from` with a literal over 23 bytes.
pub fn from_over_inline() -> SharedString {
    SharedString::from("SharedString::from with a literal over cap")
}

// Should fire: `from` with a long literal (> 23 bytes).
pub fn from_long() -> SharedString {
    SharedString::from("Right-click for more options")
}

// Should fire: `from` with a 24-byte literal.
pub fn from_over_inline_cap() -> SharedString {
    SharedString::from("123456789012345678901234")
}

// Should fire: explicit `.into()` from a string literal over 23 bytes.
pub fn into_over_inline() -> SharedString {
    "into with a literal that exceeds the cap".into()
}

// Should fire: `SharedString::new("...")` with a literal over 23 bytes.
pub fn new_over_inline() -> SharedString {
    SharedString::new("SharedString::new with a literal over cap")
}

// Should NOT fire: the zero-cost constructor.
pub fn new_static_short() -> SharedString {
    SharedString::new_static("Favorites")
}

// Should NOT fire: `from` with a literal that fits inline.
pub fn from_inline() -> SharedString {
    SharedString::from("Favorites")
}

// Should NOT fire: `.into()` on a literal that fits inline.
pub fn into_inline() -> SharedString {
    "hello".into()
}

// Should NOT fire: `SharedString::new` with a literal that fits inline.
pub fn new_inline() -> SharedString {
    SharedString::new("hi")
}

// Should NOT fire: a literal of exactly 23 bytes fits inline.
pub fn from_at_inline_cap() -> SharedString {
    SharedString::from("12345678901234567890123")
}

// Should NOT fire: non-literal input.
pub fn from_variable(s: &str) -> SharedString {
    SharedString::from(s)
}

// Should NOT fire: `.into()` on a non-literal.
pub fn into_variable(s: &str) -> SharedString {
    s.into()
}

// Should fire: `.into()` on a string literal that exceeds the 23-byte cap.
pub fn into_long() -> SharedString {
    "this literal is definitely longer than twenty three bytes".into()
}

// ---- owned_string_into_shared cases targeting `SharedString` ----

// Should fire (owned_string_into_shared): `String::from(<lit>).into()`.
pub fn shared_string_from_string_from() -> SharedString {
    String::from("label").into()
}

// Should fire (owned_string_into_shared): `<lit>.to_string().into()`.
pub fn shared_string_from_to_string() -> SharedString {
    "label".to_string().into()
}

// Should fire (owned_string_into_shared): `<lit>.to_owned().into()`.
pub fn shared_string_from_to_owned() -> SharedString {
    "label".to_owned().into()
}

// Should NOT fire owned_string_into_shared: the source is a non-literal `String`.
pub fn shared_string_from_dynamic_string(s: String) -> SharedString {
    s.into()
}
