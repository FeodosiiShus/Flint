use crate::{
    ArcCow, InteractiveElement as _, SharedString, StatefulInteractiveElement as _,
    accesskit::{self, Action as A11yAction, Toggled},
    div,
};
use std::borrow::{Borrow, Cow};
use std::collections::HashMap;
use std::sync::Arc;

fn a11y_node(
    element: &mut impl crate::InteractiveElement,
    role: accesskit::Role,
) -> accesskit::Node {
    let mut node = accesskit::Node::new(role);
    element.interactivity().write_a11y_info(&mut node);
    node
}

macro_rules! shared_string_new_tests {
    ($($name:ident: $input:literal => $expected:literal;)*) => {
        $(#[test]
        fn $name() {
            let string = SharedString::new($input);
            assert_eq!(string.as_str(), $expected);
            assert_eq!(string, $expected);
            assert_eq!($expected, string.as_str());
            assert_eq!(string.to_string(), $expected);
        })*
    };
}

macro_rules! arc_cow_from_str_tests {
    ($($name:ident: $input:literal;)*) => {
        $(#[test]
        fn $name() {
            let cow: ArcCow<'_, str> = ArcCow::from($input);
            assert!(matches!(cow, ArcCow::Borrowed(_)));
            assert_eq!(&*cow, $input);
            assert_eq!(cow, ArcCow::Owned(Arc::from($input)));
        })*
    };
}

shared_string_new_tests! {
    shared_string_new_empty: "" => "";
    shared_string_new_ascii: "hello" => "hello";
    shared_string_new_single_char: "x" => "x";
    shared_string_new_whitespace: "  a b\t" => "  a b\t";
    shared_string_new_unicode: "héllo wörld" => "héllo wörld";
    shared_string_new_emoji: "🦀🔥" => "🦀🔥";
    shared_string_new_numbers: "1234567890" => "1234567890";
    shared_string_new_punctuation: "a-b_c.d/e:f" => "a-b_c.d/e:f";
    shared_string_new_newlines: "line1\nline2" => "line1\nline2";
    shared_string_new_long_inline_boundary: "abcdefghijklmnopqrstuvw" => "abcdefghijklmnopqrstuvw";
    shared_string_new_long_heap: "abcdefghijklmnopqrstuvwxyz0123456789" => "abcdefghijklmnopqrstuvwxyz0123456789";
}

arc_cow_from_str_tests! {
    arc_cow_borrowed_empty: "";
    arc_cow_borrowed_ascii: "hello";
    arc_cow_borrowed_unicode: "héllo";
    arc_cow_borrowed_long: "abcdefghijklmnopqrstuvwxyz0123456789";
}

#[test]
fn shared_string_new_static_creates_static_string() {
    let string = SharedString::new_static("static");
    assert_eq!(string.as_str(), "static");
    assert_eq!(string, "static");
    assert_eq!(format!("{string}"), "static");
}

#[test]
fn shared_string_default_is_empty() {
    let string = SharedString::default();
    assert_eq!(string.as_str(), "");
    assert_eq!(string, "");
    assert_eq!(string, SharedString::new(""));
}

#[test]
fn shared_string_deref_exposes_str_methods() {
    let string = SharedString::new("hello world");
    assert_eq!(string.len(), 11);
    assert!(string.starts_with("hello"));
    assert!(string.ends_with("world"));
    assert!(string.contains("lo wo"));
    assert_eq!(&string[..5], "hello");
}

#[test]
fn shared_string_as_ref_and_borrow_return_str() {
    let string = SharedString::new("borrow me");
    let as_ref: &str = string.as_ref();
    let borrow: &str = string.borrow();
    assert_eq!(as_ref, "borrow me");
    assert_eq!(borrow, "borrow me");
}

#[test]
fn shared_string_from_string_and_string_ref() {
    let owned = String::from("owned");
    let from_string = SharedString::from(owned.clone());
    let from_ref = SharedString::from(&owned);
    assert_eq!(from_string, "owned");
    assert_eq!(from_ref, "owned");
    assert_eq!(from_string, from_ref);
}

