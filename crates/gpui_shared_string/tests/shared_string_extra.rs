#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
use std::{
    borrow::{Borrow, Cow},
    collections::HashMap,
    sync::Arc,
};

use gpui_shared_string::SharedString;

macro_rules! shared_case {
    ($name:ident, $text:expr) => {
        #[test]
        fn $name() {
            let new = SharedString::new($text);
            let from_str = SharedString::from($text);
            let static_str = SharedString::new_static($text);
            assert_eq!(new.as_str(), $text);
            assert_eq!(new, from_str);
            assert_eq!(new, static_str);
            assert_eq!(new, $text);
            assert_eq!($text, new.as_str());
            assert_eq!(new.to_string(), $text);
            assert_eq!(format!("{new:?}"), format!("{:?}", $text));
            assert_eq!(new.len(), $text.len());
            assert_eq!(new.is_empty(), $text.is_empty());
            assert_eq!(&*new, $text);
            let as_ref: &str = new.as_ref();
            assert_eq!(as_ref, $text);
            let borrowed: &str = new.borrow();
            assert_eq!(borrowed, $text);
            let cloned = new.clone();
            assert_eq!(cloned, new);
            let from_clone = SharedString::from(&new);
            assert_eq!(from_clone, new);
        }
    };
}

macro_rules! conversion_case {
    ($name:ident, $text:expr) => {
        #[test]
        fn $name() {
            let owned = String::from($text);
            let from_string = SharedString::from(owned.clone());
            let from_ref_string = SharedString::from(&owned);
            let from_box = SharedString::from(owned.clone().into_boxed_str());
            let arc: Arc<str> = Arc::from($text);
            let from_arc = SharedString::from(arc.clone());
            let from_ref_arc = SharedString::from(&arc);
            let from_cow = SharedString::from(Cow::Borrowed($text));
            let from_owned_cow = SharedString::from(Cow::<str>::Owned(owned.clone()));
            for value in [
                from_string,
                from_ref_string,
                from_box,
                from_arc,
                from_ref_arc,
                from_cow,
                from_owned_cow,
            ] {
                assert_eq!(value.as_str(), $text);
            }
            let string: String = SharedString::new($text).into();
            assert_eq!(string, $text);
            let arc_out: Arc<str> = SharedString::new($text).into();
            assert_eq!(&*arc_out, $text);
        }
    };
}

macro_rules! order_case {
    ($name:ident, $left:expr, $right:expr) => {
        #[test]
        fn $name() {
            let left = SharedString::new($left);
            let right = SharedString::new($right);
            assert!(left < right);
            assert!(right > left);
            assert_ne!(left, right);
        }
    };
}

shared_case!(shared_empty, "");
shared_case!(shared_single, "a");
shared_case!(shared_word, "hello");
shared_case!(shared_sentence, "the quick brown fox");
shared_case!(shared_spaces, "  spaced  ");
shared_case!(shared_newline, "line1\nline2");
shared_case!(shared_tab, "a\tb");
shared_case!(shared_unicode, "héllo wörld");
shared_case!(shared_cjk, "日本語テキスト");
shared_case!(shared_emoji, "🦀🚀✨");
shared_case!(shared_quotes, "say \"hello\"");
shared_case!(shared_backslash, "c:\\path\\to\\file");
shared_case!(shared_carriage_return, "a\r\nb");
shared_case!(
    shared_long_ascii,
    "abcdefghijklmnopqrstuvwxyz0123456789abcdefghijklmnopqrstuvwxyz0123456789abcdefghijklmnopqrstuvwxyz0123456789abcdefghijklmnopqrstuvwxyz0123456789"
);
shared_case!(
    shared_repeated,
    "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"
);
shared_case!(shared_punctuation, "!@#$%^&*()_+-=[]{}|;:'\",.<>?/`~");
shared_case!(shared_numeric, "1234567890");
shared_case!(shared_path, "/Users/example/project/src/main.rs");
shared_case!(shared_url, "https://example.com/path?query=value#fragment");
shared_case!(shared_json_like, "{\"key\":\"value\",\"n\":1}");

conversion_case!(convert_empty, "");
conversion_case!(convert_ascii, "hello world");
conversion_case!(convert_unicode, "über");
conversion_case!(convert_emoji, "🦀");
conversion_case!(
    convert_long,
    "a string that is long enough to exercise heap allocation paths in smol str implementations and more text after that"
);
conversion_case!(convert_newline, "a\nb\nc");
conversion_case!(convert_quotes, "it's \"quoted\"");
conversion_case!(convert_numeric, "0123456789");
conversion_case!(convert_path, "/a/b/c");
conversion_case!(convert_symbols, "!@#$%");

order_case!(order_a_b, "a", "b");
order_case!(order_upper_lower, "A", "a");
order_case!(order_prefix, "abc", "abcd");
order_case!(order_numeric_text, "file10", "file2");
order_case!(order_empty_prefix, "", "a");
order_case!(order_unicode, "z", "é");

