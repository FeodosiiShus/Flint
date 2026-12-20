use super::*;
use gpui::{Action, OwnedOsMenu};

fn action_item(name: &str) -> OwnedMenuItem {
    OwnedMenuItem::Action {
        name: name.to_string(),
        action: OpenApplicationMenu(String::new()).boxed_clone(),
        os_action: None,
        checked: false,
        disabled: false,
    }
}

fn separator() -> OwnedMenuItem {
    OwnedMenuItem::Separator
}

fn submenu(name: &str, items: Vec<OwnedMenuItem>) -> OwnedMenuItem {
    OwnedMenuItem::Submenu(OwnedMenu {
        name: name.to_string().into(),
        disabled: false,
        items,
    })
}

fn system_menu(name: &str) -> OwnedMenuItem {
    OwnedMenuItem::SystemMenu(OwnedOsMenu {
        name: name.to_string().into(),
        menu_type: gpui::SystemMenuType::Services,
    })
}

fn describe(items: &[OwnedMenuItem]) -> Vec<String> {
    items
        .iter()
        .map(|item| match item {
            OwnedMenuItem::Separator => "-".to_string(),
            OwnedMenuItem::Submenu(menu) => format!("{}>", menu.name),
            OwnedMenuItem::SystemMenu(menu) => format!("system {}", menu.name),
            OwnedMenuItem::Action { name, .. } => name.clone(),
        })
        .collect()
}

fn menu(name: &str, items: Vec<OwnedMenuItem>) -> OwnedMenu {
    OwnedMenu {
        name: name.to_string().into(),
        disabled: false,
        items,
    }
}

macro_rules! sanitize_case {
    ($name:ident, $items:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let input = $items;
            let description = describe(&input);
            let expected: Vec<String> = $expected
                .iter()
                .map(|item: &&str| item.to_string())
                .collect();
            assert_eq!(
                describe(&ApplicationMenu::sanitize_menu_items(input)),
                expected,
                "{description:?}"
            );
        }
    };
}