#[test]
fn shared_string_from_char() {
    assert_eq!(SharedString::from('a'), "a");
    assert_eq!(SharedString::from('🦀'), "🦀");
    assert_eq!(SharedString::from('\0'), "\0");
}

#[test]
fn shared_string_from_mutable_str() {
    let mut owned = String::from("mutable");
    let string = SharedString::from(owned.as_mut_str());
    assert_eq!(string, "mutable");
}

#[test]
fn shared_string_from_box_str() {
    let boxed: Box<str> = "boxed".into();
    assert_eq!(SharedString::from(boxed), "boxed");
}

#[test]
fn shared_string_from_arc_str_and_arc_ref() {
    let arc: Arc<str> = Arc::from("shared");
    let from_arc = SharedString::from(arc.clone());
    let from_ref = SharedString::from(&arc);
    assert_eq!(from_arc, "shared");
    assert_eq!(from_ref, "shared");
}

#[test]
fn shared_string_from_cow_variants() {
    let borrowed: Cow<'_, str> = Cow::Borrowed("borrowed");
    let owned: Cow<'_, str> = Cow::Owned(String::from("owned"));
    assert_eq!(SharedString::from(borrowed), "borrowed");
    assert_eq!(SharedString::from(owned), "owned");
}

#[test]
fn shared_string_from_shared_string_ref_clones() {
    let original = SharedString::new("clone me");
    let cloned = SharedString::from(&original);
    assert_eq!(cloned, original);
}

#[test]
fn shared_string_into_string_and_arc() {
    let string = SharedString::new("convert");
    let owned: String = string.clone().into();
    assert_eq!(owned, "convert");
    let arc: Arc<str> = string.into();
    assert_eq!(&*arc, "convert");
}

#[test]
fn shared_string_partial_eq_string_reverse() {
    let string = SharedString::new("equal");
    let owned = String::from("equal");
    assert!(string == owned);
    assert!(owned == string);
}

#[test]
fn shared_string_ordering_matches_lexicographic_str() {
    let a = SharedString::new("apple");
    let b = SharedString::new("banana");
    let c = SharedString::new("apple");
    assert!(a < b);
    assert_eq!(a, c);
    let mut values = vec![b.clone(), a.clone(), c.clone()];
    values.sort();
    assert_eq!(values, vec![a, c, b]);
}

#[test]
fn shared_string_hash_map_lookup_by_str() {
    let mut map = HashMap::new();
    map.insert(SharedString::new("key"), 42);
    assert_eq!(map.get("key"), Some(&42));
    assert_eq!(map.get(&SharedString::new("key")), Some(&42));
    assert_eq!(map.get("missing"), None);
}

#[test]
fn shared_string_display_and_debug() {
    let string = SharedString::new("hello");
    assert_eq!(format!("{string}"), "hello");
    assert!(format!("{string:?}").contains("hello"));
}

#[test]
fn shared_string_serde_roundtrip() {
    let string = SharedString::new("serde value");
    let json = serde_json::to_string(&string).unwrap();
    assert_eq!(json, "\"serde value\"");
    let parsed: SharedString = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, string);
}

#[test]
fn shared_string_clone_is_equal() {
    let string = SharedString::new("cloneable");
    let clone = string.clone();
    assert_eq!(clone, string);
}

#[test]
fn arc_cow_from_arc_creates_owned_variant() {
    let arc: Arc<str> = Arc::from("owned");
    let cow = ArcCow::from(arc.clone());
    assert!(matches!(cow, ArcCow::Owned(_)));
    assert_eq!(&*cow, "owned");
    assert_eq!(Arc::strong_count(&arc), 2);
}