#[test]
fn shared_default_is_empty() {
    let value = SharedString::default();
    assert!(value.is_empty());
    assert_eq!(value, "");
    assert_eq!(value.as_str(), "");
}

#[test]
fn shared_from_char_conversions() {
    let ascii = SharedString::from('x');
    assert_eq!(ascii, "x");
    assert_eq!(ascii.len(), 1);
    let unicode = SharedString::from('é');
    assert_eq!(unicode, "é");
    assert_eq!(unicode.len(), 2);
    let emoji = SharedString::from('🦀');
    assert_eq!(emoji, "🦀");
    assert_eq!(emoji.len(), 4);
}

#[test]
fn shared_from_mutable_str() {
    let mut text = String::from("mutable");
    let mutable: &mut str = text.as_mut();
    let shared = SharedString::from(mutable);
    assert_eq!(shared, "mutable");
}

#[test]
fn shared_from_shared_reference_clones() {
    let original = SharedString::new("origin");
    let copies: Vec<SharedString> = (0..10).map(|_| SharedString::from(&original)).collect();
    for copy in copies {
        assert_eq!(copy, original);
        assert_eq!(copy.as_str(), "origin");
    }
}

#[test]
fn shared_equality_variants() {
    let shared = SharedString::new("equal");
    assert_eq!(shared, String::from("equal"));
    assert_eq!(String::from("equal"), shared);
    assert_eq!(shared, "equal");
    assert_eq!(shared.as_ref(), "equal");
    assert_ne!(shared, "different");
    assert_ne!(shared, String::from("different"));
}

#[test]
fn shared_hash_map_lookup_by_str() {
    let mut map: HashMap<SharedString, i32> = HashMap::new();
    map.insert(SharedString::new("alpha"), 1);
    map.insert(SharedString::new("beta"), 2);
    map.insert(SharedString::new("gamma"), 3);
    assert_eq!(map.get("alpha"), Some(&1));
    assert_eq!(map.get("beta"), Some(&2));
    assert_eq!(map.get("gamma"), Some(&3));
    assert_eq!(map.get("missing"), None);
}

#[test]
fn shared_hash_set_behavior() {
    let mut set = std::collections::HashSet::new();
    assert!(set.insert(SharedString::new("one")));
    assert!(!set.insert(SharedString::from("one")));
    assert!(set.insert(SharedString::new_static("two")));
    assert_eq!(set.len(), 2);
    assert!(set.contains(&SharedString::new("one")));
}

#[test]
fn shared_sorting_matches_str() {
    let mut values = [
        SharedString::new("banana"),
        SharedString::new("apple"),
        SharedString::new("cherry"),
        SharedString::new(""),
    ];
    values.sort();
    assert_eq!(
        values.iter().map(SharedString::as_str).collect::<Vec<_>>(),
        vec!["", "apple", "banana", "cherry"]
    );
}

#[test]
fn shared_deref_str_methods() {
    let shared = SharedString::new("hello world");
    assert!(shared.starts_with("hello"));
    assert!(shared.ends_with("world"));
    assert_eq!(
        shared.split(' ').collect::<Vec<_>>(),
        vec!["hello", "world"]
    );
    assert_eq!(shared.to_uppercase(), "HELLO WORLD");
    assert_eq!(shared.find("world"), Some(6));
    assert_eq!(shared.chars().count(), 11);
    assert_eq!(&shared[..5], "hello");
}

#[test]
fn shared_long_string_stability() {
    let text: String = "abc123".repeat(1000);
    let shared = SharedString::new(&text);
    assert_eq!(shared.len(), text.len());
    assert_eq!(shared.as_str(), text);
    assert_eq!(shared, text);
    let cloned = shared.clone();
    drop(text);
    assert_eq!(cloned.len(), shared.len());
    assert_eq!(&*cloned, &*shared);
}

#[test]
fn shared_static_constructor_is_const() {
    static VALUE: SharedString = SharedString::new_static("static value");
    assert_eq!(VALUE, "static value");
    assert_eq!(VALUE.as_str(), "static value");
}

#[test]
fn shared_debug_and_display_escaping() {
    let shared = SharedString::new("a\nb");
    assert_eq!(format!("{shared:?}"), "\"a\\nb\"");
    assert_eq!(format!("{shared}"), "a\nb");
}

#[test]
fn shared_from_mut_str_preserves_content() {
    let mut buffer = String::from("abcdef");
    let result = SharedString::from(buffer.as_mut_str());
    buffer.clear();
    assert_eq!(result, "abcdef");
}

#[test]
fn shared_arc_conversion_roundtrip() {
    let original = SharedString::new("arc roundtrip");
    let arc: Arc<str> = original.clone().into();
    let back = SharedString::from(arc);
    assert_eq!(back, original);
}

#[test]
fn shared_string_conversion_roundtrip() {
    let original = SharedString::new("string roundtrip");
    let owned: String = original.clone().into();
    let back = SharedString::from(owned);
    assert_eq!(back, original);
}