sanitize_case!(sanitize_empty_menu, vec![], &[]);
sanitize_case!(sanitize_single_action, vec![action_item("Open")], &["Open"]);
sanitize_case!(
    sanitize_two_actions,
    vec![action_item("Open"), action_item("Close")],
    &["Open", "Close"]
);
sanitize_case!(sanitize_single_separator, vec![separator()], &[]);
sanitize_case!(
    sanitize_leading_separator,
    vec![separator(), action_item("Open")],
    &["-", "Open"]
);
sanitize_case!(
    sanitize_repeated_leading_separators,
    vec![separator(), separator(), action_item("Open")],
    &["-", "Open"]
);
sanitize_case!(
    sanitize_trailing_separator,
    vec![action_item("Open"), separator()],
    &["Open"]
);
sanitize_case!(
    sanitize_trailing_repeated_separators,
    vec![action_item("Open"), separator(), separator()],
    &["Open"]
);
sanitize_case!(
    sanitize_between_actions,
    vec![action_item("Open"), separator(), action_item("Close")],
    &["Open", "-", "Close"]
);
sanitize_case!(
    sanitize_collapses_between_actions,
    vec![
        action_item("Open"),
        separator(),
        separator(),
        separator(),
        action_item("Close")
    ],
    &["Open", "-", "Close"]
);
sanitize_case!(
    sanitize_leading_and_trailing_only,
    vec![separator(), separator(), separator()],
    &[]
);
sanitize_case!(
    sanitize_single_empty_submenu,
    vec![submenu("Empty", vec![])],
    &[]
);
sanitize_case!(
    sanitize_empty_submenu_between_actions,
    vec![
        action_item("Open"),
        submenu("Empty", vec![]),
        action_item("Close")
    ],
    &["Open", "Close"]
);
sanitize_case!(
    sanitize_empty_submenu_between_separators,
    vec![separator(), submenu("Empty", vec![]), separator()],
    &[]
);
sanitize_case!(
    sanitize_empty_submenu_after_action_and_separator,
    vec![
        action_item("Open"),
        separator(),
        submenu("Empty", vec![]),
        action_item("Close")
    ],
    &["Open", "-", "Close"]
);
sanitize_case!(
    sanitize_empty_submenu_before_separator,
    vec![
        action_item("Open"),
        submenu("Empty", vec![]),
        separator(),
        action_item("Close")
    ],
    &["Open", "-", "Close"]
);
sanitize_case!(
    sanitize_nonempty_submenu,
    vec![submenu("Recent", vec![action_item("flint")])],
    &["Recent>"]
);
sanitize_case!(
    sanitize_nonempty_submenu_keeps_raw_contents,
    vec![submenu(
        "Recent",
        vec![separator(), separator(), action_item("flint"), separator()]
    )],
    &["Recent>"]
);
sanitize_case!(
    sanitize_submenu_with_only_empty_submenu_is_kept,
    vec![submenu("Outer", vec![submenu("Inner", vec![])])],
    &["Outer>"]
);
sanitize_case!(
    sanitize_system_menu_kept,
    vec![system_menu("Services")],
    &["system Services"]
);
sanitize_case!(
    sanitize_system_menu_between_actions,
    vec![
        action_item("Cut"),
        system_menu("Services"),
        action_item("Paste")
    ],
    &["Cut", "system Services", "Paste"]
);
sanitize_case!(
    sanitize_leading_separator_before_system_menu,
    vec![separator(), system_menu("Services")],
    &["-", "system Services"]
);
sanitize_case!(
    sanitize_trailing_separator_after_system_menu,
    vec![system_menu("Services"), separator()],
    &["system Services"]
);
sanitize_case!(
    sanitize_unicode_action_names,
    vec![action_item("Открыть"), separator(), action_item("关闭")],
    &["Открыть", "-", "关闭"]
);
sanitize_case!(
    sanitize_emoji_action_names,
    vec![
        action_item("🚀 Launch"),
        separator(),
        action_item("🛑 Stop")
    ],
    &["🚀 Launch", "-", "🛑 Stop"]
);
sanitize_case!(
    sanitize_empty_action_name,
    vec![action_item(""), separator(), action_item("Open")],
    &["", "-", "Open"]
);
sanitize_case!(
    sanitize_submenu_name_unicode,
    vec![submenu("最近", vec![action_item("a")])],
    &["最近>"]
);
sanitize_case!(
    sanitize_separator_before_submenu,
    vec![separator(), submenu("View", vec![action_item("a")])],
    &["-", "View>"]
);
sanitize_case!(
    sanitize_separator_after_submenu,
    vec![submenu("View", vec![action_item("a")]), separator()],
    &["View>"]
);
sanitize_case!(
    sanitize_two_submenus,
    vec![
        submenu("File", vec![action_item("a")]),
        submenu("Edit", vec![action_item("b")])
    ],
    &["File>", "Edit>"]
);
sanitize_case!(
    sanitize_two_submenus_with_separator,
    vec![
        submenu("File", vec![action_item("a")]),
        separator(),
        submenu("Edit", vec![action_item("b")])
    ],
    &["File>", "-", "Edit>"]
);
sanitize_case!(
    sanitize_empty_submenus_around_action,
    vec![
        submenu("A", vec![]),
        action_item("Open"),
        submenu("B", vec![])
    ],
    &["Open"]
);
sanitize_case!(
    sanitize_empty_submenus_around_separator,
    vec![submenu("A", vec![]), separator(), submenu("B", vec![])],
    &[]
);
sanitize_case!(
    sanitize_actions_separator_submenu_separator_action,
    vec![
        action_item("Open"),
        separator(),
        submenu("Recent", vec![action_item("a")]),
        separator(),
        action_item("Quit")
    ],
    &["Open", "-", "Recent>", "-", "Quit"]
);
sanitize_case!(
    sanitize_submenu_between_separators_collapses_to_one,
    vec![
        action_item("Open"),
        separator(),
        submenu("Recent", vec![action_item("a")]),
        separator(),
        separator(),
        action_item("Quit")
    ],
    &["Open", "-", "Recent>", "-", "Quit"]
);
sanitize_case!(
    sanitize_system_menu_between_separators,
    vec![
        action_item("Open"),
        separator(),
        system_menu("Services"),
        separator(),
        action_item("Quit")
    ],
    &["Open", "-", "system Services", "-", "Quit"]
);
sanitize_case!(
    sanitize_multiple_system_menus,
    vec![system_menu("Services"), separator(), system_menu("Window")],
    &["system Services", "-", "system Window"]
);
sanitize_case!(
    sanitize_everything_empty,
    vec![
        separator(),
        submenu("Empty", vec![]),
        separator(),
        submenu("Also Empty", vec![])
    ],
    &[]
);