#[test]
fn arc_cow_from_arc_reference_clones_arc() {
    let arc: Arc<str> = Arc::from("ref owned");
    let cow: ArcCow<'_, str> = ArcCow::from(&arc);
    assert!(matches!(cow, ArcCow::Owned(_)));
    assert_eq!(Arc::strong_count(&arc), 2);
    assert_eq!(&*cow, "ref owned");
}

#[test]
fn arc_cow_from_string_and_string_ref() {
    let from_string: ArcCow<'_, str> = ArcCow::from(String::from("string"));
    assert!(matches!(from_string, ArcCow::Owned(_)));
    assert_eq!(&*from_string, "string");
    let owned = String::from("ref string");
    let from_ref: ArcCow<'_, str> = ArcCow::from(&owned);
    assert!(matches!(from_ref, ArcCow::Owned(_)));
    assert_eq!(&*from_ref, "ref string");
}

#[test]
fn arc_cow_from_cow_preserves_borrowed_and_owned() {
    let borrowed: Cow<'_, str> = Cow::Borrowed("borrowed");
    let cow: ArcCow<'_, str> = ArcCow::from(borrowed);
    assert!(matches!(cow, ArcCow::Borrowed(_)));
    assert_eq!(&*cow, "borrowed");
    let owned: Cow<'_, str> = Cow::Owned(String::from("owned"));
    let cow: ArcCow<'_, str> = ArcCow::from(owned);
    assert!(matches!(cow, ArcCow::Owned(_)));
    assert_eq!(&*cow, "owned");
}

#[test]
fn arc_cow_from_vec_creates_owned_slice() {
    let cow: ArcCow<'_, [i32]> = ArcCow::from(vec![1, 2, 3]);
    assert!(matches!(cow, ArcCow::Owned(_)));
    assert_eq!(&*cow, &[1, 2, 3]);
}

#[test]
fn arc_cow_from_str_creates_borrowed_bytes() {
    let cow: ArcCow<'_, [u8]> = ArcCow::from("abc");
    assert!(matches!(cow, ArcCow::Borrowed(_)));
    assert_eq!(&*cow, b"abc");
}

#[test]
fn arc_cow_from_plain_ref_creates_borrowed() {
    let value = 42;
    let cow: ArcCow<'_, i32> = ArcCow::from(&value);
    assert!(matches!(cow, ArcCow::Borrowed(_)));
    assert_eq!(*cow, 42);
}

#[test]
fn arc_cow_deref_as_ref_and_borrow() {
    let cow: ArcCow<'_, str> = ArcCow::from("text");
    assert_eq!(&*cow, "text");
    let as_ref: &str = cow.as_ref();
    let borrow: &str = cow.borrow();
    assert_eq!(as_ref, "text");
    assert_eq!(borrow, "text");
}

#[test]
fn arc_cow_equality_across_variants() {
    let borrowed: ArcCow<'_, str> = ArcCow::Borrowed("same");
    let owned: ArcCow<'_, str> = ArcCow::from(String::from("same"));
    let other: ArcCow<'_, str> = ArcCow::Borrowed("different");
    assert_eq!(borrowed, owned);
    assert_ne!(borrowed, other);
}

#[test]
fn arc_cow_ordering_compares_contents() {
    let a: ArcCow<'_, str> = ArcCow::Borrowed("a");
    let b: ArcCow<'_, str> = ArcCow::from(String::from("b"));
    assert!(a < b);
    assert_eq!(a.partial_cmp(&b), Some(std::cmp::Ordering::Less));
    assert_eq!(a.cmp(&ArcCow::Borrowed("a")), std::cmp::Ordering::Equal);
}

#[test]
fn arc_cow_hash_matches_across_variants() {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let borrowed: ArcCow<'static, str> = ArcCow::Borrowed("hashed");
    let owned: ArcCow<'static, str> = ArcCow::from(String::from("hashed"));
    let mut hb = DefaultHasher::new();
    let mut ho = DefaultHasher::new();
    borrowed.hash(&mut hb);
    owned.hash(&mut ho);
    assert_eq!(hb.finish(), ho.finish());
    let mut map = HashMap::new();
    map.insert(owned, 7);
    assert_eq!(map.get(&borrowed), Some(&7));
}

