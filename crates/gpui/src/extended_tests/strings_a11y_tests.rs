use crate::{
    ArcCow, InteractiveElement as _, SharedString, StatefulInteractiveElement as _,
    accesskit::{self, Action as A11yAction, Toggled},
    div,
};
use std::borrow::Cow;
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
    shared_string_new_long_inline_boundary: "abcdefghijklmnopqrstuvw" => "abcdefghijklmnopqrstuvw";
    shared_string_new_long_heap: "abcdefghijklmnopqrstuvwxyz0123456789" => "abcdefghijklmnopqrstuvwxyz0123456789";
}

arc_cow_from_str_tests! {
    arc_cow_borrowed_ascii: "hello";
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
fn shared_string_serde_roundtrip() {
    let string = SharedString::new("serde value");
    let json = serde_json::to_string(&string).unwrap();
    assert_eq!(json, "\"serde value\"");
    let parsed: SharedString = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, string);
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
fn arc_cow_from_str_creates_borrowed_bytes() {
    let cow: ArcCow<'_, [u8]> = ArcCow::from("abc");
    assert!(matches!(cow, ArcCow::Borrowed(_)));
    assert_eq!(&*cow, b"abc");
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
fn accessibility_id_writes_author_id() {
    let mut element = div().id("row").accessibility_id("settings.row");
    let node = a11y_node(&mut element, accesskit::Role::Button);
    assert_eq!(node.author_id(), Some("settings.row"));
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