#[test]
fn sanitizing_preserves_a_submenus_own_separator_layout() {
    let nested = vec![
        separator(),
        separator(),
        action_item("one"),
        separator(),
        action_item("two"),
        separator(),
    ];
    let sanitized = ApplicationMenu::sanitize_menu_items(vec![submenu("Nested", nested)]);
    let [OwnedMenuItem::Submenu(menu)] = sanitized.as_slice() else {
        panic!("expected one submenu, got {:?}", describe(&sanitized));
    };
    assert_eq!(describe(&menu.items), ["-", "-", "one", "-", "two", "-"]);
}

#[test]
fn sanitizing_is_idempotent_for_typical_menus() {
    let inputs = vec![
        vec![
            separator(),
            action_item("Open"),
            separator(),
            submenu("Empty", vec![]),
            action_item("Close"),
            separator(),
        ],
        vec![
            submenu("A", vec![action_item("x")]),
            separator(),
            separator(),
            submenu("B", vec![]),
        ],
        vec![system_menu("Services"), separator(), action_item("Quit")],
        vec![],
    ];
    for input in inputs {
        let once = ApplicationMenu::sanitize_menu_items(input);
        let twice = ApplicationMenu::sanitize_menu_items(once.clone());
        assert_eq!(describe(&twice), describe(&once));
    }
}

#[test]
fn build_entries_keeps_menu_order_and_creates_idle_handles() {
    let entries = ApplicationMenu::build_entries(vec![
        menu("Flint", vec![action_item("About")]),
        menu("File", vec![action_item("New"), action_item("Open")]),
        menu(
            "View",
            vec![submenu("Appearance", vec![action_item("Dark")])],
        ),
    ]);
    let names: Vec<&str> = entries
        .iter()
        .map(|entry| entry.menu.name.as_ref())
        .collect();
    assert_eq!(names, ["Flint", "File", "View"]);
    assert_eq!(entries[0].menu.items.len(), 1);
    assert_eq!(entries[1].menu.items.len(), 2);
    assert!(entries.iter().all(|entry| !entry.handle.is_deployed()));
}

#[test]
fn build_entries_from_no_menus_is_empty() {
    assert!(ApplicationMenu::build_entries(Vec::new()).is_empty());
}

#[test]
fn build_entries_keeps_disabled_menu_flags() {
    let disabled = OwnedMenu {
        name: "Disabled".into(),
        disabled: true,
        items: vec![action_item("Item")],
    };
    let entries = ApplicationMenu::build_entries(vec![disabled]);
    assert_eq!(entries.len(), 1);
    assert!(entries[0].menu.disabled);
}

#[test]
fn build_entries_keeps_duplicate_menu_names() {
    let entries = ApplicationMenu::build_entries(vec![
        menu("View", vec![action_item("One")]),
        menu("View", vec![action_item("Two")]),
    ]);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].menu.name, entries[1].menu.name);
    assert_eq!(describe(&entries[0].menu.items), ["One"]);
    assert_eq!(describe(&entries[1].menu.items), ["Two"]);
}

#[test]
fn disabled_entries_survive_sanitizing() {
    let items = vec![OwnedMenuItem::Action {
        name: "Disabled".to_string(),
        action: OpenApplicationMenu(String::new()).boxed_clone(),
        os_action: None,
        checked: true,
        disabled: true,
    }];
    let sanitized = ApplicationMenu::sanitize_menu_items(items);
    let [
        OwnedMenuItem::Action {
            name,
            checked,
            disabled,
            ..
        },
    ] = sanitized.as_slice()
    else {
        panic!("expected action, got {:?}", describe(&sanitized));
    };
    assert_eq!(name, "Disabled");
    assert!(*checked);
    assert!(*disabled);
}

#[test]
fn open_application_menu_defaults_to_empty_menu_name() {
    let action = OpenApplicationMenu::default();
    assert_eq!(action.0, "");
}

#[test]
fn open_application_menu_preserves_its_name() {
    let action = OpenApplicationMenu("View".to_string());
    assert_eq!(action.0, "View");
    assert!(action.partial_eq(&OpenApplicationMenu("View".to_string())));
    assert!(!action.partial_eq(&OpenApplicationMenu("File".to_string())));
}

#[test]
fn owned_menu_names_are_shared_strings() {
    let menu = menu("Файл", vec![action_item("Открыть")]);
    assert_eq!(menu.name, "Файл");
    assert_eq!(menu.items.len(), 1);
}