#[test]
fn arc_cow_clone_preserves_variant_and_arc_count() {
    let arc: Arc<str> = Arc::from("cloned");
    let owned: ArcCow<'_, str> = ArcCow::from(arc.clone());
    let cloned = owned.clone();
    assert!(matches!(cloned, ArcCow::Owned(_)));
    assert_eq!(Arc::strong_count(&arc), 3);
    let borrowed: ArcCow<'_, str> = ArcCow::Borrowed("borrowed");
    let borrowed_clone = borrowed.clone();
    assert!(matches!(borrowed_clone, ArcCow::Borrowed(_)));
    assert_eq!(borrowed_clone, borrowed);
}

#[test]
fn arc_cow_debug_matches_underlying_content() {
    let borrowed: ArcCow<'_, str> = ArcCow::Borrowed("debug");
    let owned: ArcCow<'_, str> = ArcCow::from(String::from("debug"));
    assert_eq!(format!("{borrowed:?}"), "\"debug\"");
    assert_eq!(format!("{owned:?}"), "\"debug\"");
}

#[test]
fn accessibility_id_writes_author_id() {
    let mut element = div().id("row").accessibility_id("settings.row");
    let node = a11y_node(&mut element, accesskit::Role::Button);
    assert_eq!(node.author_id(), Some("settings.row"));
}

#[test]
fn accessibility_id_accepts_shared_string() {
    let mut element = div()
        .id("row")
        .accessibility_id(SharedString::new("settings.shared"));
    let node = a11y_node(&mut element, accesskit::Role::Button);
    assert_eq!(node.author_id(), Some("settings.shared"));
}

#[test]
fn accessibility_id_last_call_wins() {
    let mut element = div()
        .id("row")
        .accessibility_id("first.id")
        .accessibility_id("second.id");
    let node = a11y_node(&mut element, accesskit::Role::Button);
    assert_eq!(node.author_id(), Some("second.id"));
}

#[test]
fn accessibility_id_absent_does_not_write_author_id() {
    let mut element = div().id("row");
    let node = a11y_node(&mut element, accesskit::Role::Button);
    assert_eq!(node.author_id(), None);
}

#[test]
fn aria_label_writes_label() {
    let mut element = div().id("row").aria_label("Buffer Font Size");
    let node = a11y_node(&mut element, accesskit::Role::SpinButton);
    assert_eq!(node.label(), Some("Buffer Font Size"));
}

#[test]
fn aria_description_writes_description() {
    let mut element = div().id("row").aria_description("Changes the font size");
    let node = a11y_node(&mut element, accesskit::Role::SpinButton);
    assert_eq!(node.description(), Some("Changes the font size"));
}

#[test]
fn aria_keyshortcuts_writes_keyboard_shortcut() {
    let mut element = div().id("row").aria_keyshortcuts("Cmd+=");
    let node = a11y_node(&mut element, accesskit::Role::Button);
    assert_eq!(node.keyboard_shortcut(), Some("Cmd+="));
}

#[test]
fn aria_value_writes_value() {
    let mut element = div().id("row").aria_value("15");
    let node = a11y_node(&mut element, accesskit::Role::SpinButton);
    assert_eq!(node.value(), Some("15"));
}

#[test]
fn aria_placeholder_writes_placeholder() {
    let mut element = div().id("row").aria_placeholder("Search");
    let node = a11y_node(&mut element, accesskit::Role::TextInput);
    assert_eq!(node.placeholder(), Some("Search"));
}

#[test]
fn aria_selected_true_and_false_write_selected() {
    let mut selected = div().id("row").aria_selected(true);
    assert_eq!(
        a11y_node(&mut selected, accesskit::Role::Row).is_selected(),
        Some(true)
    );
    let mut unselected = div().id("row").aria_selected(false);
    assert_eq!(
        a11y_node(&mut unselected, accesskit::Role::Row).is_selected(),
        Some(false)
    );
}

#[test]
fn aria_expanded_true_and_false_write_expanded() {
    let mut expanded = div().id("row").aria_expanded(true);
    assert_eq!(
        a11y_node(&mut expanded, accesskit::Role::Button).is_expanded(),
        Some(true)
    );
    let mut collapsed = div().id("row").aria_expanded(false);
    assert_eq!(
        a11y_node(&mut collapsed, accesskit::Role::Button).is_expanded(),
        Some(false)
    );
}

#[test]
fn aria_toggled_true_false_and_mixed_write_toggled() {
    let mut on = div().id("row").aria_toggled(Toggled::True);
    assert_eq!(
        a11y_node(&mut on, accesskit::Role::CheckBox).toggled(),
        Some(Toggled::True)
    );
    let mut off = div().id("row").aria_toggled(Toggled::False);
    assert_eq!(
        a11y_node(&mut off, accesskit::Role::CheckBox).toggled(),
        Some(Toggled::False)
    );
    let mut mixed = div().id("row").aria_toggled(Toggled::Mixed);
    assert_eq!(
        a11y_node(&mut mixed, accesskit::Role::CheckBox).toggled(),
        Some(Toggled::Mixed)
    );
}

#[test]
fn aria_numeric_value_writes_numeric_value() {
    let mut element = div().id("row").aria_numeric_value(15.5);
    let node = a11y_node(&mut element, accesskit::Role::Slider);
    assert_eq!(node.numeric_value(), Some(15.5));
}

#[test]
fn aria_min_numeric_value_writes_min() {
    let mut element = div().id("row").aria_min_numeric_value(6.0);
    let node = a11y_node(&mut element, accesskit::Role::Slider);
    assert_eq!(node.min_numeric_value(), Some(6.0));
}

#[test]
fn aria_max_numeric_value_writes_max() {
    let mut element = div().id("row").aria_max_numeric_value(72.0);
    let node = a11y_node(&mut element, accesskit::Role::Slider);
    assert_eq!(node.max_numeric_value(), Some(72.0));
}

#[test]
fn aria_numeric_value_step_writes_step() {
    let mut element = div().id("row").aria_numeric_value_step(0.5);
    let node = a11y_node(&mut element, accesskit::Role::Slider);
    assert_eq!(node.numeric_value_step(), Some(0.5));
}

#[test]
fn aria_orientation_writes_orientation() {
    let mut vertical = div()
        .id("row")
        .aria_orientation(accesskit::Orientation::Vertical);
    assert_eq!(
        a11y_node(&mut vertical, accesskit::Role::ScrollBar).orientation(),
        Some(accesskit::Orientation::Vertical)
    );
    let mut horizontal = div()
        .id("row")
        .aria_orientation(accesskit::Orientation::Horizontal);
    assert_eq!(
        a11y_node(&mut horizontal, accesskit::Role::ScrollBar).orientation(),
        Some(accesskit::Orientation::Horizontal)
    );
}

#[test]
fn aria_level_writes_heading_level() {
    let mut element = div().id("heading").aria_level(3);
    let node = a11y_node(&mut element, accesskit::Role::Heading);
    assert_eq!(node.level(), Some(3));
}

#[test]
fn aria_position_in_set_and_size_of_set_write_fields() {
    let mut element = div().id("item").aria_position_in_set(2).aria_size_of_set(5);
    let node = a11y_node(&mut element, accesskit::Role::ListItem);
    assert_eq!(node.position_in_set(), Some(2));
    assert_eq!(node.size_of_set(), Some(5));
}

#[test]
fn aria_row_index_and_row_count_write_fields() {
    let mut element = div().id("cell").aria_row_index(4).aria_row_count(10);
    let node = a11y_node(&mut element, accesskit::Role::Cell);
    assert_eq!(node.row_index(), Some(4));
    assert_eq!(node.row_count(), Some(10));
}

#[test]
fn aria_column_index_and_column_count_write_fields() {
    let mut element = div().id("cell").aria_column_index(3).aria_column_count(8);
    let node = a11y_node(&mut element, accesskit::Role::Cell);
    assert_eq!(node.column_index(), Some(3));
    assert_eq!(node.column_count(), Some(8));
}

#[test]
fn a11y_all_string_properties_combine() {
    let mut element = div()
        .id("row")
        .accessibility_id("settings.font")
        .aria_label("Font")
        .aria_description("Font family")
        .aria_keyshortcuts("Cmd+F")
        .aria_value("Inter")
        .aria_placeholder("Choose font");
    let node = a11y_node(&mut element, accesskit::Role::ComboBox);
    assert_eq!(node.author_id(), Some("settings.font"));
    assert_eq!(node.label(), Some("Font"));
    assert_eq!(node.description(), Some("Font family"));
    assert_eq!(node.keyboard_shortcut(), Some("Cmd+F"));
    assert_eq!(node.value(), Some("Inter"));
    assert_eq!(node.placeholder(), Some("Choose font"));
}

#[test]
fn a11y_all_numeric_properties_combine() {
    let mut element = div()
        .id("slider")
        .aria_numeric_value(15.0)
        .aria_min_numeric_value(6.0)
        .aria_max_numeric_value(72.0)
        .aria_numeric_value_step(1.0);
    let node = a11y_node(&mut element, accesskit::Role::Slider);
    assert_eq!(node.numeric_value(), Some(15.0));
    assert_eq!(node.min_numeric_value(), Some(6.0));
    assert_eq!(node.max_numeric_value(), Some(72.0));
    assert_eq!(node.numeric_value_step(), Some(1.0));
}

#[test]
fn a11y_all_set_and_table_properties_combine() {
    let mut element = div()
        .id("cell")
        .aria_orientation(accesskit::Orientation::Horizontal)
        .aria_level(2)
        .aria_position_in_set(1)
        .aria_size_of_set(4)
        .aria_row_index(0)
        .aria_column_index(3)
        .aria_row_count(5)
        .aria_column_count(6);
    let node = a11y_node(&mut element, accesskit::Role::Cell);
    assert_eq!(node.orientation(), Some(accesskit::Orientation::Horizontal));
    assert_eq!(node.level(), Some(2));
    assert_eq!(node.position_in_set(), Some(1));
    assert_eq!(node.size_of_set(), Some(4));
    assert_eq!(node.row_index(), Some(0));
    assert_eq!(node.column_index(), Some(3));
    assert_eq!(node.row_count(), Some(5));
    assert_eq!(node.column_count(), Some(6));
}

#[test]
fn a11y_missing_properties_are_not_written() {
    let mut element = div().id("plain");
    let node = a11y_node(&mut element, accesskit::Role::Button);
    assert_eq!(node.author_id(), None);
    assert_eq!(node.label(), None);
    assert_eq!(node.description(), None);
    assert_eq!(node.keyboard_shortcut(), None);
    assert_eq!(node.value(), None);
    assert_eq!(node.placeholder(), None);
    assert_eq!(node.is_selected(), None);
    assert_eq!(node.is_expanded(), None);
    assert_eq!(node.toggled(), None);
    assert_eq!(node.orientation(), None);
    assert_eq!(node.numeric_value(), None);
    assert_eq!(node.min_numeric_value(), None);
    assert_eq!(node.max_numeric_value(), None);
    assert_eq!(node.numeric_value_step(), None);
    assert_eq!(node.level(), None);
    assert_eq!(node.position_in_set(), None);
    assert_eq!(node.size_of_set(), None);
    assert_eq!(node.row_index(), None);
    assert_eq!(node.column_index(), None);
    assert_eq!(node.row_count(), None);
    assert_eq!(node.column_count(), None);
}

#[test]
fn div_without_role_has_no_a11y_role() {
    let element = div().id("plain");
    assert_eq!(crate::Element::a11y_role(&element), None);
}

#[test]
fn div_role_is_exposed_as_a11y_role() {
    let element = div().id("button").role(accesskit::Role::Button);
    assert_eq!(
        crate::Element::a11y_role(&element),
        Some(accesskit::Role::Button)
    );
}

#[test]
fn on_click_adds_click_action_to_node() {
    let mut element = div().id("click").on_click(|_, _, _| {});
    let node = a11y_node(&mut element, accesskit::Role::Button);
    assert!(node.supports_action(A11yAction::Click));
    assert!(!node.supports_action(A11yAction::Focus));
}

#[test]
fn focusable_adds_focus_action_to_node() {
    let mut element = div().id("focus").focusable();
    let node = a11y_node(&mut element, accesskit::Role::Button);
    assert!(node.supports_action(A11yAction::Focus));
    assert!(!node.supports_action(A11yAction::Click));
}

#[test]
fn a11y_action_listener_adds_custom_action() {
    let mut element = div()
        .id("slider")
        .on_a11y_action(A11yAction::Increment, |_, _, _| {});
    let node = a11y_node(&mut element, accesskit::Role::Slider);
    assert!(node.supports_action(A11yAction::Increment));
    assert!(!node.supports_action(A11yAction::Decrement));
}

#[test]
fn multiple_a11y_action_listeners_add_all_actions() {
    let mut element = div()
        .id("slider")
        .on_a11y_action(A11yAction::Increment, |_, _, _| {})
        .on_a11y_action(A11yAction::Decrement, |_, _, _| {})
        .on_a11y_action(A11yAction::SetValue, |_, _, _| {});
    let node = a11y_node(&mut element, accesskit::Role::Slider);
    assert!(node.supports_action(A11yAction::Increment));
    assert!(node.supports_action(A11yAction::Decrement));
    assert!(node.supports_action(A11yAction::SetValue));
}

#[test]
fn click_focus_and_custom_a11y_actions_combine() {
    let mut element = div()
        .id("control")
        .on_click(|_, _, _| {})
        .focusable()
        .on_a11y_action(A11yAction::Expand, |_, _, _| {});
    let node = a11y_node(&mut element, accesskit::Role::Button);
    assert!(node.supports_action(A11yAction::Click));
    assert!(node.supports_action(A11yAction::Focus));
    assert!(node.supports_action(A11yAction::Expand));
}

#[test]
fn default_div_has_no_click_or_focus_action() {
    let mut element = div().id("plain");
    let node = a11y_node(&mut element, accesskit::Role::Button);
    assert!(!node.supports_action(A11yAction::Click));
    assert!(!node.supports_action(A11yAction::Focus));
}

#[test]
fn aria_builders_chain_and_preserve_earlier_values() {
    let mut element = div()
        .id("control")
        .aria_label("Initial")
        .aria_expanded(false)
        .aria_selected(true)
        .aria_description("Detail");
    let node = a11y_node(&mut element, accesskit::Role::Button);
    assert_eq!(node.label(), Some("Initial"));
    assert_eq!(node.is_expanded(), Some(false));
    assert_eq!(node.is_selected(), Some(true));
    assert_eq!(node.description(), Some("Detail"));
}

#[test]
fn accessibility_id_survives_other_builders() {
    let mut element = div()
        .id("control")
        .aria_label("Label")
        .accessibility_id("stable.id")
        .aria_description("Description")
        .aria_expanded(true);
    let node = a11y_node(&mut element, accesskit::Role::Button);
    assert_eq!(node.author_id(), Some("stable.id"));
    assert_eq!(node.label(), Some("Label"));
    assert_eq!(node.description(), Some("Description"));
    assert_eq!(node.is_expanded(), Some(true));
}
